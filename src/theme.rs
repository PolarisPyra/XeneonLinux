//! Canonical design tokens for the Xeneon Edge control application.
//!
//! All control-window colors, radii, shadows, and typography helpers live here
//! so Dark and Light modes stay in parity and no component scatters raw hex values.
use gpui::{FontFeatures, Rgba, rgb, rgba};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub fn is_dark(self) -> bool {
        matches!(self, Mode::Dark)
    }
}

/// 4px-grid corner radii scaled by container role.
pub const R_SM: f32 = 6.;
pub const R_MD: f32 = 8.;
pub const R_LG: f32 = 12.;
pub const R_CARD: f32 = 16.;

/// Pointer-dense chrome dimensions on the 4px grid.
pub const SIDEBAR_W: f32 = 244.;
pub const TOPBAR_H: f32 = 48.;
pub const STATUSBAR_H: f32 = 28.;
pub const CONTROL_H: f32 = 32.;
pub const COMPACT_H: f32 = 28.;

/// Semantic UI chrome tokens for the active color mode.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    // Surface tiers
    pub surface_base: Rgba,
    pub surface_recessed: Rgba,
    pub surface_elevated: Rgba,
    // Interactive states
    pub selected: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub active_tint: Rgba,
    pub control_bg: Rgba,
    pub control_hover: Rgba,
    // Hairline borders & highlights
    pub border_subtle: Rgba,
    pub border_card: Rgba,
    pub border_strong: Rgba,
    pub border_focus: Rgba,
    // Text hierarchy
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub text_placeholder: Rgba,
    // Brand accent (refined Xeneon gold, AA contrast verified in both modes)
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_pressed: Rgba,
    pub accent_ink: Rgba,
    pub accent_text: Rgba,
    pub accent_selection: Rgba,
    pub accent_container: Rgba,
    // Semantic status
    pub warning: Rgba,
    pub danger: Rgba,
    pub danger_pressed: Rgba,
    pub danger_ink: Rgba,
    pub info: Rgba,
    // Picture RGB channel colors (data-vis / hardware controls)
    pub chan_r: Rgba,
    pub chan_g: Rgba,
    pub chan_b: Rgba,
}

impl Tokens {
    pub fn of(mode: Mode) -> Self {
        match mode {
            Mode::Dark => Self {
                surface_base: rgb(0x111114),
                surface_recessed: rgb(0x070708),
                surface_elevated: rgb(0x15151a),
                selected: rgb(0x1f1f24),
                hover: rgba(0xffffff13),
                pressed: rgba(0xffffff1f),
                active_tint: rgba(0xffffff21),
                control_bg: rgb(0x1f1f26),
                control_hover: rgb(0x282831),
                border_subtle: rgba(0xffffff0f),
                border_card: rgba(0xffffff14),
                border_strong: rgba(0xffffff17),
                border_focus: rgba(0xffffff42),
                text_primary: rgb(0xffffff),
                text_secondary: rgb(0xbcbdc6),
                text_muted: rgb(0x87888f),
                text_placeholder: rgb(0x636470),
                accent: rgb(0xecc642),
                accent_hover: rgb(0xf4d565),
                accent_pressed: rgb(0xd7b02c),
                accent_ink: rgb(0x0a0a0c),
                accent_text: rgb(0xecc642),
                accent_selection: rgba(0xecc64258),
                accent_container: rgb(0x24242a),
                warning: rgb(0xf3c949),
                danger: rgb(0xc93b3b),
                danger_pressed: rgb(0xb03030),
                danger_ink: rgb(0xffffff),
                info: rgb(0x2563eb),
                chan_r: rgb(0xe57373),
                chan_g: rgb(0x7aae66),
                chan_b: rgb(0x64a3f5),
            },
            Mode::Light => Self {
                surface_base: rgb(0xfafafa),
                surface_recessed: rgb(0xffffff),
                surface_elevated: rgb(0xf2f2f4),
                selected: rgb(0xeaeaee),
                hover: rgba(0x0a0a0c0f),
                pressed: rgba(0x0a0a0c1a),
                active_tint: rgba(0x0a0a0c1a),
                control_bg: rgb(0xe9e9ee),
                control_hover: rgb(0xdfdfe6),
                border_subtle: rgba(0x0a0a0c0f),
                border_card: rgba(0x0a0a0c12),
                border_strong: rgba(0x0a0a0c1a),
                border_focus: rgba(0x0a0a0c42),
                text_primary: rgb(0x0a0a0c),
                text_secondary: rgb(0x3f3f46),
                text_muted: rgb(0x71717a),
                text_placeholder: rgb(0x8e8e95),
                accent: rgb(0xe4bc32),
                accent_hover: rgb(0xdab025),
                accent_pressed: rgb(0xc89e1b),
                accent_ink: rgb(0x0a0a0c),
                accent_text: rgb(0x8c6400),
                accent_selection: rgba(0xe4bc3250),
                accent_container: rgb(0xececf0),
                warning: rgb(0x8a6d00),
                danger: rgb(0xc62828),
                danger_pressed: rgb(0xa31d1d),
                danger_ink: rgb(0xffffff),
                info: rgb(0x2563eb),
                chan_r: rgb(0xc62828),
                chan_g: rgb(0x2e7d32),
                chan_b: rgb(0x1d4ed8),
            },
        }
    }
}

/// Shared OpenType tabular-numerals feature (`tnum`) for metrics and counters.
pub fn tnum() -> FontFeatures {
    static TNUM: OnceLock<Arc<Vec<(String, u32)>>> = OnceLock::new();
    FontFeatures(
        TNUM.get_or_init(|| Arc::new(vec![("tnum".to_string(), 1)]))
            .clone(),
    )
}
