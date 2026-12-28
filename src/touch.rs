//! Touchscreen input for the XENEON EDGE.
//!
//! The Edge's 5-point touch panel is a standard USB HID multi-touch digitizer
//! (WCH `27c0:0859`), which the kernel's `hid-multitouch` driver exposes as an
//! evdev multitouch device. GPUI's Linux backends do not subscribe to Wayland
//! touch events, so the widget display reads the evdev reports directly and
//! forwards them into GPUI's own touch gesture pipeline on the main thread.
//! GPUI then recognises taps and dispatches them as clicks to the widgets.

use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::Duration,
};

/// Set while an element has claimed the current touch as a drag (the mixer
/// faders do). A claimed touch is forwarded from the first pixel and never
/// turns into a tap or a fling.
static DRAG_CLAIMED: AtomicBool = AtomicBool::new(false);
/// Set while a finger is down on the panel.
static TOUCH_DOWN: AtomicBool = AtomicBool::new(false);

/// Claim the active touch as a drag so it arrives as absolute positions
/// instead of a tap or a scroll gesture with fling momentum.
pub fn claim_drag() {
    DRAG_CLAIMED.store(true, Ordering::Relaxed);
}

/// Drop the claim (the drag ended, or the touch was cancelled).
pub fn release_drag() {
    DRAG_CLAIMED.store(false, Ordering::Relaxed);
}

fn drag_claimed() -> bool {
    DRAG_CLAIMED.load(Ordering::Relaxed)
}

/// Whether a finger is currently touching the panel. GPUI keeps synthesizing
/// scroll events (fling momentum) after the finger lifts; this tells those
/// apart from a live drag.
pub fn touch_down() -> bool {
    TOUCH_DOWN.load(Ordering::Relaxed)
}

const EV_SYN: u16 = 0;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const MAX_SLOTS: usize = 16;
/// `INPUT_PROP_DIRECT` is property 1, which is bit 1 of the sysfs bitmask.
const PROP_DIRECT: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// A touch position in fractions of the panel's native orientation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub id: u64,
    pub phase: Phase,
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

const fn ioc_read(ty: u8, nr: u8, size: usize) -> u64 {
    (2u64 << 30) | ((size as u64) << 16) | ((ty as u64) << 8) | nr as u64
}
fn eviocgabs(abs: u16) -> u64 {
    ioc_read(b'E', 0x40 + abs as u8, std::mem::size_of::<AbsInfo>())
}

fn axis_range(fd: i32, code: u16) -> Option<(i32, i32)> {
    let mut info = AbsInfo::default();
    // SAFETY: `info` is a correctly sized buffer for EVIOCGABS.
    let rc = unsafe { libc::ioctl(fd, eviocgabs(code) as libc::c_ulong, &mut info) };
    (rc == 0 && info.maximum > info.minimum).then_some((info.minimum, info.maximum))
}

fn read_hex(path: &Path) -> Option<u128> {
    let text = fs::read_to_string(path).ok()?;
    u128::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

#[derive(Clone, Debug)]
struct Device {
    path: PathBuf,
    name: String,
    vendor: u16,
    product: u16,
    phys: String,
    score: u32,
}

/// The physical device portion of an evdev `phys` string, without the HID
/// interface suffix (`/input0`, `/input2`, ...).
fn device_base(phys: &str) -> &str {
    match phys.rsplit_once("/input") {
        Some((base, suffix))
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) =>
        {
            base
        }
        _ => phys,
    }
}

impl Device {
    fn describe(&self) -> String {
        format!(
            "{} ({:04x}:{:04x}) at {}",
            self.name,
            self.vendor,
            self.product,
            self.path.display()
        )
    }
}

