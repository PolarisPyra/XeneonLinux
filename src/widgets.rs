//! Widget layout model mirroring iCUE's Dashboard LCD rules for the XENEON EDGE.
//!
//! iCUE places widgets on six anchor slots (`WidgetScreenCapabilities.landscapeGrid`), ordered
//! column-major: slot = column * 2 + row in landscape. Sizes cover 1x1 (S), 1x2 (M), 2x2 (L)
//! and 3x2 (XL) cells. Portrait uses the same slots stacked vertically.
use serde::{Deserialize, Serialize};

pub const SLOTS: usize = 6;
pub const COLS: usize = 3;
pub const ROWS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    ImageVideo,
    Gallery,
    IFrame,
    LaunchApp,
    TwitchChat,
    YouTube,
    SensorChart,
    VolumeControl,
    VolumeFaders,
    Media,
    Notifications,
    DigitalClock,
    FlipClock,
    AnalogClock,
    TwoSensors,
}

/// Widget catalog in iCUE's panel order.
pub const CATALOG: [Kind; 15] = [
    Kind::ImageVideo,
    Kind::Gallery,
    Kind::IFrame,
    Kind::LaunchApp,
    Kind::TwitchChat,
    Kind::YouTube,
    Kind::SensorChart,
    Kind::VolumeControl,
    Kind::VolumeFaders,
    Kind::Media,
    Kind::Notifications,
    Kind::DigitalClock,
    Kind::FlipClock,
    Kind::AnalogClock,
    Kind::TwoSensors,
];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::ImageVideo => "Image/Video",
            Kind::Gallery => "Gallery",
            Kind::IFrame => "iFrame",
            Kind::LaunchApp => "Launch App",
            Kind::TwitchChat => "Twitch Chat",
            Kind::YouTube => "YouTube Video",
            Kind::SensorChart => "Sensor Chart",
            Kind::VolumeControl => "Volume Control",
            Kind::VolumeFaders => "Volume Faders",
            Kind::Media => "Media",
            Kind::Notifications => "Notifications",
            Kind::DigitalClock => "Digital Clock",
            Kind::FlipClock => "Flip Clock",
            Kind::AnalogClock => "Analog Clock",
            Kind::TwoSensors => "2 Sensors",
        }
    }
    pub fn info(self) -> &'static str {
        match self {
            Kind::ImageVideo => "Show an image or animated GIF.",
            Kind::Gallery => "Cycle through every image in a folder as a slideshow.",
            Kind::IFrame => "Pin a web page. Tapping the widget opens it in a browser app window.",
            Kind::LaunchApp => "Start your favorite applications from the Edge.",
            Kind::TwitchChat => "Read a channel's live Twitch chat.",
            Kind::YouTube => "Pin a YouTube video. Tapping the widget opens it.",
            Kind::SensorChart => "Plot a system sensor over time.",
            Kind::VolumeControl => "Adjust the output volume and per-app mixer.",
            Kind::VolumeFaders => {
                "Vertical faders for output and app volume, with app icons and play/pause controls."
            }
            Kind::Media => "Show what's playing and control playback.",
            Kind::Notifications => "Show desktop notifications on the Edge.",
            Kind::DigitalClock => "Large digital time and date.",
            Kind::FlipClock => "Split-flap style time display.",
            Kind::AnalogClock => "Classic analog clock face.",
            Kind::TwoSensors => "Two sensors side by side as gauges.",
        }
    }
    /// Whether the widget fills the whole Edge screen with no inset or rounded
    /// corners, like a full-screen mixer.
    pub fn full_bleed(self) -> bool {
        matches!(self, Kind::VolumeFaders)
    }
    pub fn default_size(self) -> Size {
        match self {
            Kind::Media
            | Kind::TwitchChat
            | Kind::VolumeControl
            | Kind::VolumeFaders
            | Kind::Notifications => Size::M,
            _ => Size::S,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Size {
    #[default]
    S,
    M,
    L,
    XL,
}
pub const SIZES: [Size; 4] = [Size::S, Size::M, Size::L, Size::XL];
impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Size::S => "S",
            Size::M => "M",
            Size::L => "L",
            Size::XL => "XL",
        }
    }
    /// Footprint in landscape cells (columns, rows).
    pub fn cells(self) -> (usize, usize) {
        match self {
            Size::S => (1, 1),
            Size::M => (1, 2),
            Size::L => (2, 2),
            Size::XL => (3, 2),
        }
    }
}

