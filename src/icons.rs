//! Bundled vector icons, rendered as SVG alpha masks tinted by the current theme.
use crate::widgets::Kind;
use gpui::{Rgba, Svg, prelude::*, px, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Image,
    Gallery,
    Code,
    Grid,
    Chat,
    YouTube,
    Chart,
    Volume,
    VolumeMute,
    Faders,
    Music,
    Bell,
    ClockDigital,
    ClockFlip,
    ClockAnalog,
    Gauge,
    Prev,
    Play,
    Pause,
    Next,
    External,
    StreamDeck,
    HomeAssistant,
    Terminal,
    Lightbulb,
    Power,
    Layers,
    AiUsage,
}

impl Icon {
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Image => include_bytes!("../assets/icons/image.svg"),
            Icon::Gallery => include_bytes!("../assets/icons/gallery.svg"),
            Icon::Code => include_bytes!("../assets/icons/code.svg"),
            Icon::Grid => include_bytes!("../assets/icons/grid.svg"),
            Icon::Chat => include_bytes!("../assets/icons/chat.svg"),
            Icon::YouTube => include_bytes!("../assets/icons/youtube.svg"),
            Icon::Chart => include_bytes!("../assets/icons/chart.svg"),
            Icon::Volume => include_bytes!("../assets/icons/volume.svg"),
            Icon::VolumeMute => include_bytes!("../assets/icons/volume-mute.svg"),
            Icon::Faders => include_bytes!("../assets/icons/faders.svg"),
            Icon::Music => include_bytes!("../assets/icons/music.svg"),
            Icon::Bell => include_bytes!("../assets/icons/bell.svg"),
            Icon::ClockDigital => include_bytes!("../assets/icons/clock-digital.svg"),
            Icon::ClockFlip => include_bytes!("../assets/icons/clock-flip.svg"),
            Icon::ClockAnalog => include_bytes!("../assets/icons/clock-analog.svg"),
            Icon::Gauge => include_bytes!("../assets/icons/gauge.svg"),
            Icon::Prev => include_bytes!("../assets/icons/prev.svg"),
            Icon::Play => include_bytes!("../assets/icons/play.svg"),
            Icon::Pause => include_bytes!("../assets/icons/pause.svg"),
            Icon::Next => include_bytes!("../assets/icons/next.svg"),
            Icon::External => include_bytes!("../assets/icons/external.svg"),
            Icon::StreamDeck => include_bytes!("../assets/icons/stream-deck.svg"),
            Icon::HomeAssistant => include_bytes!("../assets/icons/home-assistant.svg"),
            Icon::Terminal => include_bytes!("../assets/icons/terminal.svg"),
            Icon::Lightbulb => include_bytes!("../assets/icons/lightbulb.svg"),
            Icon::Power => include_bytes!("../assets/icons/power.svg"),
            Icon::Layers => include_bytes!("../assets/icons/layers.svg"),
            Icon::AiUsage => include_bytes!("../assets/icons/ai-usage.svg"),
        }
    }
    /// Icon element at `size` pixels, tinted with `color`.
    pub fn el(self, size: f32, color: Rgba) -> Svg {
        svg().data(self.bytes()).size(px(size)).text_color(color)
    }
}

/// The icon representing a widget type in the catalog and on empty tiles.
pub fn kind(kind: Kind) -> Icon {
    match kind {
        Kind::ImageVideo => Icon::Image,
        Kind::Gallery => Icon::Gallery,
        Kind::IFrame => Icon::Code,
        Kind::LaunchApp => Icon::Grid,
        Kind::TwitchChat => Icon::Chat,
        Kind::YouTube => Icon::YouTube,
        Kind::SensorChart => Icon::Chart,
        Kind::VolumeControl => Icon::Volume,
        Kind::VolumeFaders => Icon::Faders,
        Kind::Media => Icon::Music,
        Kind::Notifications => Icon::Bell,
        Kind::DigitalClock => Icon::ClockDigital,
        Kind::FlipClock => Icon::ClockFlip,
        Kind::AnalogClock => Icon::ClockAnalog,
        Kind::TwoSensors => Icon::Gauge,
        Kind::StreamDeck => Icon::StreamDeck,
        Kind::HomeAssistant => Icon::HomeAssistant,
        Kind::Standby => Icon::Power,
        Kind::AiUsage => Icon::AiUsage,
    }
}

/// Render the live Home Assistant MDI icon for an entity (resolved from HA's
/// `frontend/get_icons`, entity registry, Lovelace cards, and `attributes.icon`),
/// falling back to the Home Assistant mark while offline or loading.
pub fn ha_entity(ent: Option<&crate::ha::HaEntity>, size: f32, color: Rgba) -> Svg {
    if let Some(name) = ent.and_then(crate::ha::HaEntity::mdi_icon_name)
        && let Some(bytes) = crate::ha::mdi_svg(name)
    {
        return svg().data(&bytes).size(px(size)).text_color(color);
    }
    Icon::HomeAssistant.el(size, color)
}
