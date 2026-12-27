//! Touchscreen input for the XENEON EDGE.
//!
//! The Edge exposes its 5-point touch panel as a USB-HID digitizer (Corsair
//! `1b1c:1d0d`), which Linux drives with hid-multitouch and publishes as an evdev
//! node. GPUI's Linux backends do not forward touch screen events, so the Edge
//! display reads that node directly and turns single-finger taps into clicks on its
//! own surface.

use serde_json::Value;
use std::{
    fs,
    io::Read,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const BTN_TOUCH: u16 = 0x14a;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const INPUT_PROP_DIRECT: u64 = 1 << 1;
const MAX_SLOTS: usize = 10;

/// Native panel size; used to judge how far a finger may drift during a tap.
const EDGE_WIDTH: f32 = 2560.;
const EDGE_HEIGHT: f32 = 720.;
const TAP_SLOP: f32 = 40.;
const TAP_TIME: Duration = Duration::from_millis(800);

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
fn eviocgname(len: usize) -> u64 {
    ioc_read(b'E', 0x06, len)
}
fn eviocgprop(len: usize) -> u64 {
    ioc_read(b'E', 0x20, len)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: PathBuf,
    pub name: String,
    pub min_x: i32,
    pub max_x: i32,
    pub min_y: i32,
    pub max_y: i32,
    usb_vid: u16,
}

impl Device {
    /// Higher is a better match for the Edge touchscreen.
    fn score(&self) -> u8 {
        let n = self.name.to_lowercase();
        if self.usb_vid == 0x1b1c && (n.contains("xeneon") || n.contains("corsair")) {
            4
        } else if self.usb_vid == 0x1b1c || n.contains("xeneon") {
            3
        } else if n.contains("corsair") {
            2
        } else {
            1
        }
    }
    pub fn describe(&self) -> String {
        format!(
            "{} at {} (X {}..{}, Y {}..{})",
            self.name,
            self.path.display(),
            self.min_x,
            self.max_x,
            self.min_y,
            self.max_y
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    /// Position as a fraction of the panel in its native (landscape) orientation.
    pub x: f32,
    pub y: f32,
}

/// Output rotation reported by KScreen for the Edge output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    None,
    Left,
    Inverted,
    Right,
}

impl Rotation {
    /// KScreen::Output::Rotation: None 1, Left 2, Inverted 4, Right 8.
    pub fn from_kscreen(v: u64) -> Self {
        match v {
            2 => Self::Left,
            4 => Self::Inverted,
            8 => Self::Right,
            _ => Self::None,
        }
    }
    pub fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Left => 2,
            Self::Inverted => 4,
            Self::Right => 8,
        }
    }
    pub fn from_code(v: u8) -> Self {
        Self::from_kscreen(v as u64)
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

fn abs_range(fd: i32, code: u16) -> Option<(i32, i32)> {
    let mut info = AbsInfo::default();
    // SAFETY: `info` is a valid, correctly sized buffer for EVIOCGABS.
    let rc = unsafe {
        libc::ioctl(
            fd,
            eviocgabs(code) as libc::c_ulong,
            &mut info as *mut AbsInfo,
        )
    };
    (rc == 0 && info.maximum > info.minimum).then_some((info.minimum, info.maximum))
}

fn prop_bits(fd: i32) -> u64 {
    let mut bits: u64 = 0;
    // SAFETY: `bits` is one unsigned long, the size evdev copies for EVIOCGPROP.
    let rc = unsafe {
        libc::ioctl(
            fd,
            eviocgprop(std::mem::size_of::<u64>()) as libc::c_ulong,
            &mut bits as *mut u64,
        )
    };
    if rc == 0 { bits } else { 0 }
}

fn device_name(fd: i32) -> Option<String> {
    let mut buf = [0u8; 128];
    // SAFETY: buffer and length agree with the ioctl request size.
    let rc = unsafe { libc::ioctl(fd, eviocgname(buf.len()) as libc::c_ulong, buf.as_mut_ptr()) };
    if rc <= 0 {
        return None;
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).trim().to_string())
}

/// USB vendor/product of the closest ancestor that is a USB device.
fn usb_ids(event: &Path) -> Option<(u16, u16)> {
    let name = event.file_name()?.to_str()?;
    let dev = fs::canonicalize(format!("/sys/class/input/{name}/device")).ok()?;
    for dir in dev.ancestors() {
        let vid = dir.join("idVendor");
        let pid = dir.join("idProduct");
        if let (Ok(v), Ok(p)) = (fs::read_to_string(&vid), fs::read_to_string(&pid)) {
            return Some((
                u16::from_str_radix(v.trim(), 16).ok()?,
                u16::from_str_radix(p.trim(), 16).ok()?,
            ));
        }
    }
    None
}

fn key_bits(fd: i32) -> [u64; 8] {
    let mut bits = [0u64; 8];
    // SAFETY: EVIOCGBIT(EV_KEY, len) fills `bits`; len matches the buffer.
    let rc = unsafe {
        libc::ioctl(
            fd,
            ioc_read(b'E', 0x20 + EV_KEY as u8, bits.len() * 8) as libc::c_ulong,
            bits.as_mut_ptr(),
        )
    };
    if rc < 0 { [0; 8] } else { bits }
}
fn has_key_bit(bits: &[u64; 8], code: u16) -> bool {
    bits[(code / 64) as usize] >> (code % 64) & 1 != 0
}

fn probe(path: &Path) -> Option<Device> {
    let file = fs::File::open(path).ok()?;
    let fd = file.as_raw_fd();
    let (min_x, max_x, min_y, max_y) = match (
        abs_range(fd, ABS_MT_POSITION_X),
        abs_range(fd, ABS_MT_POSITION_Y),
    ) {
        (Some(x), Some(y)) => (x.0, x.1, y.0, y.1),
        // Some touch screens report single-touch only; require BTN_TOUCH so a
        // joystick's axes cannot be mistaken for a panel.
        _ => {
            let keys = key_bits(fd);
            if !has_key_bit(&keys, BTN_TOUCH) {
                return None;
            }
            let x = abs_range(fd, ABS_X)?;
            let y = abs_range(fd, ABS_Y)?;
            (x.0, x.1, y.0, y.1)
        }
    };
    let name = device_name(fd).unwrap_or_default();
    let lower = name.to_lowercase();
    let direct = prop_bits(fd) & INPUT_PROP_DIRECT != 0;
    let (usb_vid, _) = usb_ids(path).unwrap_or((0, 0));
    let corsair = usb_vid == 0x1b1c;
    let named = lower.contains("xeneon") || lower.contains("corsair");
    // Indirect multitouch devices are touchpads; ignore them.
    if !direct && !corsair && !named {
        return None;
    }
    Some(Device {
        path: path.to_path_buf(),
        name,
        min_x,
        max_x,
        min_y,
        max_y,
        usb_vid,
    })
}

/// Find the Edge touchscreen among the current input devices.
pub fn discover() -> Option<Device> {
    let mut best: Option<Device> = None;
    for entry in fs::read_dir("/sys/class/input").ok()?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with("event") {
            continue;
        }
        let path = PathBuf::from("/dev/input").join(name);
        if let Some(dev) = probe(&path)
            && best.as_ref().is_none_or(|b| dev.score() > b.score())
        {
            best = Some(dev);
        }
    }
    best
}

