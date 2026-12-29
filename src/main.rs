mod ai_usage;
mod device;
mod feeds;
mod ha;
mod icons;
mod live;
mod render;
mod slider;
mod theme;
mod touch;
mod ui;
mod widgets;

use chrono::{DateTime, Local, Timelike};
use device::{MAX, PRESETS, Picture};
use gpui::{prelude::*, *};
use ksni::blocking::TrayMethods;
use live::{Live, output};
use serde::{Deserialize, Serialize};
use slider::{Job, Reply};
use std::{
    cell::Cell,
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc::*,
    },
    thread,
    time::{Duration, Instant},
};
use widgets::{Kind, Layout, Widget};

const NAMES: [&str; 3] = ["Day", "Night", "Gaming"];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    profiles: [Option<Picture>; 3],
    lock: bool,
    schedule: bool,
    layout: Layout,
    home_assistant: ha::HaConfig,
    ui_theme: theme::Mode,
}
fn path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config"))
        .join("xeneonlinux/settings.json")
}
/// Last state read from the display, so the controls render immediately on launch.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cached {
    picture: Option<Picture>,
    on: Option<bool>,
}
fn cache_path() -> PathBuf {
    live::cache_dir().join("display.json")
}
impl Cached {
    fn load() -> Self {
        fs::read(cache_path())
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default()
    }
    fn save(&self) {
        let p = cache_path();
        if let Some(dir) = p.parent()
            && fs::create_dir_all(dir).is_ok()
            && let Ok(v) = serde_json::to_vec(self)
        {
            let _ = fs::write(p, v);
        }
    }
}
impl Config {
    fn load() -> Self {
        fs::read(path())
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> std::io::Result<()> {
        let p = path();
        fs::create_dir_all(p.parent().unwrap())?;
        let t = p.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&t, serde_json::to_vec_pretty(self)?)?;
        let _ = fs::set_permissions(&t, fs::Permissions::from_mode(0o600));
        fs::rename(t, p)
    }
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Read,
    Power(bool),
    Apply(Picture),
    Reset,
    Profile(usize),
    Show,
    Quit,
}
#[derive(Debug)]
struct Tray(Sender<Action>);
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "xeneonlinux".into()
    }
    fn title(&self) -> String {
        "Xeneon Edge".into()
    }
    fn icon_name(&self) -> String {
        "xeneonlinux".into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.0.send(Action::Show);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |label: &str, a: Action| -> ksni::MenuItem<Self> {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.0.send(a);
                }),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Open Xeneon Edge", Action::Show),
            item("Wake", Action::Power(true)),
            item("Standby", Action::Power(false)),
            item("Day", Action::Profile(0)),
            item("Night", Action::Profile(1)),
            item("Gaming", Action::Profile(2)),
            ksni::MenuItem::Separator,
            item("Quit Xeneon Edge", Action::Quit),
        ]
    }
}
type Response = device::Result<Option<Picture>>;
fn run(a: Action) -> Response {
    match a {
        Action::Power(on) => device::switch(on)?,
        Action::Apply(p) => device::apply(p)?,
        Action::Reset => device::factory_reset()?,
        _ => (),
    }
    device::state()
}

/// How long a tapped control keeps its optimistic value before the sampler's
/// reading wins again. Long enough for the player or mixer to apply it.
const MEDIA_HOLD: Duration = Duration::from_millis(800);
const AUDIO_HOLD: Duration = Duration::from_millis(500);
/// How long a newly seen audio stream must stay around before it gets a fader,
/// so short-lived sounds (a notification ding, a browser blip) never flash a
/// channel in the mixer.
const STREAM_SETTLE: Duration = Duration::from_millis(700);

/// Optimistic volume state while a command is on its way to the mixer. Only
/// the channels being changed are pinned; the rest of the list keeps coming
/// from the mixer, so apps that close disappear at once instead of being
/// replayed from a stale snapshot.
#[derive(Clone)]
struct AudioHold {
    until: Instant,
    /// Master output volume and mute, when the output fader is being moved.
    volume: Option<u32>,
    muted: Option<bool>,
    /// Per-stream overrides: (sink-input index, volume, muted).
    apps: Vec<(u32, u32, bool)>,
}

impl AudioHold {
    fn set_app(&mut self, index: u32, volume: u32, muted: bool) {
        match self.apps.iter_mut().find(|(i, ..)| *i == index) {
            Some(entry) => *entry = (index, volume, muted),
            None => self.apps.push((index, volume, muted)),
        }
    }
}

/// Data shared between the sampler threads and the UI.
#[derive(Default)]
pub(crate) struct Shared {
    live: Arc<Live>,
    locked: bool,
    /// Bumped whenever `live` or `locked` changes, so the UI only redraws when
    /// there is something new to show.
    version: u64,
    /// Optimistic play state while a PlayPause command is on its way:
    /// (expiry, MPRIS bus name, expected playing flag).
    pub(crate) media_hold: Option<(Instant, String, bool)>,
    /// Optimistic volume state while a volume command is on its way.
    audio_hold: Option<AudioHold>,
}
pub(crate) type State = Arc<Mutex<Shared>>;

/// Sample into a cloned snapshot outside the lock, then merge only the sampled
/// fields into the latest `Shared` state inside the lock so sibling sampler
/// threads and active optimistic holds never clobber one another.
fn publish_merged(
    state: &State,
    sample: impl FnOnce(&mut Live),
    merge: impl FnOnce(&mut Shared, &mut Live, Live),
) {
    let snapshot = match state.lock() {
        Ok(s) => s.live.clone(),
        Err(_) => return,
    };
    let mut sampled = (*snapshot).clone();
    sample(&mut sampled);
    if let Ok(mut s) = state.lock() {
        let mut live = (*s.live).clone();
        merge(&mut s, &mut live, sampled);
        if live != *s.live {
            s.live = Arc::new(live);
            s.version = s.version.wrapping_add(1);
        }
    }
}

fn commit_media(s: &mut Shared, live: &mut Live, sampled: Live) {
    live.merge_media(sampled);
    if let Some((until, player, expected)) = &s.media_hold {
        if Instant::now() < *until {
            if live.media.player == *player {
                live.media.playing = *expected;
            }
            if live.music.player == *player {
                live.music.playing = *expected;
            }
        } else {
            s.media_hold = None;
        }
    }
}

fn sample_media_now(state: &State) {
    publish_merged(state, |live| live.sample_media(), commit_media);
}

/// Drop audio streams that have not been around for `STREAM_SETTLE` yet.
/// Transient sounds (a notification ding, a page blip) open and close a
/// sink-input in a few hundred milliseconds; without this the mixer flashes a
/// fader for something that was never an application.
fn settle_streams(
    apps: &mut Vec<live::AppVolume>,
    seen: &mut HashMap<u32, Instant>,
    now: Instant,
) {
    seen.retain(|index, _| apps.iter().any(|a| a.index == *index));
    apps.retain(|a| {
        let first = *seen.entry(a.index).or_insert(now);
        now.saturating_duration_since(first) >= STREAM_SETTLE
    });
}

fn commit_audio(s: &mut Shared, live: &mut Live, sampled: Live) {
    live.merge_audio(sampled);
    if let Some(hold) = &s.audio_hold {
        if Instant::now() < hold.until {
            if let Some(volume) = hold.volume {
                live.volume = volume;
            }
            if let Some(muted) = hold.muted {
                live.muted = muted;
            }
            for (index, volume, muted) in &hold.apps {
                if let Some(a) = live.apps.iter_mut().find(|a| a.index == *index) {
                    a.volume = *volume;
                    a.muted = *muted;
                }
            }
        } else {
            s.audio_hold = None;
        }
    }
}

fn sample_audio_now(state: &State, seen: &mut HashMap<u32, Instant>) {
    publish_merged(
        state,
        |live| {
            live.sample_audio();
            settle_streams(&mut live.apps, seen, Instant::now());
        },
        commit_audio,
    );
}

fn sample_sensors_now(state: &State) {
    publish_merged(
        state,
        |live| live.sample_sensors(),
        |_, live, sampled| live.merge_sensors(sampled),
    );
    let locked = output(
        "loginctl",
        &["show-session", "self", "-p", "LockedHint", "--value"],
    ) == "yes";
    if let Ok(mut s) = state.lock()
        && s.locked != locked
    {
        s.locked = locked;
        s.version = s.version.wrapping_add(1);
    }
}