/// Find the touchscreen: a direct multi-touch panel (not a touchpad or mouse).
fn discover() -> Option<Device> {
    let entries = fs::read_dir("/sys/class/input").ok()?;
    let mut best: Option<Device> = None;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(event_name) = file_name.to_str() else {
            continue;
        };
        if !event_name.starts_with("event") {
            continue;
        }
        let sys = entry.path().join("device");
        let Some(props) = read_hex(&sys.join("properties")) else {
            continue;
        };
        if (props >> PROP_DIRECT) & 1 == 0 {
            continue;
        }
        let Some(abs) = read_hex(&sys.join("capabilities/abs")) else {
            continue;
        };
        let has_abs = |bit: u32| (abs >> bit) & 1 != 0;
        if !has_abs(u32::from(ABS_MT_POSITION_X)) || !has_abs(u32::from(ABS_MT_POSITION_Y)) {
            continue;
        }
        let name = fs::read_to_string(sys.join("name"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let lower = name.to_lowercase();
        let vendor = read_hex(&sys.join("id/vendor")).unwrap_or(0) as u16;
        let product = read_hex(&sys.join("id/product")).unwrap_or(0) as u16;
        let phys = fs::read_to_string(sys.join("phys"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let mut score = 0;
        if has_abs(u32::from(ABS_MT_SLOT)) && has_abs(u32::from(ABS_MT_TRACKING_ID)) {
            score += 2; // protocol B multi-touch
        }
        if lower.contains("touch") {
            score += 2;
        }
        if lower.contains("touchscreen") || lower.contains("touch screen") {
            score += 2;
        }
        if lower.contains("xeneon") || lower.contains("corsair") {
            score += 4;
        }
        if lower.contains("wch") || vendor == 0x27c0 {
            score += 3;
        }
        let device = Device {
            path: PathBuf::from("/dev/input").join(event_name),
            name,
            vendor,
            product,
            phys,
            score,
        };
        if best
            .as_ref()
            .is_none_or(|current| device.score > current.score)
        {
            best = Some(device);
        }
    }
    best
}

#[derive(Clone, Copy, Default)]
struct Slot {
    tracking: Option<i32>,
    /// Last absolute coordinates for this slot. Retained across touches
    /// because the kernel suppresses ABS values that did not change since the
    /// previous report, so a new touch may start without any position event.
    x: Option<i32>,
    y: Option<i32>,
    emitted: Option<(i32, i32)>,
    starting: bool,
    ending: bool,
}

impl Slot {
    /// Release the contact but keep the slot's absolute coordinates.
    fn release(&mut self) {
        self.tracking = None;
        self.emitted = None;
        self.starting = false;
        self.ending = false;
    }
}

/// Decodes Linux evdev protocol-B multi-touch frames into per-contact events.
pub struct Decoder {
    slots: [Slot; MAX_SLOTS],
    current: usize,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

impl Decoder {
    fn new(min_x: i32, max_x: i32, min_y: i32, max_y: i32) -> Self {
        Self {
            slots: [Slot::default(); MAX_SLOTS],
            current: 0,
            min_x,
            max_x,
            min_y,
            max_y,
        }
    }

    fn normalize(&self, x: i32, y: i32) -> (f32, f32) {
        let nx = (x - self.min_x) as f32 / (self.max_x - self.min_x).max(1) as f32;
        let ny = (y - self.min_y) as f32 / (self.max_y - self.min_y).max(1) as f32;
        (nx.clamp(0., 1.), ny.clamp(0., 1.))
    }

    fn make(&self, id: i32, phase: Phase, x: i32, y: i32) -> Event {
        let (nx, ny) = self.normalize(x, y);
        Event {
            id: id as u64,
            phase,
            x: nx,
            y: ny,
        }
    }

    /// Feed one evdev event. Returns zero or more touch events completed on a
    /// frame boundary.
    fn feed(&mut self, kind: u16, code: u16, value: i32) -> Vec<Event> {
        match (kind, code) {
            (EV_ABS, ABS_MT_SLOT) => {
                self.current = value.clamp(0, MAX_SLOTS as i32 - 1) as usize;
                Vec::new()
            }
            (EV_ABS, ABS_MT_TRACKING_ID) => {
                let slot = &mut self.slots[self.current];
                if value >= 0 {
                    if slot.tracking.is_none() {
                        slot.tracking = Some(value);
                        slot.starting = true;
                        slot.ending = false;
                        slot.emitted = None;
                    }
                } else if slot.tracking.is_some() {
                    slot.ending = true;
                }
                Vec::new()
            }
            (EV_ABS, ABS_MT_POSITION_X) => {
                self.slots[self.current].x = Some(value);
                Vec::new()
            }
            (EV_ABS, ABS_MT_POSITION_Y) => {
                self.slots[self.current].y = Some(value);
                Vec::new()
            }
            (EV_SYN, SYN_REPORT) => self.flush(),
            (EV_SYN, SYN_DROPPED) => self.cancel_all(),
            _ => Vec::new(),
        }
    }

    fn flush(&mut self) -> Vec<Event> {
        // Collect raw coordinates first so the slots borrow ends before
        // normalising.
        let mut raw: Vec<(i32, Phase, i32, i32)> = Vec::new();
        for slot in &mut self.slots {
            if slot.ending {
                if let Some(id) = slot.tracking.take() {
                    let pos = slot
                        .x
                        .zip(slot.y)
                        .or(slot.emitted)
                        .or(Some((slot.x.unwrap_or(0), slot.y.unwrap_or(0))));
                    if let Some((x, y)) = pos {
                        raw.push((id, Phase::Ended, x, y));
                    }
                }
                slot.release();
                continue;
            }
            if slot.starting {
                if let (Some(id), Some(x), Some(y)) = (slot.tracking, slot.x, slot.y) {
                    raw.push((id, Phase::Started, x, y));
                    slot.starting = false;
                    slot.emitted = Some((x, y));
                }
                continue;
            }
            if let (Some(id), Some(x), Some(y)) = (slot.tracking, slot.x, slot.y)
                && slot.emitted != Some((x, y))
            {
                raw.push((id, Phase::Moved, x, y));
                slot.emitted = Some((x, y));
            }
        }
        raw.into_iter()
            .map(|(id, phase, x, y)| self.make(id, phase, x, y))
            .collect()
    }

    fn cancel_all(&mut self) -> Vec<Event> {
        let mut raw = Vec::new();
        for slot in &mut self.slots {
            if let Some(id) = slot.tracking.take() {
                let pos = slot
                    .x
                    .zip(slot.y)
                    .or(slot.emitted)
                    .unwrap_or((self.min_x, self.min_y));
                raw.push((id, Phase::Cancelled, pos.0, pos.1));
            }
            slot.release();
        }
        raw.into_iter()
            .map(|(id, phase, x, y)| self.make(id, phase, x, y))
            .collect()
    }
}

fn decode(bytes: &[u8]) -> (u16, u16, i32) {
    let ty = std::mem::offset_of!(libc::input_event, type_);
    let code = std::mem::offset_of!(libc::input_event, code);
    let value = std::mem::offset_of!(libc::input_event, value);
    (
        u16::from_ne_bytes([bytes[ty], bytes[ty + 1]]),
        u16::from_ne_bytes([bytes[code], bytes[code + 1]]),
        i32::from_ne_bytes([
            bytes[value],
            bytes[value + 1],
            bytes[value + 2],
            bytes[value + 3],
        ]),
    )
}

/// `EVIOCGRAB`: take exclusive ownership of the evdev node while the widget
/// screen is showing, so the compositor does not also act on the same touches.
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

/// Other evdev nodes of the same physical device. Touch panels expose a second
/// pointer-style node (`... TouchScreen Mouse`) that the compositor would treat
/// as a mouse and show a cursor for; it must be grabbed along with the touch
/// node so touches never move or display the desktop pointer.
fn siblings(device: &Device) -> Vec<PathBuf> {
    let base = device_base(&device.phys);
    if base.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir("/sys/class/input") else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("event") {
                return None;
            }
            let path = PathBuf::from("/dev/input").join(name);
            if path == device.path {
                return None;
            }
            let phys = fs::read_to_string(entry.path().join("device/phys")).ok()?;
            (device_base(phys.trim()) == base).then_some(path)
        })
        .collect();
    paths.sort();
    paths
}

fn grab(path: &Path) -> io::Result<fs::File> {
    let file = fs::File::open(path)?;
    let fd = file.as_raw_fd();
    // SAFETY: plain ioctl on our open evdev fd; the grab is released when the
    // file is closed.
    if unsafe { libc::ioctl(fd, EVIOCGRAB, 1) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

fn grab_companions(device: &Device) -> Vec<fs::File> {
    let mut held = Vec::new();
    for path in siblings(device) {
        match grab(&path) {
            Ok(file) => held.push(file),
            Err(error) => eprintln!(
                "XeneonLinux touch: could not grab {} ({error})",
                path.display()
            ),
        }
    }
    held
}

fn read_device(device: &Device, tx: &async_channel::Sender<Event>) -> io::Result<()> {
    let mut file = fs::File::open(&device.path)?;
    let fd = file.as_raw_fd();
    // Exclusive grab: while the Edge widget display is running, its touches
    // belong to the widgets, not to compositor gestures on another surface.
    // SAFETY: plain ioctl on our open evdev fd; the grab is released when the
    // file is closed.
    let grabbed = unsafe { libc::ioctl(fd, EVIOCGRAB, 1) } == 0;
    if !grabbed {
        eprintln!(
            "XeneonLinux touch: could not grab {} (another client owns it)",
            device.path.display()
        );
    }
    let (min_x, max_x) = axis_range(fd, ABS_MT_POSITION_X)
        .ok_or_else(|| io::Error::other("touchscreen has no X axis range"))?;
    let (min_y, max_y) = axis_range(fd, ABS_MT_POSITION_Y)
        .ok_or_else(|| io::Error::other("touchscreen has no Y axis range"))?;
    let mut decoder = Decoder::new(min_x, max_x, min_y, max_y);
    let record = std::mem::size_of::<libc::input_event>();
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; record * 64];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "input device closed",
            ));
        }
        pending.extend_from_slice(&buf[..n]);
        let mut consumed = 0;
        while pending.len() - consumed >= record {
            let bytes = &pending[consumed..consumed + record];
            let (kind, code, value) = decode(bytes);
            consumed += record;
            for event in decoder.feed(kind, code, value) {
                let _ = tx.try_send(event);
            }
        }
        pending.drain(..consumed);
        if tx.is_closed() {
            return Ok(());
        }
    }
}