#[derive(Clone, Copy, Debug)]
struct Event {
    kind: u16,
    code: u16,
    value: i32,
}

const UNKNOWN: i32 = i32::MIN;

#[derive(Clone, Copy)]
struct Finger {
    active: bool,
    down: Option<Instant>,
    x: i32,
    y: i32,
    start_x: i32,
    start_y: i32,
    /// Whether the starting coordinate on that axis has been recorded.
    sx: bool,
    sy: bool,
}
impl Default for Finger {
    fn default() -> Self {
        Self {
            active: false,
            down: None,
            x: UNKNOWN,
            y: UNKNOWN,
            start_x: 0,
            start_y: 0,
            sx: false,
            sy: false,
        }
    }
}

/// Decodes evdev multitouch reports into single-finger taps.
struct Detector {
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    fingers: [Finger; MAX_SLOTS],
    current: usize,
    primary: Option<usize>,
    saw_mt: bool,
}

impl Detector {
    fn new(dev: &Device) -> Self {
        Self {
            min_x: dev.min_x,
            max_x: dev.max_x,
            min_y: dev.min_y,
            max_y: dev.max_y,
            fingers: [Finger::default(); MAX_SLOTS],
            current: 0,
            primary: None,
            saw_mt: false,
        }
    }
    fn fraction(&self, x: i32, y: i32) -> Tap {
        let fx = (x - self.min_x) as f32 / (self.max_x - self.min_x) as f32;
        let fy = (y - self.min_y) as f32 / (self.max_y - self.min_y) as f32;
        Tap {
            x: fx.clamp(0., 1.),
            y: fy.clamp(0., 1.),
        }
    }
    fn down(&mut self, slot: usize, now: Instant) {
        if self.fingers[slot].active {
            return;
        }
        let last = self.fingers[slot];
        // Some panels report positions before the tracking id in the same frame,
        // so a coordinate that already arrived belongs to this new touch.
        self.fingers[slot] = Finger {
            active: true,
            down: Some(now),
            x: last.x,
            y: last.y,
            start_x: last.x,
            start_y: last.y,
            sx: last.x != UNKNOWN,
            sy: last.y != UNKNOWN,
        };
        if self.primary.is_none() {
            self.primary = Some(slot);
        }
    }
    fn position(&mut self, slot: usize, x: Option<i32>, y: Option<i32>) {
        let f = &mut self.fingers[slot];
        if let Some(x) = x {
            f.x = x;
            if f.active && !f.sx {
                f.start_x = x;
                f.sx = true;
            }
        }
        if let Some(y) = y {
            f.y = y;
            if f.active && !f.sy {
                f.start_y = y;
                f.sy = true;
            }
        }
    }
    fn up(&mut self, slot: usize, now: Instant) -> Option<Tap> {
        let f = self.fingers[slot];
        if !f.active {
            return None;
        }
        let others = self
            .fingers
            .iter()
            .enumerate()
            .filter(|(i, other)| *i != slot && other.active)
            .count();
        self.fingers[slot].active = false;
        // Drop the old coordinates so they cannot be mistaken for the next touch.
        self.fingers[slot].x = UNKNOWN;
        self.fingers[slot].y = UNKNOWN;
        let was_primary = self.primary == Some(slot);
        if was_primary {
            self.primary = None;
        }
        // Multi-finger touches are gestures, not widget clicks.
        if !was_primary || others > 0 || !f.sx || !f.sy || f.x == UNKNOWN || f.y == UNKNOWN {
            return None;
        }
        let held = now.saturating_duration_since(f.down.unwrap_or(now));
        let dx = (f.x - f.start_x) as f32 / (self.max_x - self.min_x) as f32 * EDGE_WIDTH;
        let dy = (f.y - f.start_y) as f32 / (self.max_y - self.min_y) as f32 * EDGE_HEIGHT;
        if held > TAP_TIME || dx.hypot(dy) > TAP_SLOP {
            return None;
        }
        Some(self.fraction(f.x, f.y))
    }
    fn feed(&mut self, ev: Event, now: Instant) -> Option<Tap> {
        match (ev.kind, ev.code) {
            (EV_ABS, ABS_MT_SLOT) => {
                self.current = (ev.value.max(0) as usize).min(MAX_SLOTS - 1);
                None
            }
            (EV_ABS, ABS_MT_TRACKING_ID) => {
                self.saw_mt = true;
                let slot = self.current;
                if ev.value >= 0 {
                    self.down(slot, now);
                    None
                } else {
                    self.up(slot, now)
                }
            }
            (EV_ABS, ABS_MT_POSITION_X) => {
                self.saw_mt = true;
                let slot = self.current;
                self.position(slot, Some(ev.value), None);
                None
            }
            (EV_ABS, ABS_MT_POSITION_Y) => {
                self.saw_mt = true;
                let slot = self.current;
                self.position(slot, None, Some(ev.value));
                None
            }
            // Single-touch protocol fallback.
            (EV_ABS, ABS_X) if !self.saw_mt => {
                self.position(0, Some(ev.value), None);
                None
            }
            (EV_ABS, ABS_Y) if !self.saw_mt => {
                self.position(0, None, Some(ev.value));
                None
            }
            (EV_KEY, BTN_TOUCH) if !self.saw_mt => {
                if ev.value != 0 {
                    self.down(0, now);
                    let f = &mut self.fingers[0];
                    f.start_x = f.x;
                    f.start_y = f.y;
                    f.sx = true;
                    f.sy = true;
                    None
                } else {
                    self.up(0, now)
                }
            }
            _ => None,
        }
    }
}