/// Sensors exposed to Sensor Chart and 2 Sensors widgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Sensor {
    #[default]
    CpuLoad,
    CpuTemp,
    Memory,
    GpuLoad,
    GpuTemp,
    GpuPower,
    Vram,
    NvmeTemp,
}
pub const SENSORS: [Sensor; 8] = [
    Sensor::CpuLoad,
    Sensor::CpuTemp,
    Sensor::Memory,
    Sensor::GpuLoad,
    Sensor::GpuTemp,
    Sensor::GpuPower,
    Sensor::Vram,
    Sensor::NvmeTemp,
];
impl Sensor {
    pub fn index(self) -> usize {
        SENSORS.iter().position(|s| *s == self).unwrap()
    }
    pub fn name(self) -> &'static str {
        match self {
            Sensor::CpuLoad => "CPU Load",
            Sensor::CpuTemp => "CPU Temp",
            Sensor::Memory => "Memory",
            Sensor::GpuLoad => "GPU Load",
            Sensor::GpuTemp => "GPU Temp",
            Sensor::GpuPower => "GPU Power",
            Sensor::Vram => "VRAM",
            Sensor::NvmeTemp => "NVMe Temp",
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Sensor::CpuTemp | Sensor::GpuTemp | Sensor::NvmeTemp => "°C",
            Sensor::GpuPower => "W",
            _ => "%",
        }
    }
    /// Full-scale value for gauges and charts.
    pub fn max(self) -> f32 {
        match self {
            Sensor::CpuTemp | Sensor::GpuTemp | Sensor::NvmeTemp => 100.,
            Sensor::GpuPower => 300.,
            _ => 100.,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Image file, gallery folder, or page URL depending on the widget.
    pub path: String,
    pub delay: u32,
    pub channel: String,
    pub sensors: [Sensor; 2],
    pub apps: Vec<App>,
    pub h24: bool,
    pub seconds: bool,
    pub fill: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            path: String::new(),
            delay: 5,
            channel: String::new(),
            sensors: [Sensor::CpuLoad, Sensor::GpuTemp],
            apps: Vec::new(),
            h24: true,
            seconds: false,
            fill: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: u64,
    pub kind: Kind,
    pub size: Size,
    pub slot: usize,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Page {
    pub widgets: Vec<Widget>,
}

/// Widget appearance, matching iCUE's "Screens Personalization" panel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub background: u32,
    pub widget: u32,
    pub accent: u32,
    pub text: u32,
    /// Widget transparency, 0 (opaque) to 100.
    pub transparency: u8,
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            background: 0x000000,
            widget: 0x1c1c1e,
            accent: 0xece81a,
            text: 0xffffff,
            transparency: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// "Show iCUE Widgets": render the widget screen on the Edge. On by default.
    pub show: bool,
    pub portrait: bool,
    pub pages: Vec<Page>,
    /// Page shown on the Edge. Chosen in the editor, never switched automatically.
    pub active_page: usize,
    pub theme: Theme,
    pub wallpaper: String,
    pub next_id: u64,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            show: true,
            portrait: false,
            pages: vec![Page::default()],
            active_page: 0,
            theme: Theme::default(),
            wallpaper: String::new(),
            next_id: 1,
        }
    }
}