fn reader(tx: async_channel::Sender<Event>) {
    let mut reported: Option<PathBuf> = None;
    loop {
        if tx.is_closed() {
            break;
        }
        let Some(device) = discover() else {
            if reported.take().is_some() {
                eprintln!("XeneonLinux touch: touchscreen disconnected");
            }
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        if reported.as_ref() != Some(&device.path) {
            eprintln!("XeneonLinux touch: {}", device.describe());
            reported = Some(device.path.clone());
        }
        let companions = grab_companions(&device);
        if let Err(error) = read_device(&device, &tx) {
            eprintln!(
                "XeneonLinux touch: {} stopped: {error}",
                device.path.display()
            );
            reported = None;
            thread::sleep(Duration::from_millis(500));
        }
        drop(companions);
    }
}

/// Start reading the touchscreen. Events are normalised to the panel's native
/// orientation; the returned receiver closes when the process exits.
pub fn events() -> async_channel::Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    thread::spawn(move || reader(tx));
    rx
}

/// Horizontal swipe recognised on the widget screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    /// Finger moved right to left: reveal the next page.
    Next,
    /// Finger moved left to right: reveal the previous page.
    Previous,
}

/// One decoded gesture ready for the widget screen.
#[derive(Debug)]
pub struct Input {
    /// Touch event to forward to GPUI's gesture recogniser, if any.
    pub event: Option<Event>,
    /// Page swipe recognised on release.
    pub swipe: Option<Swipe>,
}