const EVENT_SIZE: usize = if cfg!(target_pointer_width = "64") {
    24
} else {
    16
};
fn decode(buf: &[u8]) -> Event {
    let off = if cfg!(target_pointer_width = "64") {
        16
    } else {
        8
    };
    Event {
        kind: u16::from_ne_bytes([buf[off], buf[off + 1]]),
        code: u16::from_ne_bytes([buf[off + 2], buf[off + 3]]),
        value: i32::from_ne_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]),
    }
}

fn read_loop(device: &Device, tx: &Sender<Tap>) -> std::io::Result<()> {
    let mut file = fs::File::open(&device.path)?;
    let mut detector = Detector::new(device);
    let mut buf = [0u8; EVENT_SIZE];
    loop {
        file.read_exact(&mut buf)?;
        if let Some(tap) = detector.feed(decode(&buf), Instant::now())
            && tx.send(tap).is_err()
        {
            return Ok(());
        }
    }
}

/// Stream taps from the Edge touchscreen, finding the device again if it is
/// plugged in after the app started.
pub fn watch() -> Receiver<Tap> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut warned = false;
        loop {
            match discover() {
                Some(dev) => {
                    warned = false;
                    let _ = read_loop(&dev, &tx);
                    thread::sleep(Duration::from_secs(1));
                }
                None => {
                    if !warned {
                        eprintln!("XeneonLinux: no Edge touchscreen on /dev/input yet");
                        warned = true;
                    }
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    });
    rx
}