/// Start the background samplers: media and volume poll quickly so control
/// changes appear at once, sensors poll slowly because they are expensive.
fn sampler(state: State) {
    let (media_wake, media_rx) = channel();
    let (audio_wake, audio_rx) = channel();
    live::set_wake(vec![media_wake, audio_wake]);
    let media_state = state.clone();
    thread::spawn(move || {
        loop {
            sample_media_now(&media_state);
            match media_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(()) => thread::sleep(Duration::from_millis(40)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    let audio_state = state.clone();
    thread::spawn(move || {
        let mut seen: HashMap<u32, Instant> = HashMap::new();
        loop {
            sample_audio_now(&audio_state, &mut seen);
            match audio_rx.recv_timeout(Duration::from_millis(400)) {
                Ok(()) => thread::sleep(Duration::from_millis(40)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    thread::spawn(move || {
        loop {
            sample_sensors_now(&state);
            thread::sleep(Duration::from_millis(1500));
        }
    });
}

/// Flip the play/pause icon right away while the command reaches the player.
pub(crate) fn toggle_play_optimistic(state: &State, player: &str) {
    if player.is_empty() {
        return;
    }
    if let Ok(mut s) = state.lock() {
        let mut live = (*s.live).clone();
        let current = if live.music.player == player {
            live.music.playing
        } else if live.media.player == player {
            live.media.playing
        } else {
            return;
        };
        let expected = !current;
        if live.media.player == player {
            live.media.playing = expected;
        }
        if live.music.player == player {
            live.music.playing = expected;
        }
        s.live = Arc::new(live);
        s.version = s.version.wrapping_add(1);
        s.media_hold = Some((Instant::now() + MEDIA_HOLD, player.to_string(), expected));
    }
}

/// Update the volume bar right away while the command reaches the mixer.
pub(crate) fn set_volume_optimistic(state: &State, app: Option<u32>, percent: u32) {
    let percent = percent.min(100);
    if let Ok(mut s) = state.lock() {
        let mut live = (*s.live).clone();
        let until = Instant::now() + AUDIO_HOLD;
        let hold = s.audio_hold.get_or_insert_with(|| AudioHold {
            until,
            volume: None,
            muted: None,
            apps: Vec::new(),
        });
        hold.until = until;
        match app {
            None => {
                live.volume = percent;
                live.muted = false;
                hold.volume = Some(percent);
                hold.muted = Some(false);
            }
            Some(index) => {
                if let Some(a) = live.apps.iter_mut().find(|a| a.index == index) {
                    a.volume = percent;
                    a.muted = false;
                }
                hold.set_app(index, percent, false);
            }
        }
        s.live = Arc::new(live);
        s.version = s.version.wrapping_add(1);
    }
}

/// Flip the mute icon right away while the command reaches the mixer.
pub(crate) fn toggle_mute_optimistic(state: &State, app: Option<u32>) {
    if let Ok(mut s) = state.lock() {
        let mut live = (*s.live).clone();
        let until = Instant::now() + AUDIO_HOLD;
        let hold = s.audio_hold.get_or_insert_with(|| AudioHold {
            until,
            volume: None,
            muted: None,
            apps: Vec::new(),
        });
        hold.until = until;
        match app {
            None => {
                live.muted = !live.muted;
                hold.muted = Some(live.muted);
            }
            Some(index) => {
                let mut muted = false;
                let mut volume = 0;
                if let Some(a) = live.apps.iter_mut().find(|a| a.index == index) {
                    a.muted = !a.muted;
                    muted = a.muted;
                    volume = a.volume;
                }
                hold.set_app(index, volume, muted);
            }
        }
        s.live = Arc::new(live);
        s.version = s.version.wrapping_add(1);
    }
}

/// PID of the running Edge widget display process, if any.
fn edge_pid() -> Option<u32> {
    let pid: u32 = fs::read_to_string(live::cache_dir().join("edge.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let cmd = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let cmd = String::from_utf8_lossy(&cmd);
    (cmd.split('\0').nth(1) == Some("edge")).then_some(pid)
}
fn edge_alive() -> bool {
    edge_pid().is_some()
}
/// Environment the Edge display needs when it is started through the user
/// systemd manager instead of inheriting this process's environment.
const EDGE_ENV: [&str; 14] = [
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "HOME",
    "PATH",
    "XAUTHORITY",
    "KDE_FULL_SESSION",
    "XDG_ACTIVATION_TOKEN",
];

fn start_edge() {
    if edge_alive() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // The widget display outlives the control window, so it must not stay in
    // this process's systemd unit. Desktop launchers run the app in a transient
    // unit named after the desktop file; a long-lived child would keep that unit
    // active and make the launcher refuse to start the app again.
    let mut detached = false;
    if Command::new("systemd-run")
        .arg("--version")
        .output()
        .is_ok()
    {
        // The previous unit can still be stopping; give it a moment to go away
        // instead of falling back to a child in this process's unit.
        for attempt in 0..4 {
            let mut cmd = Command::new("systemd-run");
            cmd.args([
                "--user",
                "--collect",
                "--quiet",
                "--unit=xeneonlinux-edge.service",
            ]);
            for key in EDGE_ENV {
                if let Ok(v) = std::env::var(key)
                    && !v.is_empty()
                {
                    cmd.arg(format!("--setenv={key}={v}"));
                }
            }
            cmd.arg(&exe).arg("edge");
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if cmd.status().map(|s| s.success()).unwrap_or(false) {
                detached = true;
                break;
            }
            if attempt < 3 {
                thread::sleep(Duration::from_millis(250));
            }
        }
    }
    if !detached {
        let _ = Command::new(exe)
            .arg("edge")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}
fn stop_edge() {
    if let Some(pid) = edge_pid() {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

/// Set by SIGUSR1, a tray click or the "Open Xeneon Edge" tray item: the app
/// brings the control window back, reopening it if it was hidden to the tray.
static SHOW_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set when the control window should be hidden to the tray (its close button,
/// or a deferred close that waited for a display update to finish).
static HIDE_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set by SIGUSR2 when the Standby widget on the Edge display is tapped.
static STANDBY_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Guard and immediate visual feedback flag while a Standby tap is in progress.
static STANDBY_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_show_signal(_: libc::c_int) {
    SHOW_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
}

extern "C" fn on_standby_signal(_: libc::c_int) {
    STANDBY_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn standby_busy() -> bool {
    STANDBY_BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Put the Xeneon Edge into standby from the Edge widget display. Routes
/// through the running control app via SIGUSR2 when present so its DDC worker
/// and tray/window state stay in sync, falling back to direct DDC otherwise.
pub fn trigger_standby_from_edge() {
    use std::sync::atomic::Ordering;
    if STANDBY_BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Some(pid) = running_window_pid()
        && (unsafe { libc::kill(pid as i32, libc::SIGUSR2) }) == 0
    {
        thread::spawn(|| {
            thread::sleep(Duration::from_millis(2500));
            STANDBY_BUSY.store(false, Ordering::Release);
        });
        return;
    }
    thread::spawn(|| {
        let ok = slider::switch_power(false)
            .or_else(|_| device::switch(false))
            .is_ok();
        if ok {
            let mut cached = Cached::load();
            cached.on = Some(false);
            cached.save();
        }
        STANDBY_BUSY.store(false, Ordering::Release);
    });
}

fn main_pid_path() -> PathBuf {
    live::cache_dir().join("main.pid")
}

/// PID of a running control window process, if any. The widget display process
/// runs the same binary with the `edge` argument and is not a control window.
fn running_window_pid() -> Option<u32> {
    let pid: u32 = fs::read_to_string(main_pid_path())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    if pid == std::process::id() {
        return None;
    }
    let cmd = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let cmd = String::from_utf8_lossy(&cmd);
    let mut args = cmd.split('\0').filter(|a| !a.is_empty());
    args.next()?;
    (args.next() != Some("edge")).then_some(pid)
}

/// Ask an already running window to show itself. Returns true when the running
/// process was signalled and this launch can exit.
fn forward_to_running() -> bool {
    let Some(pid) = running_window_pid() else {
        return false;
    };
    // SAFETY: plain kill(2) with a signal handled by our own process.
    (unsafe { libc::kill(pid as i32, libc::SIGUSR1) }) == 0
}

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    Path,
    Channel,
    Wallpaper,
    Apps,
    HaUrl,
    HaToken,
    HaSearch,
    HaManualEntity,
    DeckLabel,
    DeckCommand,
    DeckUrl,
    DeckHaEntity,
    DeckHaService,
}
#[derive(Clone, Copy)]
enum PickTarget {
    Image(u64),
    Gallery(u64),
    Wallpaper,
    DeckIcon(u64, usize),
}

struct Panel {
    cfg: Config,
    layout: Layout,
    state: State,
    seen_version: u64,
    seen_ha_version: u64,
    seen_ai_version: u64,
    last_minute: u32,
    last_second: u32,
    /// Pending debounce for text edits: saved once typing pauses.
    edit_pending: bool,
    edit_at: Option<Instant>,
    /// Last seen settings.json mtime, so page swipes on the Edge show up here.
    cfg_mtime: Option<std::time::SystemTime>,
    cfg_checked: Instant,
    /// Preview bounds, set by the screen preview canvas each frame.
    preview: Rc<Cell<Bounds<Pixels>>>,
    /// Per-pill bounds of the page tabs, updated each frame for drag-to-reorder.
    page_pill_bounds: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    /// Page index currently pressed/dragged in the page switcher bar.
    drag_page: Option<usize>,
    drag_page_origin: Point<Pixels>,
    drag_page_cursor: Point<Pixels>,
    drag_page_moved: bool,
    /// Insertion gap (`0..=pages.len()`) under the pointer while dragging a page.
    drag_page_gap: Option<usize>,
    /// Per-row bounds of assigned Home Assistant entities for drag-to-reorder.
    ha_tile_bounds: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    /// `(widget_id, index)` currently pressed/dragged in Assigned entities.
    drag_ha_tile: Option<(u64, usize)>,
    drag_ha_origin: Point<Pixels>,
    drag_ha_cursor: Point<Pixels>,
    drag_ha_moved: bool,
    /// Insertion gap (`0..=tiles.len()`) under the pointer while dragging an HA entity.
    drag_ha_gap: Option<usize>,
    /// Widget being dragged to a new slot, and the slot under the pointer.
    moving: Option<u64>,
    move_target: Option<usize>,
    /// Kind of catalog widget being dragged onto the preview, and its target slot.
    placing: Option<Kind>,
    place_target: Option<usize>,
    tab: usize,
    wpage: usize,
    sel: Option<u64>,
    deck_key: usize,
    editing: Option<Edit>,
    /// True when the entire active text field is selected (Ctrl+A or double-click).
    edit_all: bool,
    /// Caret position in characters within the active text field.
    edit_cursor: usize,
    app_query: String,
    ha_query: String,
    ha_manual: String,
    ha_show_token: bool,
    ha_test_tx: Sender<Result<usize, String>>,
    ha_test_rx: Receiver<Result<usize, String>>,
    ha_testing: bool,
    ha_discover_tx: Sender<Vec<ha::DiscoveredHa>>,
    ha_discover_rx: Receiver<Vec<ha::DiscoveredHa>>,
    ha_discovering: bool,
    ha_discover_done: bool,
    ha_discovered: Vec<ha::DiscoveredHa>,
    ha_picker_scroll: UniformListScrollHandle,
    ha_tab_scroll: UniformListScrollHandle,
    app_picker_scroll: UniformListScrollHandle,
    /// Cached filtered HA entities for the widget picker: (ha_version, query, assigned_hash, items).
    ha_picker_cache: std::cell::RefCell<(u64, String, u64, Arc<Vec<ha::HaEntity>>)>,
    /// Cached filtered HA entities for the HA tab browser: (ha_version, query, items).
    ha_tab_cache: std::cell::RefCell<(u64, String, Arc<Vec<ha::HaEntity>>)>,
    focus: FocusHandle,
    pick_tx: Sender<(PickTarget, String)>,
    pick_rx: Receiver<(PickTarget, String)>,
    saved: Option<Picture>,
    draft: Picture,
    cached_picture: Option<Picture>,
    on: Option<bool>,
    busy: bool,
    msg: String,
    tx: Sender<Job>,
    seq: u64,
    syncing: bool,
    reading: bool,
    power_before: Option<Option<bool>>,
    closing: bool,
    thumb: f32,
    icon: Arc<Image>,
    rx: Receiver<Reply>,
    actions: Receiver<Action>,
    drag: Option<usize>,
    tracks: [Rc<Cell<Bounds<Pixels>>>; 6],
    auto_off: bool,
    last_slot: Option<usize>,
    #[allow(dead_code)] // Held alive to keep the system tray icon registered.
    tray: Option<ksni::blocking::Handle<Tray>>,
    ticks: u64,
    now: DateTime<Local>,
}
impl Panel {
    fn start(cx: &mut Context<Self>) -> Self {
        let (tx, jobs) = channel();
        let (replies, rx) = channel();
        thread::spawn(move || slider::worker(jobs, replies));
        let (send, actions) = channel();
        let tray = Tray(send).spawn().map_err(|e| eprintln!("{e}")).ok();
        let (pick_tx, pick_rx) = channel();
        let (ha_test_tx, ha_test_rx) = channel();
        let (ha_discover_tx, ha_discover_rx) = channel();
        let state: State = Arc::new(Mutex::new(Shared::default()));
        sampler(state.clone());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this
                    .update(cx, |s, cx| {
                        let mut need = false;
                        while let Ok(reply) = s.rx.try_recv() {
                            let result = match reply {
                                Reply::Power(result) => {
                                    let prev = s.power_before.take();
                                    s.busy = false;
                                    s.reading = false;
                                    match result {
                                        Ok(on) => {
                                            s.on = Some(on);
                                            if on && s.cached_picture.is_none() {
                                                s.do_action(Action::Read);
                                            } else {
                                                s.saved = if on { s.cached_picture } else { None };
                                                Cached {
                                                    picture: s.cached_picture,
                                                    on: Some(on),
                                                }
                                                .save();
                                                s.msg =
                                                    if on { "Display awake" } else { "In standby" }
                                                        .into();
                                            }
                                        }
                                        Err(e) => {
                                            if let Some(prev) = prev {
                                                s.on = prev;
                                            }
                                            s.msg = e;
                                        }
                                    }
                                    need = true;
                                    continue;
                                }
                                Reply::Done(result) => result,
                                Reply::Synced(n, status) => {
                                    if n == s.seq {
                                        s.syncing = false;
                                        if s.closing && status.is_ok() && !s.busy {
                                            s.closing = false;
                                            HIDE_REQUEST
                                                .store(true, std::sync::atomic::Ordering::Relaxed);
                                            return;
                                        }
                                        s.closing = false;
                                        match status {
                                            Ok(()) => {
                                                s.saved = Some(s.draft);
                                                s.cached_picture = Some(s.draft);
                                                Cached {
                                                    picture: s.cached_picture,
                                                    on: s.on,
                                                }
                                                .save();
                                                if !s.busy {
                                                    s.on = Some(true);
                                                    s.msg = "Display updated".into();
                                                    need = true;
                                                }
                                            }
                                            Err(e) => {
                                                if !s.busy {
                                                    s.saved = None;
                                                    s.msg = e;
                                                    need = true;
                                                }
                                            }
                                        }
                                    }
                                    continue;
                                }
                            };
                            let writing = s.syncing;
                            s.busy = false;
                            s.reading = false;
                            match result {
                                Ok(opt) => {
                                    s.on = Some(opt.is_some());
                                    if let Some(p) = opt {
                                        s.cached_picture = Some(p);
                                    }
                                    if writing {
                                        // A newer slider write is queued behind this read; keep the user's draft.
                                        if opt.is_none() {
                                            s.saved = None;
                                        }
                                    } else {
                                        s.saved = opt;
                                        if let Some(p) = opt {
                                            s.draft = p;
                                        }
                                        Cached {
                                            picture: s.cached_picture,
                                            on: s.on,
                                        }
                                        .save();
                                        s.msg = if opt.is_some() {
                                            "Settings read from display"
                                        } else {
                                            "In standby"
                                        }
                                        .into();
                                    }
                                }
                                Err(e) => {
                                    if !writing {
                                        s.on = None;
                                    }
                                    s.msg = e;
                                }
                            }
                            need = true;
                        }
                        if let Ok(a) = s.actions.try_recv() {
                            match a {
                                Action::Quit => {
                                    s.quit(cx);
                                    return;
                                }
                                // Showing the window must not wait on a display job.
                                Action::Show => {
                                    SHOW_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                                _ if !s.busy => {
                                    s.do_action(a);
                                    need = true;
                                }
                                _ => {}
                            }
                        }
                        if STANDBY_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed)
                            && !s.busy
                        {
                            s.do_action(Action::Power(false));
                            need = true;
                        }
                        while let Ok((target, path)) = s.pick_rx.try_recv() {
                            if path.is_empty() {
                                continue;
                            }
                            match target {
                                PickTarget::Image(id) => {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.path = path;
                                    }
                                }
                                PickTarget::Gallery(id) => {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.path = path;
                                    }
                                }
                                PickTarget::Wallpaper => s.layout.wallpaper = path,
                                PickTarget::DeckIcon(id, idx) => {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.deck_slot_mut(idx).icon = Some(path);
                                    }
                                }
                            }
                            s.save();
                            need = true;
                        }
                        while let Ok(res) = s.ha_test_rx.try_recv() {
                            s.ha_testing = false;
                            s.msg = match res {
                                Ok(n) => format!("Home Assistant connected ({n} entities)"),
                                Err(e) => format!("Home Assistant: {e}"),
                            };
                            need = true;
                        }
                        while let Ok(found) = s.ha_discover_rx.try_recv() {
                            s.ha_discovering = false;
                            s.ha_discover_done = true;
                            let count = found.len();
                            s.ha_discovered = found;
                            s.msg = if count == 0 {
                                "No Home Assistant instances found on Tailscale or local network"
                                    .into()
                            } else if count == 1 {
                                "Found 1 Home Assistant instance".into()
                            } else {
                                format!("Found {count} Home Assistant instances")
                            };
                            need = true;
                        }
                        // Adopt layout changes made elsewhere, such as a page swipe on
                        // the Edge, so the editor follows and later saves keep them.
                        if s.cfg_checked.elapsed() >= Duration::from_millis(300) {
                            s.cfg_checked = Instant::now();
                            let mtime = fs::metadata(path()).and_then(|m| m.modified()).ok();
                            if mtime != s.cfg_mtime {
                                s.cfg_mtime = mtime;
                                let disk = Config::load();
                                if disk.layout != s.layout {
                                    s.layout = disk.layout;
                                    s.cfg.layout = s.layout.clone();
                                    ai_usage::set_active(has_ai_usage(&s.layout));
                                    let page = s.layout.active_page.min(s.layout.pages.len() - 1);
                                    s.wpage = page;
                                    s.select(None);
                                    need = true;
                                }
                                let editing_ha = matches!(
                                    s.editing,
                                    Some(Edit::HaUrl | Edit::HaToken)
                                ) || s.edit_pending;
                                if !editing_ha && disk.home_assistant != s.cfg.home_assistant {
                                    s.cfg.home_assistant = disk.home_assistant;
                                    ha::configure(s.cfg.home_assistant.clone());
                                    need = true;
                                }
                            }
                        }
                        // Flush a paused text edit once typing settles.
                        if s.edit_pending
                            && s.edit_at
                                .is_none_or(|t| t.elapsed() >= Duration::from_millis(350))
                        {
                            s.edit_pending = false;
                            s.edit_at = None;
                            s.save();
                            s.sync_edge();
                            need = true;
                        }
                        s.ticks = s.ticks.wrapping_add(1);
                        // Keep the Edge widget screen running while it is enabled.
                        if s.ticks % 10 == 0 && s.layout.show && !edge_alive() {
                            start_edge();
                        }
                        let (version, locked) = s
                            .state
                            .lock()
                            .map(|v| (v.version, v.locked))
                            .unwrap_or((0, false));
                        if version != s.seen_version {
                            s.seen_version = version;
                            if s.needs_live_redraw() {
                                need = true;
                            }
                        }
                        let hv = ha::version();
                        if hv != s.seen_ha_version {
                            s.seen_ha_version = hv;
                            need = true;
                        }
                        let av = ai_usage::version();
                        if av != s.seen_ai_version {
                            s.seen_ai_version = av;
                            need = true;
                        }
                        let now = Local::now();
                        let minute = now.minute();
                        let second = now.second();
                        s.now = now;
                        if minute != s.last_minute {
                            s.last_minute = minute;
                            s.last_second = second;
                            need = true;
                        } else if second != s.last_second {
                            s.last_second = second;
                            if s.clock_seconds() {
                                need = true;
                            }
                        }
                        if !s.busy && !s.syncing && s.drag.is_none() {
                            if s.cfg.lock && locked && s.on == Some(true) && !s.auto_off {
                                s.auto_off = true;
                                s.do_action(Action::Power(false));
                                need = true;
                            } else if s.auto_off && !locked {
                                s.auto_off = false;
                                s.do_action(Action::Power(true));
                                need = true;
                            } else if s.cfg.schedule
                                && s.on == Some(true)
                                && s.saved == Some(s.draft)
                            {
                                let hour = s.now.hour() as usize;
                                let slot = usize::from(!(7..21).contains(&hour));
                                if Some(slot) != s.last_slot {
                                    s.last_slot = Some(slot);
                                    s.do_action(Action::Profile(slot));
                                    need = true;
                                }
                            }
                        }
                        if need {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let cached = Cached::load();
        let cfg = Config::load();
        ha::configure(cfg.home_assistant.clone());
        let layout = cfg.layout.clone();
        ai_usage::set_active(has_ai_usage(&layout));
        let layout_page = layout.active_page.min(layout.pages.len().saturating_sub(1));
        let mut panel = Self {
            cfg,
            layout,
            state,
            seen_version: 0,
            seen_ha_version: ha::version(),
            seen_ai_version: ai_usage::version(),
            last_minute: 0,
            last_second: 0,
            edit_pending: false,
            edit_at: None,
            cfg_mtime: fs::metadata(path()).and_then(|m| m.modified()).ok(),
            cfg_checked: Instant::now(),
            preview: Rc::new(Cell::new(Bounds::default())),
            page_pill_bounds: Rc::new(std::cell::RefCell::new(Vec::new())),
            drag_page: None,
            drag_page_origin: Point::default(),
            drag_page_cursor: Point::default(),
            drag_page_moved: false,
            drag_page_gap: None,
            ha_tile_bounds: Rc::new(std::cell::RefCell::new(Vec::new())),
            drag_ha_tile: None,
            drag_ha_origin: Point::default(),
            drag_ha_cursor: Point::default(),
            drag_ha_moved: false,
            drag_ha_gap: None,
            moving: None,
            move_target: None,
            placing: None,
            place_target: None,
            tab: 0,
            wpage: layout_page,
            sel: None,
            deck_key: 0,
            editing: None,
            edit_all: false,
            edit_cursor: 0,
            app_query: String::new(),
            ha_query: String::new(),
            ha_manual: String::new(),
            ha_show_token: false,
            ha_test_tx,
            ha_test_rx,
            ha_testing: false,
            ha_discover_tx,
            ha_discover_rx,
            ha_discovering: false,
            ha_discover_done: false,
            ha_discovered: Vec::new(),
            ha_picker_scroll: UniformListScrollHandle::new(),
            ha_tab_scroll: UniformListScrollHandle::new(),
            app_picker_scroll: UniformListScrollHandle::new(),
            ha_picker_cache: std::cell::RefCell::new((0, String::new(), 0, Arc::new(Vec::new()))),
            ha_tab_cache: std::cell::RefCell::new((0, String::new(), Arc::new(Vec::new()))),
            focus: cx.focus_handle(),
            pick_tx,
            pick_rx,
            saved: if cached.on == Some(true) {
                cached.picture
            } else {
                None
            },
            draft: cached.picture.unwrap_or([0; 7]),
            cached_picture: cached.picture,
            on: cached.on,
            busy: false,
            msg: String::new(),
            tx,
            seq: 0,
            syncing: false,
            reading: false,
            power_before: None,
            closing: false,
            thumb: 0.,
            icon: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/xeneonlinux-sidebar.png").to_vec(),
            )),
            rx,
            actions,
            drag: None,
            tracks: Default::default(),
            auto_off: false,
            last_slot: None,
            tray,
            ticks: 0,
            now: Local::now(),
        };
        panel.sync_edge();
        panel.do_action(Action::Read);
        panel
    }
    fn do_action(&mut self, a: Action) {
        if matches!(a, Action::Show) {
            SHOW_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        if self.busy {
            return;
        }
        let a = if let Action::Profile(i) = a {
            if let Some(p) = self.cfg.profiles[i] {
                Action::Apply(p)
            } else {
                self.msg = format!("Save a {} profile first", NAMES[i]);
                return;
            }
        } else {
            a
        };
        if let Action::Power(target) = a
            && self.on.is_some()
            && self.on != Some(target)
        {
            self.power_before = Some(self.on);
            self.on = Some(target);
        }
        self.busy = true;
        self.reading = matches!(a, Action::Read);
        self.msg = match a {
            Action::Power(true) => "Waking display…",
            Action::Power(false) => "Putting display in standby…",
            _ => "Contacting display…",
        }
        .into();
        self.drag = None;
        if self.tx.send(Job::Command(a)).is_err() {
            self.busy = false;
            self.msg = "Display worker stopped".into();
        }
    }
    /// Quit the control window and the Edge widget display, cleaning up the
    /// runtime PID files so a fresh launch starts cleanly.
    fn quit(&mut self, cx: &mut Context<Self>) {
        stop_edge();
        let cache = live::cache_dir();
        let _ = fs::remove_file(cache.join("edge.pid"));
        let _ = fs::remove_file(main_pid_path());
        cx.quit();
    }
    /// Write the current widget layout into the configuration file.
    fn save(&mut self) {
        self.cfg.layout = self.layout.clone();
        ha::configure(self.cfg.home_assistant.clone());
        ai_usage::set_active(has_ai_usage(&self.layout));
        if self.cfg.save().is_err() {
            self.msg = "Unable to save configuration".into();
        } else {
            self.cfg_mtime = fs::metadata(path()).and_then(|m| m.modified()).ok();
        }
    }
    fn format_ha_url(&mut self) {
        let normalized = ha::normalize_url(&self.cfg.home_assistant.url);
        if normalized != self.cfg.home_assistant.url {
            self.cfg.home_assistant.url = normalized;
        }
    }
    fn test_ha(&mut self) {
        self.format_ha_url();
        self.save();
        let cfg = self.cfg.home_assistant.clone();
        self.ha_testing = true;
        self.msg = "Testing Home Assistant connection…".into();
        let tx = self.ha_test_tx.clone();
        thread::spawn(move || {
            let _ = tx.send(ha::test_connection(cfg));
        });
    }
    fn discover_ha(&mut self) {
        if self.ha_discovering {
            return;
        }
        self.ha_discovering = true;
        self.msg = "Scanning Tailscale and local network for Home Assistant…".into();
        let tx = self.ha_discover_tx.clone();
        thread::spawn(move || {
            let _ = tx.send(ha::discover());
        });
    }
    fn sync_edge(&mut self) {
        if self.layout.show {
            if !edge_alive() {
                start_edge();
            }
        } else if edge_alive() {
            stop_edge();
        }
    }
    fn persist(&mut self) {
        self.cfg.layout = self.layout.clone();
        self.msg = if self.cfg.save().is_ok() {
            "Saved locally"
        } else {
            "Unable to save configuration"
        }
        .into();
    }
    fn set_value(&mut self, i: usize, v: u16) {
        if (self.busy && !self.reading) || self.draft[i] == v {
            return;
        }
        self.draft[i] = v;
        self.seq += 1;
        if !self.syncing {
            self.msg = "Updating display…".into();
        }
        self.syncing = self.tx.send(Job::Set(i, v, self.seq)).is_ok();
        if !self.syncing {
            self.msg = "Display worker stopped".into();
        }
    }
    fn slide(&mut self, i: usize, x: Pixels) {
        let b = self.tracks[i].get();
        if b.size.width <= px(0.) {
            return;
        }
        self.thumb = ((x - b.origin.x) / b.size.width).clamp(0., 1.);
        self.set_value(i, (self.thumb * MAX[i] as f32).round() as u16);
    }
    fn release(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(i) = self.drag.take() {
            self.slide(i, x);
            cx.notify();
        }
    }
    fn edit_target_for(&mut self, edit: Edit) -> Option<&mut String> {
        match edit {
            Edit::Wallpaper => Some(&mut self.layout.wallpaper),
            Edit::Apps => Some(&mut self.app_query),
            Edit::HaUrl => Some(&mut self.cfg.home_assistant.url),
            Edit::HaToken => Some(&mut self.cfg.home_assistant.token),
            Edit::HaSearch => Some(&mut self.ha_query),
            Edit::HaManualEntity => Some(&mut self.ha_manual),
            Edit::Path => Some(&mut self.layout.widget_mut(self.sel?)?.settings.path),
            Edit::Channel => Some(&mut self.layout.widget_mut(self.sel?)?.settings.channel),
            Edit::DeckLabel => {
                let idx = self.deck_key;
                Some(&mut self.layout.widget_mut(self.sel?)?.settings.deck_slot_mut(idx).label)
            }
            Edit::DeckCommand => {
                let idx = self.deck_key;
                let key = self.layout.widget_mut(self.sel?)?.settings.deck_slot_mut(idx);
                if let widgets::DeckAction::Command { command } = &mut key.action {
                    Some(command)
                } else {
                    None
                }
            }
            Edit::DeckUrl => {
                let idx = self.deck_key;
                let key = self.layout.widget_mut(self.sel?)?.settings.deck_slot_mut(idx);
                if let widgets::DeckAction::Url { url } = &mut key.action {
                    Some(url)
                } else {
                    None
                }
            }
            Edit::DeckHaEntity => {
                let idx = self.deck_key;
                let key = self.layout.widget_mut(self.sel?)?.settings.deck_slot_mut(idx);
                if let widgets::DeckAction::HomeAssistant { entity_id, .. } = &mut key.action {
                    Some(entity_id)
                } else {
                    None
                }
            }
            Edit::DeckHaService => {
                let idx = self.deck_key;
                let key = self.layout.widget_mut(self.sel?)?.settings.deck_slot_mut(idx);
                if let widgets::DeckAction::HomeAssistant { service, .. } = &mut key.action {
                    Some(service)
                } else {
                    None
                }
            }
        }
    }
    fn edit_target(&mut self) -> Option<&mut String> {
        self.edit_target_for(self.editing?)
    }
    fn edit_value(&mut self) -> Option<String> {
        self.edit_target().map(|s| s.clone())
    }
    fn edit_push(&mut self, t: &str) {
        let replace = self.edit_all;
        self.edit_all = false;
        let cursor = self.edit_cursor;
        let Some(field) = self.edit_target() else {
            return;
        };
        if replace {
            field.clear();
            field.push_str(t);
            self.edit_cursor = field.chars().count();
        } else {
            let len = field.chars().count();
            let pos = cursor.min(len);
            let byte_idx = char_to_byte_idx(field, pos);
            field.insert_str(byte_idx, t);
            self.edit_cursor = pos + t.chars().count();
        }
        self.editing_changed();
    }
    fn edit_backspace(&mut self) {
        let clear_all = self.edit_all;
        self.edit_all = false;
        let cursor = self.edit_cursor;
        let Some(field) = self.edit_target() else {
            return;
        };
        if clear_all {
            field.clear();
            self.edit_cursor = 0;
        } else {
            let len = field.chars().count();
            let pos = cursor.min(len);
            if pos > 0 {
                let start = char_to_byte_idx(field, pos - 1);
                let end = char_to_byte_idx(field, pos);
                field.replace_range(start..end, "");
                self.edit_cursor = pos - 1;
            }
        }
        self.editing_changed();
    }
    fn edit_delete(&mut self) {
        let clear_all = self.edit_all;
        self.edit_all = false;
        let cursor = self.edit_cursor;
        let Some(field) = self.edit_target() else {
            return;
        };
        if clear_all {
            field.clear();
            self.edit_cursor = 0;
        } else {
            let len = field.chars().count();
            let pos = cursor.min(len);
            if pos < len {
                let start = char_to_byte_idx(field, pos);
                let end = char_to_byte_idx(field, pos + 1);
                field.replace_range(start..end, "");
                self.edit_cursor = pos;
            }
        }
        self.editing_changed();
    }
    fn edit_delete_word(&mut self) {
        let clear_all = self.edit_all;
        self.edit_all = false;
        let cursor = self.edit_cursor;
        let Some(field) = self.edit_target() else {
            return;
        };
        if clear_all {
            field.clear();
            self.edit_cursor = 0;
        } else {
            let chars: Vec<char> = field.chars().collect();
            let mut pos = cursor.min(chars.len());
            let end_pos = pos;
            while pos > 0 && chars[pos - 1].is_whitespace() {
                pos -= 1;
            }
            while pos > 0 && !chars[pos - 1].is_whitespace() && chars[pos - 1] != '.' && chars[pos - 1] != '_' && chars[pos - 1] != '/' {
                pos -= 1;
            }
            if pos == end_pos && pos > 0 {
                pos -= 1;
            }
            if pos < end_pos {
                let start = char_to_byte_idx(field, pos);
                let end = char_to_byte_idx(field, end_pos);
                field.replace_range(start..end, "");
                self.edit_cursor = pos;
            }
        }
        self.editing_changed();
    }
    fn edit_move_cursor(&mut self, delta: isize, to_edge: Option<bool>) {
        let len = self.edit_target().map(|f| f.chars().count()).unwrap_or(0);
        if self.edit_all {
            self.edit_all = false;
            self.edit_cursor = match to_edge {
                Some(false) => 0,
                Some(true) => len,
                None if delta < 0 => 0,
                None => len,
            };
            return;
        }
        self.edit_cursor = match to_edge {
            Some(false) => 0,
            Some(true) => len,
            None => self.edit_cursor.min(len).saturating_add_signed(delta).min(len),
        };
    }
    fn edit_clear(&mut self) {
        self.edit_all = false;
        self.edit_cursor = 0;
        let Some(field) = self.edit_target() else {
            return;
        };
        field.clear();
        self.editing_changed();
    }
    fn start_editing(&mut self, edit: Edit, select_all: bool) {
        if self.editing == Some(Edit::HaUrl) && edit != Edit::HaUrl {
            self.format_ha_url();
        }
        let len = self.edit_target_for(edit).map(|f| f.chars().count()).unwrap_or(0);
        if self.editing == Some(edit) && select_all {
            self.edit_all = true;
            self.edit_cursor = len;
        } else {
            self.editing = Some(edit);
            self.edit_all = select_all;
            self.edit_cursor = len;
        }
    }
    /// Ends active text editing. Returns true when a persisted field was being edited.
    fn finish_editing(&mut self) -> bool {
        let was_persisted = self.editing.is_some_and(|e| {
            !matches!(e, Edit::Apps | Edit::HaSearch | Edit::HaManualEntity)
        });
        if self.editing == Some(Edit::HaUrl) {
            self.format_ha_url();
        }
        self.editing = None;
        self.edit_all = false;
        self.edit_cursor = 0;
        self.edit_pending = false;
        self.edit_at = None;
        was_persisted
    }
    fn request_paste(&mut self, target: Edit, replace_all: bool, cx: &mut Context<Self>) {
        let replace = replace_all || (self.editing == Some(target) && self.edit_all);
        cx.spawn(async move |this, cx| {
            let clip = cx
                .background_executor()
                .spawn(async move { read_clipboard_nonblocking() })
                .await;
            let _ = this.update(cx, |s, cx| {
                let raw = match clip {
                    ClipRead::Text(t) => Some(t),
                    ClipRead::Empty => None,
                    ClipRead::Unavailable => cx.read_from_clipboard().and_then(|i| i.text()),
                };
                let Some(raw) = raw else {
                    return;
                };
                let mut clean: String = raw.chars().filter(|c| !c.is_control()).collect();
                if matches!(target, Edit::HaUrl | Edit::HaToken) {
                    clean = clean.trim().to_string();
                }
                if clean.is_empty() {
                    return;
                }
                let cursor = if s.editing == Some(target) {
                    s.edit_cursor
                } else {
                    usize::MAX
                };
                s.edit_all = false;
                let Some(field) = s.edit_target_for(target) else {
                    return;
                };
                if replace {
                    field.clear();
                    field.push_str(&clean);
                    s.edit_cursor = field.chars().count();
                } else {
                    let pos = cursor.min(field.chars().count());
                    let byte_idx = char_to_byte_idx(field, pos);
                    field.insert_str(byte_idx, &clean);
                    s.edit_cursor = pos + clean.chars().count();
                }
                if target == Edit::HaUrl {
                    s.format_ha_url();
                    s.edit_cursor = s.cfg.home_assistant.url.chars().count();
                    s.msg = format!("Server URL set to {}", s.cfg.home_assistant.url);
                } else if target == Edit::HaToken {
                    s.msg = "Token pasted from clipboard".into();
                }
                if !matches!(target, Edit::Apps | Edit::HaSearch | Edit::HaManualEntity) {
                    s.edit_pending = false;
                    s.edit_at = None;
                    s.save();
                    s.sync_edge();
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn editing_changed(&mut self) {
        if matches!(
            self.editing,
            Some(Edit::Apps | Edit::HaSearch | Edit::HaManualEntity)
        ) {
            return;
        }
        // Typing can arrive many times a second; the tick loop flushes once it pauses.
        self.edit_pending = true;
        self.edit_at = Some(Instant::now());
    }
    /// Whether the currently visible control view displays live media, volume, or sensor data.
    /// Avoiding redraws on 100ms media/sensor ticks while on unrelated tabs or pages keeps
    /// scrolling and typing locked at 120fps with near-zero idle CPU.
    fn needs_live_redraw(&self) -> bool {
        if self.tab != 0 {
            return false;
        }
        let page = self.wpage.min(self.layout.pages.len().saturating_sub(1));
        self.layout.pages.get(page).is_some_and(|p| {
            p.widgets.iter().any(|w| {
                matches!(
                    w.kind,
                    Kind::Media
                        | Kind::VolumeControl
                        | Kind::VolumeFaders
                        | Kind::SensorChart
                        | Kind::TwoSensors
                        | Kind::StreamDeck
                        | Kind::Notifications
                        | Kind::TwitchChat
                )
            })
        })
    }
    /// Return cached filtered Home Assistant entities for the widget entity picker,
    /// avoiding per-frame cloning and lowercasing during 120fps scrolling.
    fn filtered_ha_picker(&self, assigned: &[widgets::HaTile]) -> Arc<Vec<ha::HaEntity>> {
        use std::hash::{Hash, Hasher};
        let ver = ha::version();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for t in assigned {
            t.entity_id.hash(&mut hasher);
        }
        let assigned_hash = hasher.finish();
        {
            let cache = self.ha_picker_cache.borrow();
            if cache.0 == ver && cache.1 == self.ha_query && cache.2 == assigned_hash {
                return Arc::clone(&cache.3);
            }
        }
        let all = ha::entities();
        let query = self.ha_query.trim().to_lowercase();
        let assigned_set: std::collections::HashSet<&str> =
            assigned.iter().map(|t| t.entity_id.as_str()).collect();
        let filtered: Vec<ha::HaEntity> = all
            .iter()
            .filter(|e| !assigned_set.contains(e.entity_id.as_str()))
            .filter(|e| query.is_empty() || e.search_key.contains(&query))
            .cloned()
            .collect();
        let arc = Arc::new(filtered);
        *self.ha_picker_cache.borrow_mut() =
            (ver, self.ha_query.clone(), assigned_hash, Arc::clone(&arc));
        arc
    }
    /// Return cached filtered Home Assistant entities for the Home Assistant tab browser.
    fn filtered_ha_tab(&self) -> (usize, Arc<Vec<ha::HaEntity>>) {
        let all = ha::entities();
        let total = all.len();
        let ver = ha::version();
        {
            let cache = self.ha_tab_cache.borrow();
            if cache.0 == ver && cache.1 == self.ha_query {
                return (total, Arc::clone(&cache.2));
            }
        }
        let query = self.ha_query.trim().to_lowercase();
        let arc = if query.is_empty() {
            all
        } else {
            Arc::new(
                all.iter()
                    .filter(|e| e.search_key.contains(&query))
                    .cloned()
                    .collect(),
            )
        };
        *self.ha_tab_cache.borrow_mut() = (ver, self.ha_query.clone(), Arc::clone(&arc));
        (total, arc)
    }
    /// Whether any configured widget draws a clock with a seconds indicator.
    fn clock_seconds(&self) -> bool {
        let is_clock =
            |k: Kind| matches!(k, Kind::DigitalClock | Kind::FlipClock | Kind::AnalogClock);
        self.layout
            .pages
            .iter()
            .flat_map(|p| p.widgets.iter())
            .any(|w| is_clock(w.kind) && w.settings.seconds)
    }
    /// Clear any in-progress page tab drag state.
    fn clear_page_drag(&mut self) {
        self.drag_page = None;
        self.drag_page_moved = false;
        self.drag_page_gap = None;
    }
    /// Clear any in-progress Home Assistant entity drag state.
    fn clear_ha_drag(&mut self) {
        self.drag_ha_tile = None;
        self.drag_ha_moved = false;
        self.drag_ha_gap = None;
    }
    /// Compute the vertical insertion gap (`0..=tiles.len()`) under `position`
    /// in the Home Assistant assigned-entities list.
    fn ha_tile_drop_gap(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = self.ha_tile_bounds.borrow();
        if bounds.is_empty() {
            return None;
        }
        let mut min_x = px(f32::INFINITY);
        let mut max_x = px(f32::NEG_INFINITY);
        for b in bounds.iter() {
            if b.size.width > px(0.) && b.size.height > px(0.) {
                if b.origin.x < min_x {
                    min_x = b.origin.x;
                }
                let right = b.origin.x + b.size.width;
                if right > max_x {
                    max_x = right;
                }
            }
        }
        if min_x > max_x {
            return None;
        }
        if position.x < min_x - px(160.) || position.x > max_x + px(160.) {
            return None;
        }
        for (i, b) in bounds.iter().enumerate() {
            let mid_y = b.origin.y + b.size.height / 2.;
            if position.y < mid_y {
                return Some(i);
            }
        }
        Some(bounds.len())
    }
    /// Move assigned Home Assistant entity `from` to index `to` on widget `wid`.
    fn move_ha_tile(&mut self, wid: u64, from: usize, to: usize) {
        let Some(w) = self.layout.widget_mut(wid) else {
            return;
        };
        let len = w.settings.ha_tiles.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let item = w.settings.ha_tiles.remove(from);
        w.settings.ha_tiles.insert(to, item);
        self.save();
        self.sync_edge();
        self.msg = "Entity order updated".into();
    }
    /// Complete a dragged Home Assistant entity reorder from `from` to `gap`.
    fn drop_ha_tile(&mut self, wid: u64, from: usize, gap: Option<usize>) {
        let Some(gap) = gap else { return };
        let Some(len) = self.widget(wid).map(|w| w.settings.ha_tiles.len()) else {
            return;
        };
        let Some(to) = widgets::Layout::gap_to_target(from, gap, len) else {
            return;
        };
        self.move_ha_tile(wid, from, to);
    }
    /// Compute the page insertion gap (`0..=pages.len()`) under `position`, or
    /// `None` if the pointer has moved far away from the page bar vertically.
    fn page_drop_gap(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = self.page_pill_bounds.borrow();
        if bounds.is_empty() {
            return None;
        }
        let mut min_y = px(f32::INFINITY);
        let mut max_y = px(f32::NEG_INFINITY);
        for b in bounds.iter() {
            if b.size.width > px(0.) && b.size.height > px(0.) {
                if b.origin.y < min_y {
                    min_y = b.origin.y;
                }
                let bottom = b.origin.y + b.size.height;
                if bottom > max_y {
                    max_y = bottom;
                }
            }
        }
        if min_y > max_y {
            return None;
        }
        if position.y < min_y - px(120.) || position.y > max_y + px(120.) {
            return None;
        }
        for (i, b) in bounds.iter().enumerate() {
            let mid_x = b.origin.x + b.size.width / 2.;
            if position.x < mid_x {
                return Some(i);
            }
        }
        Some(bounds.len())
    }
    /// Complete a page tab reorder drag from `from` to `gap`.
    fn drop_page(&mut self, from: usize, gap: Option<usize>) {
        let Some(gap) = gap else { return };
        let Some(to) = widgets::Layout::gap_to_target(from, gap, self.layout.pages.len()) else {
            return;
        };
        let was_active = self.wpage == from;
        if let Some(new_idx) = self.layout.move_page(from, to) {
            self.wpage = new_idx;
            self.layout.active_page = new_idx;
            if !was_active {
                self.select(None);
            }
            self.save();
            self.sync_edge();
            self.msg = format!("Moved Page {} to Page {}", from + 1, new_idx + 1);
        }
    }
    /// Move the dragged widget to the cell under the pointer, resizing or
    /// swapping neighboring widgets when needed.
    fn drop_widget(&mut self) {
        let Some(id) = self.moving.take() else {
            self.move_target = None;
            return;
        };
        let target = self.move_target.take();
        let Some(raw_slot) = target else { return };
        let page_idx = self.wpage.min(self.layout.pages.len().saturating_sub(1));
        let Some(page) = self.layout.pages.get(page_idx) else {
            return;
        };
        let Some(w) = page.widgets.iter().find(|w| w.id == id) else {
            return;
        };
        let current_slot = w.slot;
        let Some(plan) = page.plan_move(id, raw_slot) else {
            self.msg = "No room to move there without replacing another widget".into();
            return;
        };
        if plan.slot == current_slot && plan.changes.is_empty() {
            return;
        }
        if let Some(adjusted) = self.layout.move_smart(page_idx, id, raw_slot) {
            self.save();
            self.sync_edge();
            self.msg = match adjusted {
                0 => "Widget moved".into(),
                1 => "Widget moved, resized neighbor to fit".into(),
                n => format!("Widget moved, resized {n} neighbors to fit"),
            };
        }
    }
    /// Raw grid cell (`0..SLOTS`) under the pointer inside the page preview.
    fn preview_raw_cell(&self, position: Point<Pixels>) -> Option<usize> {
        let b = self.preview.get();
        if b.size.width <= px(0.) || b.size.height <= px(0.) {
            return None;
        }
        let fx = (position.x - b.origin.x) / b.size.width;
        let fy = (position.y - b.origin.y) / b.size.height;
        if !(0. ..=1.).contains(&fx) || !(0. ..=1.).contains(&fy) {
            return None;
        }
        let raw = if self.layout.portrait {
            let row = ((fx * widgets::ROWS as f32).floor() as usize).min(widgets::ROWS - 1);
            let col = ((fy * widgets::COLS as f32).floor() as usize).min(widgets::COLS - 1);
            col * widgets::ROWS + row
        } else {
            let col = ((fx * widgets::COLS as f32).floor() as usize).min(widgets::COLS - 1);
            let row = ((fy * widgets::ROWS as f32).floor() as usize).min(widgets::ROWS - 1);
            col * widgets::ROWS + row
        };
        Some(raw)
    }
    /// Target cell under the pointer for the widget being moved, when a
    /// non-destructive move plan exists there.
    fn preview_slot(&self, position: Point<Pixels>) -> Option<usize> {
        let id = self.moving?;
        let raw = self.preview_raw_cell(position)?;
        let page = self.wpage.min(self.layout.pages.len().saturating_sub(1));
        self.layout.pages.get(page)?.plan_move(id, raw)?;
        Some(raw)
    }
    /// Target cell under the pointer for a catalog widget being dragged onto
    /// the preview.
    fn place_slot(&self, position: Point<Pixels>) -> Option<usize> {
        self.placing?;
        self.preview_raw_cell(position)
    }
    /// Place the catalog widget being dragged on the cell under the pointer,
    /// auto-fitting empty space or resizing partially covered neighbors.
    fn drop_new(&mut self) {
        let Some(kind) = self.placing.take() else {
            self.place_target = None;
            return;
        };
        let target = self.place_target.take();
        let Some(raw_slot) = target else {
            return;
        };
        let page = self.wpage.min(self.layout.pages.len().saturating_sub(1));
        if let Some((id, resized, replaced)) = self.layout.place_smart(page, raw_slot, kind) {
            self.sel = Some(id);
            self.save();
            self.sync_edge();
            self.msg = match (resized, replaced) {
                (0, 0) => format!("{} placed", kind.name()),
                (1, 0) => format!("{} placed, resized neighbor to fit", kind.name()),
                (r, 0) => format!("{} placed, resized {r} neighbors to fit", kind.name()),
                (0, 1) => format!("{} placed, replaced the widget there", kind.name()),
                (0, d) => format!("{} placed, replaced {d} widgets", kind.name()),
                (r, d) => format!("{} placed, resized {r} and replaced {d}", kind.name()),
            };
        }
    }
    fn widget(&self, id: u64) -> Option<&Widget> {
        let (p, i) = self.layout.find(id)?;
        Some(&self.layout.pages[p].widgets[i])
    }
    fn select(&mut self, id: Option<u64>) {
        self.finish_editing();
        self.sel = id;
        self.deck_key = 0;
        self.ha_manual.clear();
        self.moving = None;
        self.move_target = None;
        self.placing = None;
        self.place_target = None;
        self.clear_page_drag();
        self.clear_ha_drag();
    }
    fn browse(&mut self, target: PickTarget, title: &'static str, dir: bool) {
        let tx = self.pick_tx.clone();
        thread::spawn(move || {
            let zenity = Command::new("zenity")
                .arg("--file-selection")
                .arg(format!("--title={title}"))
                .args(if dir {
                    vec!["--directory".to_string()]
                } else {
                    vec!["--file-filter=Images | *.png *.jpg *.jpeg *.gif *.webp *.bmp".to_string()]
                })
                .output();
            let path = match zenity {
                Ok(o) if o.status.success() => {
                    String::from_utf8_lossy(&o.stdout).trim().to_string()
                }
                _ => {
                    let mut c = Command::new("kdialog");
                    if dir {
                        c.arg("--getexistingdirectory");
                    } else {
                        c.args(["--getopenfilename", "."]);
                    }
                    match c.arg(title).output() {
                        Ok(o) if o.status.success() => {
                            String::from_utf8_lossy(&o.stdout).trim().to_string()
                        }
                        _ => String::new(),
                    }
                }
            };
            let _ = tx.send((target, path));
        });
    }
}

/// The Edge's own output: the wide 2560x720 panel, in either rotation.
fn edge_display(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    cx.displays().into_iter().find(|d| {
        let s = d.bounds().size;
        let (w, h) = (f32::from(s.width), f32::from(s.height));
        if w <= 0. || h <= 0. {
            return false;
        }
        let (long, short) = (w.max(h), w.min(h));
        (long / short - 2560. / 720.).abs() < 0.06
    })
}

/// Jump directly to a specific Edge page (0-indexed) and persist it.
pub(crate) fn switch_page(layout: &Arc<Mutex<Layout>>, target: usize) -> bool {
    let next = {
        let Ok(mut l) = layout.lock() else {
            return false;
        };
        let n = l.pages.len();
        if n == 0 {
            return false;
        }
        let next = target.min(n - 1);
        if l.active_page == next {
            return false;
        }
        l.active_page = next;
        next
    };
    let mut cfg = Config::load();
    if cfg.layout.active_page != next {
        cfg.layout.active_page = next;
        let _ = cfg.save();
    }
    true
}

/// Switch the shown page on the Edge by one step and persist it.
fn shift_page(layout: &Arc<Mutex<Layout>>, swipe: touch::Swipe) -> bool {
    let next = {
        let Ok(mut l) = layout.lock() else {
            return false;
        };
        let n = l.pages.len();
        if n < 2 {
            return false;
        }
        let current = l.active_page.min(n - 1);
        let next = match swipe {
            touch::Swipe::Next => (current + 1) % n,
            touch::Swipe::Previous => (current + n - 1) % n,
        };
        if next == current {
            return false;
        }
        l.active_page = next;
        next
    };
    // Keep whatever else is on disk (editor changes) and only update the page.
    let mut cfg = Config::load();
    if cfg.layout.active_page != next {
        cfg.layout.active_page = next;
        let _ = cfg.save();
    }
    true
}

/// Forward touchscreen contacts into GPUI's native touch gesture pipeline for
/// the Edge widget window. GPUI recognises taps and dispatches them as clicks;
/// horizontal swipes switch the widget page.
async fn pump_touch(
    rx: async_channel::Receiver<touch::Event>,
    rotation: Arc<AtomicU8>,
    layout: Arc<Mutex<Layout>>,
    this: WeakEntity<EdgeApp>,
    cx: &mut AsyncWindowContext,
) {
    let mut filter = touch::GestureFilter::default();
    while let Ok(event) = rx.recv().await {
        // Take everything that queued up while the last frame was drawing and
        // dispatch it in one go: a finger moving at the panel's report rate
        // then costs one redraw per frame instead of one per sample, and the
        // fader never trails behind the finger.
        let mut batch = vec![event];
        while batch.len() < 32
            && let Ok(next) = rx.try_recv()
        {
            batch.push(next);
        }
        let rot = touch::Rotation::from_code(rotation.load(Ordering::Relaxed));
        let mut swipes = Vec::new();
        let result = cx.update(|window, cx| {
            let size = window.viewport_size();
            for event in batch {
                let input = filter.feed(event, rot, f32::from(size.width), f32::from(size.height));
                if let Some(swipe) = input.swipe {
                    swipes.push(swipe);
                }
                if let Some(mapped) = input.event {
                    let phase = match mapped.phase {
                        touch::Phase::Started => TouchPhase::Started,
                        touch::Phase::Moved => TouchPhase::Moved,
                        touch::Phase::Ended => TouchPhase::Ended,
                        touch::Phase::Cancelled => TouchPhase::Cancelled,
                    };
                    let event = PlatformInput::Touch(TouchEvent {
                        id: TouchId(mapped.id),
                        phase,
                        position: point(px(mapped.x), px(mapped.y)),
                        predicted_position: None,
                        force: None,
                    });
                    window.dispatch_event(event, cx);
                }
            }
        });
        if result.is_err() {
            break;
        }
        for swipe in swipes {
            if shift_page(&layout, swipe) {
                this.update(cx, |_, cx| cx.notify()).ok();
                cx.update(|window, _| window.refresh()).ok();
            }
        }
    }
}

/// Start the touch pump for an Edge window.
fn attach_touch(window: &Window, cx: &mut App, app: &Entity<EdgeApp>, layout: Arc<Mutex<Layout>>) {
    let rx = touch::events();
    let rotation = touch::rotation_watcher();
    app.update(cx, |_, cx| {
        cx.spawn_in(window, async move |this, cx| {
            pump_touch(rx, rotation, layout, this, cx).await;
        })
        .detach();
    });
}

/// Whether any page in the layout contains an AI Usage widget.
fn has_ai_usage(layout: &Layout) -> bool {
    layout
        .pages
        .iter()
        .flat_map(|p| p.widgets.iter())
        .any(|w| w.kind == Kind::AiUsage)
}

/// Full-window widget surface shown on the Xeneon Edge.
struct EdgeApp {
    state: State,
    layout: Arc<Mutex<Layout>>,
    seen_version: u64,
    seen_ha_version: u64,
    seen_ai_version: u64,
    last_minute: u32,
    last_second: u32,
}
impl EdgeApp {
    fn new(
        cx: &mut Context<Self>,
        state: State,
        layout: Arc<Mutex<Layout>>,
        handle: AnyWindowHandle,
    ) -> Self {
        let mut cfg_mtime: Option<std::time::SystemTime> = None;
        let mut cfg_checked = Instant::now() - Duration::from_secs(5);
        let (s2, l2) = (state.clone(), layout.clone());
        cx.spawn(async move |this, cx| {
            let mut ticks: u64 = 0;
            let mut attempts: u32 = 0;
            loop {
                // Fast enough that a dragged fader and a tapped button show
                // their new state on the next frame.
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                ticks += 1;
                let alive = this.update(cx, |v, cx| {
                    let mut refresh = false;
                    // Reload the layout only when settings.json actually changed.
                    if cfg_checked.elapsed() >= Duration::from_millis(400) {
                        cfg_checked = Instant::now();
                        let m = fs::metadata(path()).and_then(|m| m.modified()).ok();
                        if m != cfg_mtime {
                            cfg_mtime = m;
                            let cfg = Config::load();
                            ha::configure(cfg.home_assistant);
                            if !cfg.layout.show {
                                let _ = fs::remove_file(live::cache_dir().join("edge.pid"));
                                cx.quit();
                                return false;
                            }
                            let mut l = v.layout.lock().unwrap();
                            if *l != cfg.layout {
                                *l = cfg.layout;
                                ai_usage::set_active(has_ai_usage(&l));
                                refresh = true;
                            }
                        }
                    }

                    let (version, live) = v
                        .state
                        .lock()
                        .map(|s| (s.version, s.live.clone()))
                        .unwrap_or_default();
                    if version != v.seen_version {
                        v.seen_version = version;
                        refresh = true;
                    }
                    let hv = ha::version();
                    if hv != v.seen_ha_version {
                        v.seen_ha_version = hv;
                        refresh = true;
                    }
                    let av = ai_usage::version();
                    if av != v.seen_ai_version {
                        v.seen_ai_version = av;
                        refresh = true;
                    }
                    let now = Local::now();
                    let minute = now.minute();
                    let second = now.second();
                    if minute != v.last_minute {
                        v.last_minute = minute;
                        v.last_second = second;
                        if v.has_clock() {
                            refresh = true;
                        }
                    } else if second != v.last_second {
                        v.last_second = second;
                        if v.clock_seconds() {
                            refresh = true;
                        }
                    }
                    let _ = live;
                    if refresh {
                        cx.notify();
                    }
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
                // The Edge output can vanish and return while the monitor is
                // re-plugged, and the compositor then places this layer surface on
                // whichever display is active. Verify we are still on the Edge and
                // rebuild the window on it when we are not.
                if ticks.is_multiple_of(10) && attempts < 3 {
                    let want = cx.update(|cx| edge_display(cx).map(|d| (d.id(), d.bounds().size)));
                    let actual = handle
                        .update(cx, |_, window, cx| {
                            window.display(cx).map(|d| (d.id(), d.bounds().size))
                        })
                        .ok()
                        .flatten();
                    if let (Some((want_id, want_size)), Some((actual_id, actual_size))) =
                        (want, actual)
                        && (want_id != actual_id || want_size != actual_size)
                    {
                        attempts += 1;
                        cx.update(|cx| open_edge(cx, s2.clone(), l2.clone()));
                        // Wait for the replacement before closing this window, so
                        // the app never has zero windows and quits.
                        let mut up = false;
                        for _ in 0..60 {
                            cx.background_executor()
                                .timer(Duration::from_millis(50))
                                .await;
                            if cx.update(|cx| cx.windows().len()) >= 2 {
                                up = true;
                                break;
                            }
                        }
                        if up {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                            break;
                        }
                    }
                }
            }
        })
        .detach();
        Self {
            state,
            layout,
            seen_version: 0,
            seen_ha_version: ha::version(),
            seen_ai_version: ai_usage::version(),
            last_minute: 0,
            last_second: 0,
        }
    }
}
impl EdgeApp {
    fn any_clock(&self, seconds_only: bool) -> bool {
        let l = self.layout.lock().unwrap();
        l.pages.iter().flat_map(|p| p.widgets.iter()).any(|w| {
            if seconds_only {
                matches!(
                    w.kind,
                    Kind::DigitalClock | Kind::FlipClock | Kind::AnalogClock
                ) && w.settings.seconds
            } else {
                matches!(
                    w.kind,
                    Kind::DigitalClock | Kind::FlipClock | Kind::AnalogClock | Kind::AiUsage
                )
            }
        })
    }
    fn has_clock(&self) -> bool {
        self.any_clock(false)
    }
    fn clock_seconds(&self) -> bool {
        self.any_clock(true)
    }
}
impl Render for EdgeApp {
    fn render(&mut self, w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let layout = self.layout.lock().unwrap().clone();
        let live = self
            .state
            .lock()
            .map(|s| s.live.clone())
            .unwrap_or_default();
        let (sw, sh) = render::screen_size(layout.portrait);
        let vp = w.viewport_size();
        let scale = (f32::from(vp.width) / sw)
            .min(f32::from(vp.height) / sh)
            .max(0.01);
        let page = layout.active_page.min(layout.pages.len().saturating_sub(1));
        let c = render::Ctx {
            live: &live,
            theme: layout.theme,
            scale,
            interactive: true,
            now: Local::now(),
            state: Some(self.state.clone()),
            layout: Some(self.layout.clone()),
        };
        div().size_full().child(render::screen(&layout, page, &c))
    }
}

fn open_edge(cx: &mut App, state: State, layout: Arc<Mutex<Layout>>) {
    let display = edge_display(cx);
    let b = display
        .as_ref()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(2560.), px(720.))));
    let id = display.as_ref().map(|d| d.id());
    let (s1, l1, l2) = (state.clone(), layout.clone(), layout.clone());
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(b)),
        display_id: id,
        app_id: Some("xeneonlinux-display".into()),
        focus: false,
        inactive_frame_interval: None,
        kind: WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
            namespace: "xeneonlinux".into(),
            layer: gpui::layer_shell::Layer::Top,
            anchor: gpui::layer_shell::Anchor::TOP
                | gpui::layer_shell::Anchor::BOTTOM
                | gpui::layer_shell::Anchor::LEFT
                | gpui::layer_shell::Anchor::RIGHT,
            keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::None,
            ..Default::default()
        }),
        ..Default::default()
    };
    let task = cx.open_window(opts, move |w, cx| {
        w.set_window_title("Xeneon Edge Display");
        let handle = w.window_handle();
        let app = cx.new(move |cx| EdgeApp::new(cx, s1, l1, handle));
        attach_touch(w, cx, &app, l2);
        app
    });
    let l3 = layout.clone();
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            eprintln!("Layer shell unavailable ({e}); using a fullscreen window");
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Fullscreen(b)),
                display_id: id,
                app_id: Some("xeneonlinux-display".into()),
                inactive_frame_interval: None,
                ..Default::default()
            };
            cx.update(|cx| {
                cx.open_window(opts, move |w, cx| {
                    w.set_window_title("Xeneon Edge Display");
                    let handle = w.window_handle();
                    let app = cx.new(move |cx| EdgeApp::new(cx, state, layout.clone(), handle));
                    let l = l3.clone();
                    attach_touch(w, cx, &app, l);
                    app
                })
                .detach_and_log_err(cx);
            });
        }
    })
    .detach();
}

fn edge_main() {
    if edge_alive() {
        return;
    }
    let pidfile = live::cache_dir().join("edge.pid");
    if let Some(dir) = pidfile.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut f) = fs::File::create(&pidfile) {
        let _ = write!(f, "{}", std::process::id());
    }
    let cfg = Config::load();
    if !cfg.layout.show {
        let _ = fs::remove_file(&pidfile);
        return;
    }
    ha::configure(cfg.home_assistant.clone());
    ai_usage::set_active(has_ai_usage(&cfg.layout));
    let state: State = Arc::new(Mutex::new(Shared::default()));
    sampler(state.clone());
    let layout = Arc::new(Mutex::new(cfg.layout));
    gpui_platform::application().run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                let _ = fs::remove_file(live::cache_dir().join("edge.pid"));
                cx.quit();
            }
        })
        .detach();
        if edge_display(cx).is_some() {
            open_edge(cx, state.clone(), layout.clone());
        } else {
            // The Edge output is not available yet (it can briefly disappear when
            // the monitor is re-plugged). Wait for it rather than opening the
            // overlay on whichever display is active.
            let (state, layout) = (state.clone(), layout.clone());
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    if cx.update(|cx| edge_display(cx).is_some()) {
                        cx.update(|cx| open_edge(cx, state.clone(), layout.clone()));
                        break;
                    }
                    if !cx.update(|_| Config::load().layout.show) {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                }
            })
            .detach();
        }
    });
}

enum ClipRead {
    Text(String),
    Empty,
    Unavailable,
}

fn read_clipboard_nonblocking() -> ClipRead {
    let run = |prog: &str, args: &[&str]| -> ClipRead {
        let mut child = match Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return ClipRead::Unavailable,
        };
        // Drain stdout on a dedicated thread so large/binary offers can never fill the
        // pipe buffer and deadlock `try_wait`.
        let out_handle = child.stdout.take().map(|out| {
            thread::spawn(move || {
                use std::io::Read;
                let mut buf = Vec::new();
                let _ = out.take(64 * 1024).read_to_end(&mut buf);
                buf
            })
        });
        let deadline = Instant::now() + Duration::from_millis(250);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let buf = out_handle
                        .and_then(|h| h.join().ok())
                        .unwrap_or_default();
                    if !status.success() {
                        return ClipRead::Empty;
                    }
                    return match String::from_utf8(buf) {
                        Ok(s) if !s.is_empty() => ClipRead::Text(s),
                        _ => ClipRead::Empty,
                    };
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return ClipRead::Empty;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return ClipRead::Empty,
            }
        }
    };

    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        match run("wl-paste", &["--no-newline"]) {
            ClipRead::Text(t) => return ClipRead::Text(t),
            ClipRead::Unavailable => {}
            ClipRead::Empty => return ClipRead::Unavailable,
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        match run("xclip", &["-o", "-selection", "clipboard"]) {
            ClipRead::Unavailable => {}
            other => return other,
        }
    }
    ClipRead::Unavailable
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg == "edge" {
        edge_main();
        return;
    }
    if arg == "game" {
        let mut args = std::env::args_os().skip(2);
        let Some(program) = args.next() else {
            eprintln!("Usage: xeneonlinux game COMMAND [ARGS...]");
            std::process::exit(2)
        };
        let restore = device::power() == Ok(true);
        if restore && let Err(e) = device::switch(false) {
            eprintln!("{e}")
        }
        let status = Command::new(program).args(args).status();
        if restore && let Err(e) = device::switch(true) {
            eprintln!("{e}")
        }
        std::process::exit(status.map(|s| s.code().unwrap_or(1)).unwrap_or_else(|e| {
            eprintln!("{e}");
            127
        }));
    }
    if arg == "widgets" {
        let mut cfg = Config::load();
        let on = match std::env::args().nth(2).as_deref() {
            Some("on") => true,
            Some("off") => false,
            _ => !cfg.layout.show,
        };
        cfg.layout.show = on;
        if cfg.save().is_err() {
            eprintln!("Unable to save configuration");
            std::process::exit(1);
        }
        if on {
            start_edge();
        } else {
            stop_edge();
        }
        println!("Widget display: {}", if on { "On" } else { "Off" });
        return;
    }
    if !matches!(arg.as_str(), "" | "dashboard") {
        let cfg = Config::load();
        let result = match arg.as_str() {
            "status" => run(Action::Read),
            "on" => run(Action::Power(true)),
            "off" => run(Action::Power(false)),
            "toggle" => device::power().and_then(|on| run(Action::Power(!on))),
            "reset" => run(Action::Reset),
            "day" | "night" | "gaming" => {
                let i = NAMES.iter().position(|n| n.to_lowercase() == arg).unwrap();
                cfg.profiles[i]
                    .ok_or("Profile not saved".into())
                    .and_then(|p| run(Action::Apply(p)))
            }
            _ => {
                println!(
                    "xeneonlinux [status|on|off|toggle|reset|widgets on|off|day|night|gaming|game COMMAND]"
                );
                return;
            }
        };
        match result {
            Ok(Some(p)) => println!(
                "On • Brightness {} • Contrast {} • Sharpness {} • RGB {:?} • Preset {}",
                p[0],
                p[1],
                p[2],
                &p[3..6],
                p[6]
            ),
            Ok(None) => println!("Standby"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
        return;
    }
    if forward_to_running() {
        return;
    }
    // SAFETY: installing handlers that only flip atomic flags.
    unsafe {
        libc::signal(
            libc::SIGUSR1,
            on_show_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGUSR2,
            on_standby_signal as *const () as libc::sighandler_t,
        );
    }
    let pidfile = main_pid_path();
    if let Some(dir) = pidfile.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&pidfile, std::process::id().to_string());
    // Closing the control window hides it to the tray; the process and the Edge
    // overlay keep running until Quit is chosen from the tray menu.
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            let panel = cx.new(Panel::start);
            open_control_window(cx, panel.clone());
            // Keeps the panel (and with it the tray icon and the overlay
            // supervisor) alive while the window is hidden, and reopens the
            // window whenever one is requested.
            cx.spawn(async move |cx: &mut AsyncApp| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let hide = HIDE_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed);
                    let show = SHOW_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed);
                    if !hide && !show {
                        continue;
                    }
                    cx.update(|cx| {
                        let windows = cx.windows();
                        if hide {
                            for handle in windows.iter() {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                            }
                        }
                        if show {
                            if let Some(handle) = windows.first() {
                                let _ = handle.update(cx, |_, window, _| window.activate_window());
                                cx.activate(true);
                            } else {
                                open_control_window(cx, panel.clone());
                            }
                        }
                    });
                }
            })
            .detach();
        });
    let _ = fs::remove_file(&pidfile);
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

