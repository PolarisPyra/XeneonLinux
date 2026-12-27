mod device;
mod slider;
use slider::{Job, Reply};
mod live;
use device::{MAX, PRESETS, Picture};
use gpui::{prelude::*, *};
use ksni::blocking::TrayMethods;
use live::{Live, output};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc, sync::mpsc::*, thread, time::Duration};
const NAMES: [&str; 3] = ["Day", "Night", "Gaming"];
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    profiles: [Option<Picture>; 3],
    lock: bool,
    schedule: bool,
    hidden: [bool; 4],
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
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache"))
        .join("xeneonlinux/display.json")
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
        [
            ("Open Xeneon Edge", Action::Show),
            ("Wake", Action::Power(true)),
            ("Standby", Action::Power(false)),
            ("Day", Action::Profile(0)),
            ("Night", Action::Profile(1)),
            ("Gaming", Action::Profile(2)),
        ]
        .into_iter()
        .map(|(label, a)| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.0.send(a);
                }),
                ..Default::default()
            }
            .into()
        })
        .collect()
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
struct Panel {
    dashboard: bool,
    cfg: Config,
    saved: Option<Picture>,
    draft: Picture,
    cached_picture: Option<Picture>,
    on: Option<bool>,
    busy: bool,
    msg: String,
    page: usize,
    tx: Sender<Job>,
    seq: u64,
    syncing: bool,
    reading: bool,
    power_before: Option<Option<bool>>,
    closing: bool,
    thumb: f32,
    icon: std::sync::Arc<Image>,
    rx: Receiver<Reply>,
    actions: Receiver<Action>,
    live: Live,
    history: [Vec<f32>; 4],
    drag: Option<usize>,
    tracks: [Rc<Cell<Bounds<Pixels>>>; 6],
    show: bool,
    auto_off: bool,
    last_slot: Option<usize>,
    tray: Option<ksni::blocking::Handle<Tray>>,
}
impl Panel {
    fn start(cx: &mut Context<Self>, dashboard: bool) -> Self {
        let (tx, jobs) = channel();
        let (replies, rx) = channel();
        thread::spawn(move || slider::worker(jobs, replies));
        let (send, actions) = channel();
        let (feed, updates) = sync_channel(1);
        let tray = if dashboard {
            None
        } else {
            Tray(send).spawn().map_err(|e| eprintln!("{e}")).ok()
        };
        let (modes, mode_rx) = channel();
        thread::spawn(move || {
            let mut mode = (dashboard, false, false);
            let mut data = Live::default();
            loop {
                if let Some(new) = mode_rx.try_iter().last() {
                    mode = new;
                }
                if mode.0 {
                    data.sample();
                } else if mode.2 {
                    data.clock = output("date", &["+%H:%M"]);
                }
                let locked = if !mode.1 {
                    String::new()
                } else {
                    output(
                        "loginctl",
                        &[
                            "show-session",
                            &std::env::var("XDG_SESSION_ID").unwrap_or("self".into()),
                            "-p",
                            "LockedHint",
                            "--value",
                        ],
                    )
                };
                if feed.send((data.clone(), locked)).is_err() {
                    break;
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if this
                    .update(cx, |s, cx| {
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
                                    cx.notify();
                                    continue;
                                }
                                Reply::Done(result) => result,
                                Reply::Synced(n, status) => {
                                    if n == s.seq {
                                        s.syncing = false;
                                        if s.closing && status.is_ok() && !s.busy {
                                            cx.quit();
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
                                                    cx.notify();
                                                }
                                            }
                                            Err(e) => {
                                                if !s.busy {
                                                    s.saved = None;
                                                    s.msg = e;
                                                    cx.notify();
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
                            cx.notify();
                        }
                        if !s.busy
                            && let Ok(a) = s.actions.try_recv()
                        {
                            s.do_action(a);
                            cx.notify();
                        }
                        if let Ok((data, locked)) = updates.try_recv() {
                            let _ = modes.send((
                                s.page == 3,
                                !dashboard && (s.cfg.lock || s.auto_off),
                                !dashboard && s.cfg.schedule,
                            ));
                            if s.page == 3 {
                                for (h, v) in s.history.iter_mut().zip(data.values) {
                                    if h.len() == 40 {
                                        h.remove(0);
                                    }
                                    h.push(v.unwrap_or(0.));
                                }
                            }
                            s.live = data;
                            if !dashboard && !s.busy && !s.syncing && s.drag.is_none() {
                                if s.cfg.lock
                                    && locked == "yes"
                                    && s.on == Some(true)
                                    && !s.auto_off
                                {
                                    s.auto_off = true;
                                    s.do_action(Action::Power(false));
                                } else if s.auto_off && locked == "no" {
                                    s.auto_off = false;
                                    s.do_action(Action::Power(true));
                                } else if s.cfg.schedule
                                    && s.on == Some(true)
                                    && s.saved == Some(s.draft)
                                    && let Some(hour) =
                                        s.live.clock.get(..2).and_then(|h| h.parse::<usize>().ok())
                                {
                                    let slot = usize::from(!(7..21).contains(&hour));
                                    if Some(slot) != s.last_slot {
                                        s.last_slot = Some(slot);
                                        s.do_action(Action::Profile(slot));
                                    }
                                }
                            }
                            if s.page == 3 || s.busy {
                                cx.notify();
                            }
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
        let mut panel = Self {
            dashboard,
            cfg: Config::load(),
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
            page: if dashboard { 3 } else { 0 },
            tx,
            seq: 0,
            syncing: false,
            reading: false,
            power_before: None,
            closing: false,
            thumb: 0.,
            icon: std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/xeneonlinux.png").to_vec(),
            )),
            rx,
            actions,
            live: Live::default(),
            history: Default::default(),
            drag: None,
            tracks: Default::default(),
            show: false,
            auto_off: false,
            last_slot: None,
            tray,
        };
        if !dashboard {
            panel.do_action(Action::Read);
        }
        panel
    }
    fn do_action(&mut self, a: Action) {
        if matches!(a, Action::Show) {
            self.show = true;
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
    fn persist(&mut self) {
        let disk = Config::load();
        if self.dashboard {
            self.cfg.profiles = disk.profiles;
            self.cfg.schedule = disk.schedule;
            self.cfg.lock = disk.lock;
        }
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
}
mod ui;
fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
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
        let status = std::process::Command::new(program).args(args).status();
        if restore && let Err(e) = device::switch(true) {
            eprintln!("{e}")
        }
        std::process::exit(status.map(|s| s.code().unwrap_or(1)).unwrap_or_else(|e| {
            eprintln!("{e}");
            127
        }));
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
                    "xeneonlinux [dashboard|status|on|off|toggle|reset|day|night|gaming|game COMMAND]"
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
    gpui_platform::application().run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1000.), px(650.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("xeneonlinux".into()),
                window_min_size: Some(size(px(840.), px(560.))),
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("Xeneon Edge");
                let panel = cx.new(|cx| Panel::start(cx, arg == "dashboard"));
                let weak = panel.downgrade();
                w.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |s, cx| {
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
    });
}