/// Cells covered by a widget of `size` anchored at `slot`, or None if it would overflow the grid.
pub fn cells(slot: usize, size: Size) -> Option<Vec<usize>> {
    let (col, row) = (slot / ROWS, slot % ROWS);
    let (w, h) = size.cells();
    if slot >= SLOTS || col + w > COLS || row + h > ROWS {
        return None;
    }
    let mut v = Vec::new();
    for c in col..col + w {
        for r in row..row + h {
            v.push(c * ROWS + r);
        }
    }
    Some(v)
}

impl Page {
    /// Whether a widget could occupy `slot` at `size`, ignoring the widget with id `except`.
    pub fn fits(&self, slot: usize, size: Size, except: Option<u64>) -> bool {
        let Some(want) = cells(slot, size) else {
            return false;
        };
        self.widgets
            .iter()
            .filter(|w| Some(w.id) != except)
            .all(|w| {
                cells(w.slot, w.size)
                    .unwrap_or_default()
                    .iter()
                    .all(|c| !want.contains(c))
            })
    }
    /// Anchor nearest to `slot` for a widget of `size`, clamped into the grid.
    pub fn clamp_slot(slot: usize, size: Size) -> usize {
        let (w, h) = size.cells();
        // Shift the anchor back so a widget near the right/bottom edge can still grow.
        let col = (slot / ROWS).min(COLS - w);
        let row = (slot % ROWS).min(ROWS - h);
        col * ROWS + row
    }
    /// Find an anchor for a resized widget, preferring its current slot.
    pub fn anchor_for(&self, current: usize, size: Size, except: Option<u64>) -> Option<usize> {
        let preferred = Self::clamp_slot(current, size);
        std::iter::once(preferred)
            .chain(0..SLOTS)
            .find(|s| self.fits(*s, size, except))
    }
}