/// USB id the Edge advertises for its touchscreen interface.
pub const EDGE_VID: u16 = 0x1b1c;
pub const EDGE_PID: u16 = 0x1d0d;

/// Whether the Edge's USB touch interface is on the bus at all.
pub fn usb_present() -> Option<PathBuf> {
    for entry in fs::read_dir("/sys/bus/usb/devices").ok()?.flatten() {
        let p = entry.path();
        let vid = fs::read_to_string(p.join("idVendor")).unwrap_or_default();
        let pid = fs::read_to_string(p.join("idProduct")).unwrap_or_default();
        let v = u16::from_str_radix(vid.trim(), 16).unwrap_or(0);
        let d = u16::from_str_radix(pid.trim(), 16).unwrap_or(0);
        if v == EDGE_VID && d == EDGE_PID {
            return Some(p);
        }
    }
    None
}

/// Whether the running kernel can provide the hid-multitouch driver.
pub fn multitouch_driver() -> (bool, bool) {
    let loaded = Path::new("/sys/module/hid_multitouch").exists();
    let rel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .trim()
        .to_string();
    let base = PathBuf::from("/lib/modules").join(&rel);
    let mut builtin = false;
    if let Ok(list) = fs::read_to_string(base.join("modules.builtin")) {
        builtin = list.contains("hid-multitouch");
    }
    let module = base.join("kernel/drivers/hid");
    let present = builtin
        || fs::read_dir(&module)
            .map(|d| {
                d.flatten().any(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("hid-multitouch")
                })
            })
            .unwrap_or(false);
    (loaded || present, loaded)
}

