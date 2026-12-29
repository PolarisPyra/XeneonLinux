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
    StreamDeck,
    HomeAssistant,
    Standby,
    AiUsage,
}

/// Widget catalog in iCUE's panel order.
pub const CATALOG: [Kind; 19] = [
    Kind::ImageVideo,
    Kind::Gallery,
    Kind::IFrame,
    Kind::LaunchApp,
    Kind::StreamDeck,
    Kind::HomeAssistant,
    Kind::AiUsage,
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
    Kind::Standby,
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
            Kind::StreamDeck => "Stream Deck",
            Kind::HomeAssistant => "Home Assistant",
            Kind::Standby => "Standby",
            Kind::AiUsage => "AI Usage",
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
            Kind::StreamDeck => {
                "Elgato-style grid of customizable keys for apps, commands, URLs, media, pages, and Home Assistant."
            }
            Kind::HomeAssistant => {
                "Control lights, switches, scenes, scripts, and monitor live sensors from Home Assistant."
            }
            Kind::Standby => "Put the Xeneon Edge display into standby with a tap.",
            Kind::AiUsage => {
                "Live Antigravity and Codex usage windows, reset countdowns, and available usage resets."
            }
        }
    }
    /// Whether the widget fills the whole Edge screen with no inset or rounded
    /// corners, like a full-screen mixer.
    pub fn full_bleed(self) -> bool {
        matches!(self, Kind::VolumeFaders)
    }
    pub fn default_size(self) -> Size {
        match self {
            Kind::StreamDeck => Size::L,
            Kind::AiUsage => Size::W,
            Kind::Media
            | Kind::TwitchChat
            | Kind::VolumeControl
            | Kind::VolumeFaders
            | Kind::Notifications
            | Kind::HomeAssistant => Size::M,
            _ => Size::S,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Size {
    #[default]
    S,
    M,
    W,
    L,
    XW,
    XL,
}
pub const SIZES: [Size; 6] = [Size::S, Size::M, Size::W, Size::L, Size::XW, Size::XL];
impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Size::S => "1×1",
            Size::M => "1×2",
            Size::W => "2×1",
            Size::L => "2×2",
            Size::XW => "3×1",
            Size::XL => "3×2",
        }
    }
    /// Footprint in landscape cells (columns, rows).
    pub fn cells(self) -> (usize, usize) {
        match self {
            Size::S => (1, 1),
            Size::M => (1, 2),
            Size::W => (2, 1),
            Size::L => (2, 2),
            Size::XW => (3, 1),
            Size::XL => (3, 2),
        }
    }
    pub fn area(self) -> usize {
        let (w, h) = self.cells();
        w * h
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MediaControl {
    #[default]
    PlayPause,
    Next,
    Prev,
    MuteOutput,
    VolumeUp,
    VolumeDown,
}

pub const MEDIA_CONTROLS: [MediaControl; 6] = [
    MediaControl::PlayPause,
    MediaControl::Prev,
    MediaControl::Next,
    MediaControl::MuteOutput,
    MediaControl::VolumeUp,
    MediaControl::VolumeDown,
];

impl MediaControl {
    pub fn name(self) -> &'static str {
        match self {
            MediaControl::PlayPause => "Play / Pause",
            MediaControl::Prev => "Previous",
            MediaControl::Next => "Next",
            MediaControl::MuteOutput => "Mute Output",
            MediaControl::VolumeUp => "Volume +5%",
            MediaControl::VolumeDown => "Volume -5%",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DeckAction {
    #[default]
    None,
    LaunchApp {
        id: String,
        #[serde(default)]
        app_icon: Option<String>,
    },
    Command {
        command: String,
    },
    Url {
        url: String,
    },
    Media {
        control: MediaControl,
    },
    SwitchPage {
        page: usize,
    },
    HomeAssistant {
        entity_id: String,
        #[serde(default)]
        service: String,
    },
}

impl DeckAction {
    pub fn kind_name(&self) -> &'static str {
        match self {
            DeckAction::None => "Empty",
            DeckAction::LaunchApp { .. } => "App",
            DeckAction::Command { .. } => "Command",
            DeckAction::Url { .. } => "URL",
            DeckAction::Media { .. } => "Media",
            DeckAction::SwitchPage { .. } => "Page",
            DeckAction::HomeAssistant { .. } => "Home Assistant",
        }
    }
    pub fn is_empty(&self) -> bool {
        matches!(self, DeckAction::None)
    }
}

pub const DECK_DEFAULT_COLOR: u32 = 0x202127;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckKey {
    pub label: String,
    pub color: u32,
    pub icon: Option<String>,
    pub action: DeckAction,
}

impl Default for DeckKey {
    fn default() -> Self {
        Self {
            label: String::new(),
            color: DECK_DEFAULT_COLOR,
            icon: None,
            action: DeckAction::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HaTile {
    pub entity_id: String,
    pub label: String,
    /// Optional accent override (0 means use the domain's default accent color).
    pub color: u32,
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
    pub deck_cols: u8,
    pub deck_rows: u8,
    pub deck_keys: Vec<DeckKey>,
    pub ha_tiles: Vec<HaTile>,
    #[serde(default = "default_true")]
    pub ai_show_antigravity: bool,
    #[serde(default = "default_true")]
    pub ai_show_codex: bool,
}
fn default_true() -> bool {
    true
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
            deck_cols: 4,
            deck_rows: 2,
            deck_keys: Vec::new(),
            ha_tiles: Vec::new(),
            ai_show_antigravity: true,
            ai_show_codex: true,
        }
    }
}

impl Settings {
    pub fn deck_dims(&self) -> (usize, usize) {
        let cols = (self.deck_cols as usize).clamp(1, 8);
        let rows = (self.deck_rows as usize).clamp(1, 4);
        (cols, rows)
    }
    pub fn deck_slot(&self, index: usize) -> DeckKey {
        self.deck_keys.get(index).cloned().unwrap_or_default()
    }
    pub fn deck_slot_mut(&mut self, index: usize) -> &mut DeckKey {
        if self.deck_keys.len() <= index {
            self.deck_keys.resize_with(index + 1, DeckKey::default);
        }
        &mut self.deck_keys[index]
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

/// How an existing widget on a page adapts when another widget is placed, moved,
/// or resized into part of its footprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlapAction {
    /// Shrink or relocate the existing widget so it stays on the page.
    Resize {
        id: u64,
        new_slot: usize,
        new_size: Size,
    },
    /// Swap an existing widget into the moving widget's former footprint.
    Swap { id: u64, new_slot: usize },
    /// Completely covered with no remaining space inside its footprint.
    Replace { id: u64 },
}

/// Planned placement result for dropping, moving, or resizing a widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementPlan {
    pub slot: usize,
    pub size: Size,
    pub changes: Vec<OverlapAction>,
}

impl PlacementPlan {
    pub fn has_replacements(&self) -> bool {
        self.changes
            .iter()
            .any(|c| matches!(c, OverlapAction::Replace { .. }))
    }
}

/// Sizes ordered from largest area to smallest, preferring wide horizontal
/// strips (`2×1`) over narrow columns (`1×2`) when shrinking a `2×2` widget.
const FIT_ORDER: [Size; 6] = [
    Size::XL,
    Size::L,
    Size::XW,
    Size::W,
    Size::M,
    Size::S,
];

/// Largest valid `(slot, size)` rectangle completely contained inside `allowed`.
fn largest_fit_in(allowed: &[usize]) -> Option<(usize, Size)> {
    if allowed.is_empty() {
        return None;
    }
    for size in FIT_ORDER {
        if size.area() > allowed.len() {
            continue;
        }
        for slot in 0..SLOTS {
            if let Some(cs) = cells(slot, size)
                && cs.iter().all(|c| allowed.contains(c))
            {
                return Some((slot, size));
            }
        }
    }
    None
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
    /// Whether raw cell `cell` is currently unoccupied (ignoring `except`).
    pub fn cell_free(&self, cell: usize, except: Option<u64>) -> bool {
        cell < SLOTS && self.fits(cell, Size::S, except)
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
    /// Plan occupying `(slot, size)` while automatically shrinking any partially
    /// covered existing widgets into their remaining cells and only replacing
    /// widgets that are 100% covered.
    pub fn plan_footprint(
        &self,
        slot: usize,
        size: Size,
        except: Option<u64>,
    ) -> Option<PlacementPlan> {
        let want = cells(slot, size)?;
        let mut changes = Vec::new();
        for w in &self.widgets {
            if Some(w.id) == except {
                continue;
            }
            let covered = cells(w.slot, w.size).unwrap_or_default();
            if !covered.iter().any(|c| want.contains(c)) {
                continue;
            }
            let remaining: Vec<usize> = covered
                .into_iter()
                .filter(|c| !want.contains(c))
                .collect();
            if let Some((new_slot, new_size)) = largest_fit_in(&remaining) {
                changes.push(OverlapAction::Resize {
                    id: w.id,
                    new_slot,
                    new_size,
                });
            } else {
                changes.push(OverlapAction::Replace { id: w.id });
            }
        }
        Some(PlacementPlan {
            slot,
            size,
            changes,
        })
    }
    /// Plan dropping a new catalog widget onto `raw_slot`.
    /// - If `raw_slot` is empty, tries `preferred` first, then the largest
    ///   smaller size that fits cleanly around `raw_slot` without disturbing
    ///   existing widgets.
    /// - Otherwise places at `clamp_slot(raw_slot, preferred)` and resizes any
    ///   partially covered existing widgets into their remaining cells.
    pub fn plan_place_new(&self, raw_slot: usize, preferred: Size) -> Option<PlacementPlan> {
        if raw_slot >= SLOTS {
            return None;
        }
        if self.cell_free(raw_slot, None) {
            let clamped = Self::clamp_slot(raw_slot, preferred);
            if self.fits(clamped, preferred, None) {
                return Some(PlacementPlan {
                    slot: clamped,
                    size: preferred,
                    changes: Vec::new(),
                });
            }
            for size in FIT_ORDER {
                if size.area() > preferred.area() {
                    continue;
                }
                let try_anchor = Self::clamp_slot(raw_slot, size);
                for anchor in std::iter::once(try_anchor).chain(0..SLOTS) {
                    if let Some(cs) = cells(anchor, size)
                        && cs.contains(&raw_slot)
                        && self.fits(anchor, size, None)
                    {
                        return Some(PlacementPlan {
                            slot: anchor,
                            size,
                            changes: Vec::new(),
                        });
                    }
                }
            }
        }
        let anchor = Self::clamp_slot(raw_slot, preferred);
        self.plan_footprint(anchor, preferred, None)
    }
    /// Plan moving existing widget `id` to `raw_slot`. Never deletes another
    /// widget: moves cleanly into free space, shrinks larger neighbors to make
    /// room, or swaps with a single blocking widget that fits in `id`'s old spot.
    pub fn plan_move(&self, id: u64, raw_slot: usize) -> Option<PlacementPlan> {
        let w = self.widgets.iter().find(|w| w.id == id)?;
        if raw_slot >= SLOTS {
            return None;
        }
        let anchor = Self::clamp_slot(raw_slot, w.size);
        if anchor == w.slot {
            return Some(PlacementPlan {
                slot: anchor,
                size: w.size,
                changes: Vec::new(),
            });
        }
        let plan = self.plan_footprint(anchor, w.size, Some(id))?;
        if !plan.has_replacements() {
            return Some(plan);
        }
        // If exactly one widget was fully covered, allow swapping when it fits
        // cleanly into the moving widget's former footprint.
        if plan.changes.len() == 1
            && let OverlapAction::Replace { id: other_id } = plan.changes[0]
            && let Some(other) = self.widgets.iter().find(|x| x.id == other_id)
            && let Some(want) = cells(anchor, w.size)
        {
            let try_swap = Self::clamp_slot(w.slot, other.size);
            if let Some(swap_cells) = cells(try_swap, other.size) {
                let clear_of_want = swap_cells.iter().all(|c| !want.contains(c));
                let clear_of_rest = self
                    .widgets
                    .iter()
                    .filter(|x| x.id != id && x.id != other_id)
                    .all(|x| {
                        cells(x.slot, x.size)
                            .unwrap_or_default()
                            .iter()
                            .all(|c| !swap_cells.contains(c))
                    });
                if clear_of_want && clear_of_rest {
                    return Some(PlacementPlan {
                        slot: anchor,
                        size: w.size,
                        changes: vec![OverlapAction::Swap {
                            id: other_id,
                            new_slot: try_swap,
                        }],
                    });
                }
            }
        }
        None
    }
    /// Apply the overlap adjustments from a `PlacementPlan`, returning
    /// `(resized_count, replaced_count)`.
    fn apply_changes(&mut self, changes: &[OverlapAction]) -> (usize, usize) {
        let mut resized = 0;
        let mut replaced = 0;
        let mut to_remove = Vec::new();
        for &change in changes {
            match change {
                OverlapAction::Resize {
                    id,
                    new_slot,
                    new_size,
                } => {
                    if let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) {
                        w.slot = new_slot;
                        w.size = new_size;
                        resized += 1;
                    }
                }
                OverlapAction::Swap { id, new_slot } => {
                    if let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) {
                        w.slot = new_slot;
                        resized += 1;
                    }
                }
                OverlapAction::Replace { id } => {
                    to_remove.push(id);
                    replaced += 1;
                }
            }
        }
        if !to_remove.is_empty() {
            self.widgets.retain(|w| !to_remove.contains(&w.id));
        }
        (resized, replaced)
    }
}

impl Layout {
    /// Place a new widget at `raw_slot`, automatically fitting into empty space
    /// or shrinking partially covered neighbors instead of deleting them.
    /// Returns `(new_id, resized_neighbors, replaced_neighbors)`.
    pub fn place_smart(
        &mut self,
        page: usize,
        raw_slot: usize,
        kind: Kind,
    ) -> Option<(u64, usize, usize)> {
        let plan = self
            .pages
            .get(page)?
            .plan_place_new(raw_slot, kind.default_size())?;
        let (resized, replaced) = self.pages[page].apply_changes(&plan.changes);
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.pages[page].widgets.push(Widget {
            id,
            kind,
            size: plan.size,
            slot: plan.slot,
            settings: Settings::default(),
        });
        Some((id, resized, replaced))
    }
    /// Move widget `id` on `page` using `plan_move` (shrinks neighbors or swaps
    /// when needed, never deletes another widget). Returns how many neighboring
    /// widgets were adjusted.
    pub fn move_smart(&mut self, page: usize, id: u64, raw_slot: usize) -> Option<usize> {
        let plan = self.pages.get(page)?.plan_move(id, raw_slot)?;
        let current = self.pages[page].widgets.iter().find(|w| w.id == id)?;
        if current.slot == plan.slot && plan.changes.is_empty() {
            return None;
        }
        let (adjusted, _) = self.pages[page].apply_changes(&plan.changes);
        if let Some(w) = self.pages[page].widgets.iter_mut().find(|w| w.id == id) {
            w.slot = plan.slot;
        }
        Some(adjusted)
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
        let current_slot = self.pages[pi].widgets[wi].slot;
        if let Some(slot) = self.pages[pi].anchor_for(current_slot, size, Some(id)) {
            let w = &mut self.pages[pi].widgets[wi];
            w.slot = slot;
            w.size = size;
            return true;
        }
        // If no completely free spot fits, check whether overlapping neighbors
        // can cleanly shrink into their remaining cells without deleting any.
        let preferred = Page::clamp_slot(current_slot, size);
        let plan = std::iter::once(preferred)
            .chain(0..SLOTS)
            .filter_map(|anchor| self.pages[pi].plan_footprint(anchor, size, Some(id)))
            .find(|p| !p.has_replacements());
        if let Some(plan) = plan {
            self.pages[pi].apply_changes(&plan.changes);
            if let Some(w) = self.pages[pi].widgets.iter_mut().find(|w| w.id == id) {
                w.slot = plan.slot;
                w.size = plan.size;
            }
            return true;
        }
        false
    }
    pub fn remove(&mut self, id: u64) {
        for p in &mut self.pages {
            p.widgets.retain(|w| w.id != id);
        }
    }
    /// Convert a drag insertion gap (`0..=len`, between page pills) into the
    /// destination page index for `move_page`, or `None` when dropping there
    /// would keep `from` in place.
    pub fn gap_to_target(from: usize, gap: usize, len: usize) -> Option<usize> {
        if from >= len || gap > len || gap == from || gap == from + 1 {
            return None;
        }
        Some(if gap < from { gap } else { gap - 1 })
    }
    /// Reorder page `from` to index `to`, remapping `active_page` and any
    /// Stream Deck `SwitchPage` actions so they follow their target pages.
    pub fn move_page(&mut self, from: usize, to: usize) -> Option<usize> {
        let len = self.pages.len();
        if from >= len || to >= len || from == to {
            return None;
        }
        let page = self.pages.remove(from);
        self.pages.insert(to, page);
        let remap = |idx: usize| -> usize {
            if idx == from {
                to
            } else if from < to && idx > from && idx <= to {
                idx - 1
            } else if to < from && idx >= to && idx < from {
                idx + 1
            } else {
                idx
            }
        };
        if self.active_page < len {
            self.active_page = remap(self.active_page);
        }
        for pg in &mut self.pages {
            for w in &mut pg.widgets {
                for key in &mut w.settings.deck_keys {
                    if let DeckAction::SwitchPage { page } = &mut key.action
                        && *page < len
                    {
                        *page = remap(*page);
                    }
                }
            }
        }
        Some(to)
    }
}