/// How far a finger may travel (in surface pixels) and still count as a tap.
const TAP_DEADBAND: f32 = 28.0;
/// Horizontal travel (in surface pixels) that counts as a page swipe.
const SWIPE_DISTANCE: f32 = 200.0;
/// A swipe must be mostly horizontal: horizontal travel is at least this many
/// times the vertical travel.
const SWIPE_AXIS_RATIO: f32 = 1.6;

#[derive(Clone, Copy, Default)]
struct TouchState {
    start: (f32, f32),
    last: (f32, f32),
    /// Whether the finger moved beyond the tap deadband.
    moving: bool,
    /// Whether the gesture has become a horizontal page swipe.
    swiping: Option<Swipe>,
}

/// Turns raw contacts into GPUI touch events, absorbing jitter so taps stay
/// taps, and recognising horizontal swipes as page changes.
#[derive(Default)]
pub struct GestureFilter {
    touches: std::collections::HashMap<u64, TouchState>,
}

impl GestureFilter {
    fn classify(state: &TouchState) -> Option<Swipe> {
        let dx = state.last.0 - state.start.0;
        let dy = state.last.1 - state.start.1;
        if dx.abs() < SWIPE_DISTANCE || dx.abs() < dy.abs() * SWIPE_AXIS_RATIO {
            return None;
        }
        Some(if dx < 0. {
            Swipe::Next
        } else {
            Swipe::Previous
        })
    }