/// Human-readable explanation of why touch is or is not available.
pub fn diagnose() -> String {
    if let Some(dev) = discover() {
        return format!("Touchscreen ready: {}", dev.describe());
    }
    let mut lines = Vec::new();
    match usb_present() {
 None => lines.push(
 "The Edge's USB touch interface (Corsair 1b1c:1d0d) is not on the USB bus. Its USB-C cable both powers the Edge and carries touch, so plug that cable into a USB data port on this PC (the included USB-C cable or the USB-C to internal USB 2.0 header cable), not a charger-only port."
 .to_string(),
 ),
 Some(path) => {
 let driver = fs::read_to_string(path.join("driver"))
 .ok()
 .map(|p| p.trim().rsplit('/').next().unwrap_or("").to_string());
 lines.push(format!(
 "The Edge's USB touch interface is connected ({}), driver: {}.",
 path.display(),
 driver.as_deref().unwrap_or("none bound")
 ));
 let (avail, loaded) = multitouch_driver();
 if !avail {
 let rel = fs::read_to_string("/proc/sys/kernel/osrelease")
 .unwrap_or_default()
 .trim()
 .to_string();
 lines.push(format!(
 "Kernel {rel} has no hid-multitouch module on disk (the kernel package was updated after boot), so the touchscreen cannot bind. Reboot into the installed kernel, then run this check again."
 ));
 } else if !loaded && driver.as_deref() != Some("hid-multitouch") {
 lines.push(
 "Run `sudo modprobe hid-multitouch` or replug the USB-C cable so the kernel can bind the multi-touch driver."
 .to_string(),
 );
 }
 }
 }
    let (_, loaded) = multitouch_driver();
    if !loaded && usb_present().is_none() {
        let rel = fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim()
            .to_string();
        let base = PathBuf::from("/lib/modules").join(&rel);
        if !base.exists() {
            lines.push(format!(
 "Kernel {rel} is running without its module tree (a newer kernel is installed), so hid-multitouch cannot load until you reboot."
 ));
        }
    }
    lines.join("\n")
}

/// Rotation of the Edge output according to `kscreen-doctor -j`.
pub fn parse_rotation(json: &str) -> Rotation {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    for o in v["outputs"].as_array().into_iter().flatten() {
        if !o["enabled"].as_bool().unwrap_or(true) {
            continue;
        }
        let w = o["size"]["width"].as_f64().unwrap_or(0.);
        let h = o["size"]["height"].as_f64().unwrap_or(0.);
        if w <= 0. || h <= 0. {
            continue;
        }
        let (long, short) = (w.max(h), w.min(h));
        if (long / short - 2560. / 720.).abs() < 0.06 {
            return Rotation::from_kscreen(o["rotation"].as_u64().unwrap_or(1));
        }
    }
    Rotation::None
}