impl Layout {
    pub fn add(&mut self, page: usize, slot: usize, kind: Kind) -> Option<u64> {
        let p = self.pages.get_mut(page)?;
        let size = [kind.default_size(), Size::S]
            .into_iter()
            .find(|s| p.fits(slot, *s, None))?;
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        p.widgets.push(Widget {
            id,
            kind,
            size,
            slot,
            settings: Settings::default(),
        });
        Some(id)
    }
    /// Add a widget at `slot` in its kind's default size, removing any widgets
    /// already covering that space. Returns the new widget's id and how many
    /// existing widgets were replaced.
    pub fn place_replacing(&mut self, page: usize, slot: usize, kind: Kind) -> Option<(u64, usize)> {
        let want = cells(slot, kind.default_size())?;
        let replaced = {
            let p = self.pages.get_mut(page)?;
            let before = p.widgets.len();
            p.widgets.retain(|w| {
                cells(w.slot, w.size)
                    .unwrap_or_default()
                    .iter()
                    .all(|c| !want.contains(c))
            });
            before - p.widgets.len()
        };
        let id = self.add(page, slot, kind)?;
        Some((id, replaced))
    }
    pub fn find(&self, id: u64) -> Option<(usize, usize)> {
        self.pages
            .iter()
            .enumerate()
            .find_map(|(pi, p)| p.widgets.iter().position(|w| w.id == id).map(|wi| (pi, wi)))
    }
    pub fn widget_mut(&mut self, id: u64) -> Option<&mut Widget> {
        let (p, w) = self.find(id)?;
        Some(&mut self.pages[p].widgets[w])
    }
    pub fn resize(&mut self, id: u64, size: Size) -> bool {
        let Some((pi, wi)) = self.find(id) else {
            return false;
        };
        let page = &self.pages[pi];
        match page.anchor_for(page.widgets[wi].slot, size, Some(id)) {
            Some(slot) => {
                let w = &mut self.pages[pi].widgets[wi];
                w.slot = slot;
                w.size = size;
                true
            }
            None => false,
        }
    }
    pub fn remove(&mut self, id: u64) {
        for p in &mut self.pages {
            p.widgets.retain(|w| w.id != id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clamp() {
        // S keeps its cell.
        assert_eq!(Page::clamp_slot(0, Size::S), 0);
        assert_eq!(Page::clamp_slot(5, Size::S), 5);
        // M is a full-height column, so it always anchors on the top row.
        assert_eq!(Page::clamp_slot(1, Size::M), 0);
        assert_eq!(Page::clamp_slot(5, Size::M), 4);
        // L is two columns wide, so column 2 falls back to column 1.
        assert_eq!(Page::clamp_slot(4, Size::L), 2);
        assert_eq!(Page::clamp_slot(1, Size::L), 0);
        // XL fills the page.
        assert_eq!(Page::clamp_slot(5, Size::XL), 0);
    }
    #[test]
    fn grid() {
        assert_eq!(cells(0, Size::S), Some(vec![0]));
        assert_eq!(cells(2, Size::M), Some(vec![2, 3]));
        assert_eq!(cells(1, Size::M), None);
        assert_eq!(cells(2, Size::L), Some(vec![2, 3, 4, 5]));
        assert_eq!(cells(4, Size::L), None);
        assert_eq!(cells(0, Size::XL).map(|v| v.len()), Some(6));
    }
    #[test]
    fn placing_replaces_what_is_underneath() {
        let mut l = Layout::default();
        // Fill the page completely with six small widgets.
        for slot in 0..SLOTS {
            l.add(0, slot, Kind::DigitalClock).unwrap();
        }
        assert_eq!(l.pages[0].widgets.len(), SLOTS);
        // Media defaults to M (two cells in one column), so dropping it on
        // slot 2 replaces the two small widgets it covers.
        let (id, replaced) = l.place_replacing(0, 2, Kind::Media).unwrap();
        assert_eq!(replaced, 2);
        assert_eq!(l.pages[0].widgets.len(), SLOTS - 1);
        let w = l.pages[0].widgets.iter().find(|w| w.id == id).unwrap();
        assert_eq!((w.kind, w.size, w.slot), (Kind::Media, Size::M, 2));
        // Dropping on the other two full-height anchors still replaces only
        // what is underneath, leaving the M widget alone.
        let (c, replaced) = l.place_replacing(0, 0, Kind::DigitalClock).unwrap();
        assert_eq!(replaced, 1);
        let w = l.pages[0].widgets.iter().find(|w| w.id == c).unwrap();
        assert_eq!((w.size, w.slot), (Size::S, 0));
        // An anchor that cannot hold the default size is refused before
        // anything is removed.
        let before = l.pages[0].widgets.len();
        assert!(l.place_replacing(0, 1, Kind::Media).is_none());
        assert_eq!(l.pages[0].widgets.len(), before);
        // A page-filling widget takes the whole page out.
        l.pages[0].widgets.retain(|w| w.id == id);
        assert!(l.resize(id, Size::XL));
        let (_, replaced) = l.place_replacing(0, 5, Kind::DigitalClock).unwrap();
        assert_eq!(replaced, 1);
        assert_eq!(l.pages[0].widgets.len(), 1);
        assert_eq!(l.pages[0].widgets[0].kind, Kind::DigitalClock);
    }
    #[test]
    fn placement() {
        let mut l = Layout::default();
        let a = l.add(0, 0, Kind::Media).unwrap();
        assert_eq!(l.pages[0].widgets[0].size, Size::M);
        assert!(l.add(0, 1, Kind::DigitalClock).is_none());
        let b = l.add(0, 4, Kind::DigitalClock).unwrap();
        assert!(!l.resize(b, Size::XL));
        assert!(l.resize(b, Size::M));
        assert!(l.resize(a, Size::S));
        assert!(l.resize(b, Size::L));
        assert_eq!(l.pages[0].widgets[1].slot, 2);
        l.remove(a);
        assert!(l.resize(b, Size::XL));
        assert_eq!(l.pages[0].widgets[0].slot, 0);
    }
}
