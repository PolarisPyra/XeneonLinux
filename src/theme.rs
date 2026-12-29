//! Canonical design tokens for the Xeneon Edge control application.
//!
//! All control-window colors, radii, shadows, and typography helpers live here
//! so Dark and Light modes stay in parity and no component scatters raw hex values.
use gpui::{BoxShadow, FontFeatures, Hsla, Rgba, point, px, rgb, rgba};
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
    pub mode: Mode,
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
    pub accent_ring: Rgba,
    pub accent_selection: Rgba,
    pub accent_soft: Rgba,
    pub accent_container: Rgba,
    // Semantic status
    pub success: Rgba,
    pub success_soft: Rgba,
    pub warning: Rgba,
    pub warning_soft: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    pub info: Rgba,
    pub info_soft: Rgba,
    // Picture RGB channel colors (data-vis / hardware controls)
    pub chan_r: Rgba,
    pub chan_g: Rgba,
    pub chan_b: Rgba,
}

impl Tokens {
    pub fn of(mode: Mode) -> Self {
        match mode {
            Mode::Dark => Self {
                mode,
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
                text_primary: rgb(0xffffff),
                text_secondary: rgb(0xbcbdc6),
                text_muted: rgb(0x87888f),
                text_placeholder: rgb(0x636470),
                accent: rgb(0xecc642),
                accent_hover: rgb(0xf4d565),
                accent_pressed: rgb(0xd7b02c),
                accent_ink: rgb(0x0a0a0c),
                accent_text: rgb(0xecc642),
                accent_ring: rgba(0xecc6428c),
                accent_selection: rgba(0xecc64258),
                accent_soft: rgba(0xecc6421f),
                accent_container: rgb(0x24242a),
                success: rgb(0x7aae66),
                success_soft: rgba(0x7aae6622),
                warning: rgb(0xf3c949),
                warning_soft: rgba(0xf3c94922),
                danger: rgb(0xde5555),
                danger_soft: rgba(0xde555524),
                info: rgb(0x60a5fa),
                info_soft: rgba(0x60a5fa22),
                chan_r: rgb(0xe57373),
                chan_g: rgb(0x7aae66),
                chan_b: rgb(0x64a3f5),
            },
            Mode::Light => Self {
                mode,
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
                text_primary: rgb(0x0a0a0c),
                text_secondary: rgb(0x3f3f46),
                text_muted: rgb(0x71717a),
                text_placeholder: rgb(0x8e8e95),
                accent: rgb(0xe4bc32),
                accent_hover: rgb(0xdab025),
                accent_pressed: rgb(0xc89e1b),
                accent_ink: rgb(0x0a0a0c),
                accent_text: rgb(0x8c6400),
                accent_ring: rgba(0xb080008c),
                accent_selection: rgba(0xe4bc3250),
                accent_soft: rgba(0xe4bc3224),
                accent_container: rgb(0xececf0),
                success: rgb(0x2e7d32),
                success_soft: rgba(0x2e7d321c),
                warning: rgb(0x8a6d00),
                warning_soft: rgba(0x8a6d001c),
                danger: rgb(0xc62828),
                danger_soft: rgba(0xc628281c),
                info: rgb(0x2563eb),
                info_soft: rgba(0x2563eb1a),
                chan_r: rgb(0xc62828),
                chan_g: rgb(0x2e7d32),
                chan_b: rgb(0x1d4ed8),
            },
        }
    }

    /// Beveled treatment reserved exclusively for primary CTA buttons.
    pub fn primary_cta_shadows(&self) -> Vec<BoxShadow> {
        let drop_a = if self.mode.is_dark() { 0.22 } else { 0.14 };
        let drop_b = if self.mode.is_dark() { 0.18 } else { 0.10 };
        vec![
            BoxShadow {
                color: Hsla::from(rgba(0xffffff47)),
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
            BoxShadow {
                color: Hsla::from(rgba(0x0000001c)),
                offset: point(px(0.), px(-1.5)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
            BoxShadow {
                color: Hsla {
                    h: 0.,
                    s: 0.,
                    l: 0.,
                    a: drop_b,
                },
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: Hsla {
                    h: 0.,
                    s: 0.,
                    l: 0.,
                    a: drop_a,
                },
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(-4.),
                inset: false,
            },
        ]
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