    /// Map a normalised native event to surface pixels and classify it.
    pub fn feed(&mut self, event: Event, rotation: Rotation, width: f32, height: f32) -> Input {
        let (nx, ny) = rotation.map(event.x, event.y);
        let x = nx * width;
        let y = ny * height;
        match event.phase {
            Phase::Started => {
                TOUCH_DOWN.store(true, Ordering::Relaxed);
                release_drag();
                self.touches.insert(
                    event.id,
                    TouchState {
                        start: (x, y),
                        last: (x, y),
                        ..Default::default()
                    },
                );
                Input {
                    event: Some(Event {
                        id: event.id,
                        phase: Phase::Started,
                        x,
                        y,
                    }),
                    swipe: None,
                }
            }
            Phase::Moved => {
                let Some(state) = self.touches.get_mut(&event.id) else {
                    return Input {
                        event: None,
                        swipe: None,
                    };
                };
                state.last = (x, y);
                // A claimed drag follows the finger from the first pixel; an
                // unclaimed touch keeps the deadband so imprecise taps still
                // register as taps.
                if !drag_claimed()
                    && !state.moving
                    && (x - state.start.0).hypot(y - state.start.1) <= TAP_DEADBAND
                {
                    return Input {
                        event: None,
                        swipe: None,
                    };
                }
                state.moving = true;
                if state.swiping.is_none() {
                    state.swiping = Self::classify(state);
                }
                Input {
                    event: Some(Event {
                        id: event.id,
                        phase: Phase::Moved,
                        x,
                        y,
                    }),
                    swipe: None,
                }
            }
            Phase::Ended => {
                TOUCH_DOWN.store(false, Ordering::Relaxed);
                release_drag();
                let Some(mut state) = self.touches.remove(&event.id) else {
                    return Input {
                        event: None,
                        swipe: None,
                    };
                };
                state.last = (x, y);
                let swipe = state.swiping.or_else(|| Self::classify(&state));
                if let Some(swipe) = swipe {
                    // Cancel the touch in GPUI so its pan state unwinds and a
                    // subsequent tap starts clean.
                    return Input {
                        event: Some(Event {
                            id: event.id,
                            phase: Phase::Cancelled,
                            x,
                            y,
                        }),
                        swipe: Some(swipe),
                    };
                }
                let (x, y) = if state.moving { (x, y) } else { state.start };
                Input {
                    event: Some(Event {
                        id: event.id,
                        phase: Phase::Ended,
                        x,
                        y,
                    }),
                    swipe: None,
                }
            }
            Phase::Cancelled => {
                TOUCH_DOWN.store(false, Ordering::Relaxed);
                release_drag();
                let Some(state) = self.touches.remove(&event.id) else {
                    return Input {
                        event: None,
                        swipe: None,
                    };
                };
                Input {
                    event: Some(Event {
                        id: event.id,
                        phase: Phase::Cancelled,
                        x: state.start.0,
                        y: state.start.1,
                    }),
                    swipe: None,
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    None,
    Left,
    Inverted,
    Right,
}

impl Rotation {
    pub fn from_code(code: u8) -> Self {
        match code {
            2 => Self::Left,
            4 => Self::Inverted,
            8 => Self::Right,
            _ => Self::None,
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Self::None => 1,
            Self::Left => 2,
            Self::Inverted => 4,
            Self::Right => 8,
        }
    }

    /// Map native panel coordinates to coordinates on the rotated output.
    pub fn map(self, x: f32, y: f32) -> (f32, f32) {
        match self {
            Self::None => (x, y),
            Self::Left => (y, 1. - x),
            Self::Inverted => (1. - x, 1. - y),
            Self::Right => (1. - y, x),
        }
    }
}

/// Rotation of the Edge output from `kscreen-doctor -j`.
pub fn parse_rotation(json: &str) -> Rotation {
    let value: Value = serde_json::from_str(json).unwrap_or_default();
    for output in value["outputs"].as_array().into_iter().flatten() {
        if !output["enabled"].as_bool().unwrap_or(true) {
            continue;
        }
        let w = output["size"]["width"].as_f64().unwrap_or(0.);
        let h = output["size"]["height"].as_f64().unwrap_or(0.);
        if w <= 0. || h <= 0. {
            continue;
        }
        let (long, short) = (w.max(h), w.min(h));
        if (long / short - 2560. / 720.).abs() < 0.06 {
            return Rotation::from_code(output["rotation"].as_u64().unwrap_or(1) as u8);
        }
    }
    Rotation::None
}

fn edge_rotation() -> Rotation {
    let output = std::process::Command::new("timeout")
        .args(["2", "kscreen-doctor", "-j"])
        .output();
    match output {
        Ok(out) if out.status.success() => parse_rotation(&String::from_utf8_lossy(&out.stdout)),
        _ => Rotation::None,
    }
}

/// Tracks the Edge output's rotation in the background; touches are mapped
/// with the latest value.
pub fn rotation_watcher() -> Arc<AtomicU8> {
    let value = Arc::new(AtomicU8::new(Rotation::None.code()));
    let shared = value.clone();
    thread::spawn(move || {
        loop {
            shared.store(edge_rotation().code(), Ordering::Relaxed);
            thread::sleep(Duration::from_secs(3));
        }
    });
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(decoder: &mut Decoder, events: &[(u16, u16, i32)]) -> Vec<Event> {
        let mut out = Vec::new();
        for &(kind, code, value) in events {
            out.extend(decoder.feed(kind, code, value));
        }
        out
    }

    fn tap(x: i32, y: i32) -> Vec<(u16, u16, i32)> {
        vec![
            (EV_ABS, ABS_MT_SLOT, 0),
            (EV_ABS, ABS_MT_TRACKING_ID, 7),
            (EV_ABS, ABS_MT_POSITION_X, x),
            (EV_ABS, ABS_MT_POSITION_Y, y),
            (EV_SYN, SYN_REPORT, 0),
            (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_SYN, SYN_REPORT, 0),
        ]
    }

    #[test]
    fn physical_device_base() {
        assert_eq!(
            device_base("usb-0000:0e:00.0-2.4/input0"),
            "usb-0000:0e:00.0-2.4"
        );
        assert_eq!(
            device_base("usb-0000:0e:00.0-2.4/input2"),
            "usb-0000:0e:00.0-2.4"
        );
        assert_eq!(device_base("usb-0000:0e:00.0-2.4"), "usb-0000:0e:00.0-2.4");
        assert_eq!(device_base(""), "");
        assert_eq!(device_base("input0"), "input0");
    }

    #[test]
    fn single_tap() {
        let mut d = Decoder::new(0, 16383, 0, 9599);
        let events = frame(&mut d, &tap(8191, 4799));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].phase, Phase::Started);
        assert_eq!(events[0].id, 7);
        assert!((events[0].x - 0.5).abs() < 0.01);
        assert!((events[0].y - 0.5).abs() < 0.01);
        assert_eq!(events[1].phase, Phase::Ended);
        assert_eq!(events[1].id, 7);
    }

    #[test]
    fn motion_is_reported() {
        let mut d = Decoder::new(0, 1000, 0, 1000);
        let events = frame(
            &mut d,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, 3),
                (EV_ABS, ABS_MT_POSITION_X, 100),
                (EV_ABS, ABS_MT_POSITION_Y, 100),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_POSITION_X, 400),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        let phases: Vec<Phase> = events.iter().map(|e| e.phase).collect();
        assert_eq!(phases, [Phase::Started, Phase::Moved, Phase::Ended]);
    }

    #[test]
    fn multiple_fingers() {
        let mut d = Decoder::new(0, 1000, 0, 1000);
        let mut events = frame(
            &mut d,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, 1),
                (EV_ABS, ABS_MT_POSITION_X, 100),
                (EV_ABS, ABS_MT_POSITION_Y, 100),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_SLOT, 1),
                (EV_ABS, ABS_MT_TRACKING_ID, 2),
                (EV_ABS, ABS_MT_POSITION_X, 900),
                (EV_ABS, ABS_MT_POSITION_Y, 900),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_ABS, ABS_MT_SLOT, 1),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].id, 1);
        assert_eq!(events[1].id, 2);
        assert_eq!(events[2].phase, Phase::Ended);
        assert_eq!(events[2].id, 1);
        assert_eq!(events[3].phase, Phase::Ended);
        assert_eq!(events[3].id, 2);
        events.clear();
    }

    #[test]
    fn dropped_frame_cancels_touches() {
        let mut d = Decoder::new(0, 1000, 0, 1000);
        let events = frame(
            &mut d,
            &[
                (EV_ABS, ABS_MT_TRACKING_ID, 5),
                (EV_ABS, ABS_MT_POSITION_X, 50),
                (EV_ABS, ABS_MT_POSITION_Y, 60),
                (EV_SYN, SYN_REPORT, 0),
                (EV_SYN, SYN_DROPPED, 0),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        assert_eq!(events[0].phase, Phase::Started);
        assert_eq!(events[1].phase, Phase::Cancelled);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn tap_filter_suppresses_jitter() {
        let mut filter = GestureFilter::default();
        let started = filter.feed(
            Event {
                id: 1,
                phase: Phase::Started,
                x: 0.5,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert_eq!(started.event.unwrap().phase, Phase::Started);
        let moved = filter.feed(
            Event {
                id: 1,
                phase: Phase::Moved,
                x: 0.503,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert!(moved.event.is_none());
        let ended = filter.feed(
            Event {
                id: 1,
                phase: Phase::Ended,
                x: 0.503,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert!(ended.swipe.is_none());
        let ended = ended.event.unwrap();
        assert_eq!(ended.phase, Phase::Ended);
        // Snaps back to the finger-down point so the tap hits where it began.
        assert!((ended.x - 1280.).abs() < 5.);
        assert!((ended.y - 360.).abs() < 5.);
    }

    #[test]
    fn tap_filter_allows_drags() {
        let mut filter = GestureFilter::default();
        filter.feed(
            Event {
                id: 2,
                phase: Phase::Started,
                x: 0.1,
                y: 0.1,
            },
            Rotation::None,
            2560.,
            720.,
        );
        let moved = filter.feed(
            Event {
                id: 2,
                phase: Phase::Moved,
                x: 0.2,
                y: 0.1,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert!(moved.event.is_some());
        assert!(moved.swipe.is_none());
    }

    #[test]
    fn swipe_left_is_next_page() {
        let mut filter = GestureFilter::default();
        filter.feed(
            Event {
                id: 4,
                phase: Phase::Started,
                x: 0.8,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        filter.feed(
            Event {
                id: 4,
                phase: Phase::Moved,
                x: 0.6,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        let end = filter.feed(
            Event {
                id: 4,
                phase: Phase::Ended,
                x: 0.5,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert_eq!(end.swipe, Some(Swipe::Next));
        // GPUI gets a cancel rather than a tap.
        assert_eq!(end.event.unwrap().phase, Phase::Cancelled);
    }

    #[test]
    fn touch_at_unchanged_position_uses_retained_coordinates() {
        let mut d = Decoder::new(0, 16383, 0, 9599);
        // First touch sets x=3199, y=4799 and lifts.
        let events = frame(
            &mut d,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, 101),
                (EV_ABS, ABS_MT_POSITION_X, 3199),
                (EV_ABS, ABS_MT_POSITION_Y, 4799),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        assert_eq!(events.len(), 2);
        // Second touch starts at the same spot: the kernel sends no position
        // events at all because neither value changed.
        let events = frame(
            &mut d,
            &[
                (EV_ABS, ABS_MT_SLOT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, 102),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_POSITION_X, 4095),
                (EV_SYN, SYN_REPORT, 0),
                (EV_ABS, ABS_MT_TRACKING_ID, -1),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        let phases: Vec<Phase> = events.iter().map(|e| e.phase).collect();
        assert_eq!(phases, [Phase::Started, Phase::Moved, Phase::Ended]);
        assert_eq!(events[0].id, 102);
        assert!((events[0].x - 3199. / 16383.).abs() < 0.001);
        assert!((events[0].y - 4799. / 9599.).abs() < 0.001);
        assert!((events[1].x - 4095. / 16383.).abs() < 0.001);
    }

    #[test]
    fn swipe_right_is_previous_page() {
        let mut filter = GestureFilter::default();
        filter.feed(
            Event {
                id: 5,
                phase: Phase::Started,
                x: 0.2,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        let end = filter.feed(
            Event {
                id: 5,
                phase: Phase::Ended,
                x: 0.55,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert_eq!(end.swipe, Some(Swipe::Previous));
    }

    #[test]
    fn diagonal_and_short_drags_are_not_swipes() {
        let mut filter = GestureFilter::default();
        filter.feed(
            Event {
                id: 6,
                phase: Phase::Started,
                x: 0.2,
                y: 0.1,
            },
            Rotation::None,
            2560.,
            720.,
        );
        let end = filter.feed(
            Event {
                id: 6,
                phase: Phase::Ended,
                x: 0.32,
                y: 0.65,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert_eq!(end.swipe, None);
        filter.feed(
            Event {
                id: 7,
                phase: Phase::Started,
                x: 0.2,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        let end = filter.feed(
            Event {
                id: 7,
                phase: Phase::Ended,
                x: 0.23,
                y: 0.5,
            },
            Rotation::None,
            2560.,
            720.,
        );
        assert_eq!(end.swipe, None);
    }

    #[test]
    fn rotation_mapping() {
        assert_eq!(Rotation::from_code(1), Rotation::None);
        assert_eq!(Rotation::from_code(2), Rotation::Left);
        assert_eq!(Rotation::from_code(4), Rotation::Inverted);
        assert_eq!(Rotation::from_code(8), Rotation::Right);
        assert_eq!(Rotation::None.map(0.25, 0.1), (0.25, 0.1));
        assert_eq!(Rotation::Inverted.map(0.25, 0.1), (0.75, 0.9));
        assert_eq!(Rotation::Right.map(0.25, 0.1), (0.9, 0.25));
        assert_eq!(Rotation::Left.map(0.25, 0.1), (0.1, 0.75));
        // Native bottom-left corner is the logical top-left after a clockwise
        // quarter turn.
        let (x, y) = Rotation::Right.map(0., 1.);
        assert!(x.abs() < 1e-6 && y.abs() < 1e-6);
    }

    #[test]
    fn kscreen_rotation() {
        let json = r#"{"outputs":[
            {"name":"DP-1","enabled":true,"rotation":1,"size":{"width":3840,"height":2160}},
            {"name":"DP-2","enabled":true,"rotation":8,"size":{"width":720,"height":2560}}
        ]}"#;
        assert_eq!(parse_rotation(json), Rotation::Right);
        assert_eq!(parse_rotation("not json"), Rotation::None);
    }
}

#[cfg(test)]
mod swipe_sequence {
    use super::*;

    fn run(
        decoder: &mut Decoder,
        filter: &mut GestureFilter,
        events: &[(u16, u16, i32)],
    ) -> Vec<Swipe> {
        let mut swipes = Vec::new();
        for &(kind, code, value) in events {
            for event in decoder.feed(kind, code, value) {
                if let Some(swipe) = filter.feed(event, Rotation::None, 2560., 720.).swipe {
                    swipes.push(swipe);
                }
            }
        }
        swipes
    }

    #[test]
    fn two_swipes_in_one_device() {
        let mut decoder = Decoder::new(0, 16383, 0, 9599);
        let mut filter = GestureFilter::default();
        let mut events = Vec::new();
        for (id, from, to) in [(101, 12159, 3199), (102, 3199, 12159)] {
            events.push((EV_ABS, ABS_MT_SLOT, 0));
            events.push((EV_ABS, ABS_MT_TRACKING_ID, id));
            events.push((EV_ABS, ABS_MT_POSITION_X, from));
            events.push((EV_ABS, ABS_MT_POSITION_Y, 4799));
            events.push((EV_SYN, SYN_REPORT, 0));
            for i in 1..=10 {
                events.push((EV_ABS, ABS_MT_POSITION_X, from + (to - from) * i / 10));
                events.push((EV_SYN, SYN_REPORT, 0));
            }
            events.push((EV_ABS, ABS_MT_TRACKING_ID, -1));
            events.push((EV_SYN, SYN_REPORT, 0));
        }
        let swipes = run(&mut decoder, &mut filter, &events);
        assert_eq!(swipes, [Swipe::Next, Swipe::Previous]);
    }
}