pub fn edge_rotation() -> Rotation {
    parse_rotation(&crate::live::output("kscreen-doctor", &["-j"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> Device {
        Device {
            path: PathBuf::from("/dev/input/event0"),
            name: "XENEON EDGE".into(),
            min_x: 0,
            max_x: 2559,
            min_y: 0,
            max_y: 719,
            usb_vid: 0x1b1c,
        }
    }
    fn ev(kind: u16, code: u16, value: i32) -> Event {
        Event { kind, code, value }
    }
    fn tap_sequence(d: &mut Detector, t: Instant, x: i32, y: i32, hold: Duration) -> Option<Tap> {
        let mut out = None;
        for e in [
            ev(EV_ABS, ABS_MT_SLOT, 0),
            ev(EV_ABS, ABS_MT_TRACKING_ID, 1),
            ev(EV_ABS, ABS_MT_POSITION_X, x),
            ev(EV_ABS, ABS_MT_POSITION_Y, y),
        ] {
            out = out.or(d.feed(e, t));
        }
        let up = t + hold;
        out = out.or(d.feed(ev(EV_ABS, ABS_MT_TRACKING_ID, -1), up));
        out.or(d.feed(ev(EV_KEY, BTN_TOUCH, 0), up))
    }

    #[test]
    fn taps_map_to_fractions() {
        let mut d = Detector::new(&device());
        let t = Instant::now();
        let tap = tap_sequence(&mut d, t, 1279, 359, Duration::from_millis(80)).unwrap();
        assert!((tap.x - 0.5).abs() < 0.01);
        assert!((tap.y - 0.5).abs() < 0.01);
        let tap = tap_sequence(
            &mut d,
            t + Duration::from_secs(1),
            0,
            0,
            Duration::from_millis(80),
        )
        .unwrap();
        assert_eq!(tap, Tap { x: 0., y: 0. });
    }

    #[test]
    fn ignores_long_press_and_drag() {
        let mut d = Detector::new(&device());
        let t = Instant::now();
        assert!(tap_sequence(&mut d, t, 100, 100, Duration::from_millis(1200)).is_none());
        // Drag: move the finger before lifting.
        let t = t + Duration::from_secs(2);
        for e in [
            ev(EV_ABS, ABS_MT_TRACKING_ID, 2),
            ev(EV_ABS, ABS_MT_POSITION_X, 100),
            ev(EV_ABS, ABS_MT_POSITION_Y, 100),
        ] {
            d.feed(e, t);
        }
        d.feed(
            ev(EV_ABS, ABS_MT_POSITION_X, 400),
            t + Duration::from_millis(50),
        );
        assert!(
            d.feed(
                ev(EV_ABS, ABS_MT_TRACKING_ID, -1),
                t + Duration::from_millis(90)
            )
            .is_none()
        );
    }

    #[test]
    fn second_finger_is_not_a_tap() {
        let mut d = Detector::new(&device());
        let t = Instant::now();
        for e in [
            ev(EV_ABS, ABS_MT_SLOT, 0),
            ev(EV_ABS, ABS_MT_TRACKING_ID, 1),
            ev(EV_ABS, ABS_MT_POSITION_X, 100),
            ev(EV_ABS, ABS_MT_POSITION_Y, 100),
            ev(EV_ABS, ABS_MT_SLOT, 1),
            ev(EV_ABS, ABS_MT_TRACKING_ID, 2),
            ev(EV_ABS, ABS_MT_POSITION_X, 500),
            ev(EV_ABS, ABS_MT_POSITION_Y, 300),
        ] {
            d.feed(e, t);
        }
        // First finger lifts while the second is still down: no tap.
        d.feed(ev(EV_ABS, ABS_MT_SLOT, 0), t + Duration::from_millis(60));
        assert!(
            d.feed(
                ev(EV_ABS, ABS_MT_TRACKING_ID, -1),
                t + Duration::from_millis(60)
            )
            .is_none()
        );
    }

    #[test]
    fn coordinates_before_tracking_id() {
        let mut d = Detector::new(&device());
        let t = Instant::now();
        let mut tap = None;
        for e in [
            ev(EV_ABS, ABS_MT_SLOT, 0),
            ev(EV_ABS, ABS_MT_POSITION_X, 2000),
            ev(EV_ABS, ABS_MT_POSITION_Y, 600),
            ev(EV_ABS, ABS_MT_TRACKING_ID, 7),
        ] {
            tap = tap.or(d.feed(e, t));
        }
        tap = tap.or(d.feed(
            ev(EV_ABS, ABS_MT_TRACKING_ID, -1),
            t + Duration::from_millis(60),
        ));
        let tap = tap.expect("tap should be recognised");
        assert!((tap.x - 2000. / 2559.).abs() < 0.01);
        assert!((tap.y - 600. / 719.).abs() < 0.01);
    }

    #[test]
    fn rotation_mapping() {
        assert_eq!(Rotation::from_kscreen(1), Rotation::None);
        assert_eq!(Rotation::from_kscreen(2), Rotation::Left);
        assert_eq!(Rotation::from_kscreen(4), Rotation::Inverted);
        assert_eq!(Rotation::from_kscreen(8), Rotation::Right);
        let p = (0.25, 0.1);
        assert_eq!(Rotation::None.map(p.0, p.1), (0.25, 0.1));
        assert_eq!(Rotation::Inverted.map(p.0, p.1), (0.75, 0.9));
        assert_eq!(Rotation::Right.map(p.0, p.1), (0.9, 0.25));
        assert_eq!(Rotation::Left.map(p.0, p.1), (0.1, 0.75));
        // Corners line up: native bottom-left is the top-left of a CW rotated screen.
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