impl EntityInputHandler for Panel {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        adjusted_range: &mut Option<std::ops::Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.edit_target()?.clone();
        let utf16_len: usize = text.encode_utf16().count();
        let start = range_utf16.start.min(utf16_len);
        let end = range_utf16.end.min(utf16_len);
        *adjusted_range = Some(start..end);
        let units: Vec<u16> = text.encode_utf16().skip(start).take(end.saturating_sub(start)).collect();
        String::from_utf16(&units).ok()
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let edit_all = self.edit_all;
        let cursor = self.edit_cursor;
        let text = self.edit_target()?;
        let utf16_len: usize = text.encode_utf16().count();
        let range = if edit_all {
            0..utf16_len
        } else {
            let pos_utf16: usize = text.chars().take(cursor).map(char::len_utf16).sum();
            pos_utf16..pos_utf16
        };
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing.is_none() || text.is_empty() {
            return;
        }
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if !clean.is_empty() {
            self.edit_push(&clean);
            window.refresh();
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range(range_utf16, new_text, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.edit_target().map(|s| s.encode_utf16().count())
    }
}

/// Open the control window for the long-lived panel entity. Closing the window
/// does not quit the app: with `QuitMode::Explicit` it is hidden to the tray,
/// and the same panel is shown again when the tray or a second launch asks.
fn open_control_window(cx: &mut App, panel: Entity<Panel>) {
    let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("xeneonlinux".into()),
            window_min_size: Some(size(px(980.), px(640.))),
            // Rendering is event-driven, so there is no idle cost to letting
            // scrolls and hovers paint at the full refresh rate even before the
            // window manager marks the window active.
            inactive_frame_interval: None,
            ..Default::default()
        },
        move |w, cx| {
            w.set_window_title("Xeneon Edge");
            let focus = panel.read(cx).focus.clone();
            w.focus(&focus, cx);
            let weak = panel.downgrade();
            w.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |s, cx| {
                    s.finish_editing();
                    if s.syncing && !s.busy && !s.closing {
                        s.closing = true;
                        s.msg = "Finishing display update…".into();
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
            });
            panel
        },
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}
