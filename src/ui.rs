use super::*;
use theme::{COMPACT_H, CONTROL_H, Mode, R_CARD, R_LG, R_MD, R_SM, SIDEBAR_W, STATUSBAR_H, TOPBAR_H, Tokens, tnum};
use widgets::{
    DECK_DEFAULT_COLOR, DeckAction, DeckKey, HaTile, MEDIA_CONTROLS, MediaControl, SENSORS, SIZES,
    Sensor,
};

const TABS: [(&str, icons::Icon); 6] = [
    ("Widgets", icons::Icon::Grid),
    ("Screen setup", icons::Icon::Layers),
    ("Home Assistant", icons::Icon::HomeAssistant),
    ("Display", icons::Icon::Gauge),
    ("Color", icons::Icon::Lightbulb),
    ("Profiles", icons::Icon::ClockAnalog),
];

/// Hardware widget color-picker palettes (user content, intentionally separate from UI chrome).
const PALETTE: [u32; 10] = [
    0x000000, 0x1f1f1f, 0x2b2b2b, 0xffffff, 0xebe81a, 0x407dfe, 0x37b6ff, 0xff4d4d, 0x4dd07a,
    0x9147ff,
];
const DECK_COLORS: [u32; 11] = [
    DECK_DEFAULT_COLOR,
    0xd63a3a,
    0xe86c1f,
    0xd99416,
    0x219653,
    0x0e9aa7,
    0x2584d8,
    0x4054d6,
    0x7c3aed,
    0xc0267f,
    0x4b5563,
];
const DECK_PRESETS: [(u8, u8); 6] = [(3, 2), (4, 2), (5, 3), (6, 2), (6, 3), (8, 3)];

fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn colx() -> Div {
    div().flex().flex_col().gap_3()
}

/// Tier 2 elevated card with 1px hairline border and 16px corner radius.
fn card(t: &Tokens) -> Div {
    colx()
        .bg(t.surface_elevated)
        .border_1()
        .border_color(t.border_card)
        .rounded(px(R_CARD))
        .p_5()
}

/// Secondary helper text / metadata (`12px / 16px`).
fn meta(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.text_secondary)
        .child(text.into())
}

/// Muted helper text (`12px / 16px`).
fn muted(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.text_muted)
        .child(text.into())
}

/// Persistent form field label (`13px / 18px`, medium weight).
fn field_label(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text_secondary)
        .child(text.into())
}

/// Section heading (`15px / 22px`, medium weight, sentence case).
fn section_title(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .line_height(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_primary)
        .child(text.into())
}

/// View title (`18px / 24px`, medium/semibold, sentence case).
fn view_title(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.))
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_primary)
        .child(text.into())
}

/// Uppercase caption kicker (`11px / 16px`, semibold, muted).
fn kicker(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_muted)
        .child(text.into())
}

/// Tabular numeric readout container.
fn num_text(color: Rgba, text: impl Into<SharedString>) -> Div {
    div()
        .font_features(tnum())
        .text_color(color)
        .child(text.into())
}

/// 1px horizontal divider inside cards/lists.
fn hairline(t: &Tokens) -> Div {
    div().w_full().h(px(1.)).bg(t.border_subtle)
}

/// Animated vector arc spinner. Only requests frames while mounted, so zero idle cost.
fn spinner(size_px: f32, color: Rgba, track: Rgba) -> Div {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    div().flex_none().size(px(size_px)).child(
        canvas(
            |_, _, _| (),
            move |b, _, win, _| {
                let r = b.size.width.min(b.size.height) / 2. * 0.78;
                let stroke = (r * 0.30).max(px(1.6));
                let ctr = b.center();
                let at = |deg: f32| {
                    let a = deg.to_radians();
                    point(ctr.x + r * a.cos(), ctr.y + r * a.sin())
                };
                let mut ring = PathBuilder::stroke(stroke);
                ring.move_to(at(0.));
                ring.arc_to(point(r, r), px(0.), false, true, at(180.));
                ring.arc_to(point(r, r), px(0.), false, true, at(359.5));
                if let Ok(p) = ring.build() {
                    win.paint_path(p, track);
                }
                let deg = (epoch.elapsed().as_secs_f32() * 360. * 1.15) % 360.;
                let mut arc = PathBuilder::stroke(stroke);
                arc.move_to(at(deg));
                arc.arc_to(point(r, r), px(0.), false, true, at(deg + 125.));
                arc.arc_to(point(r, r), px(0.), false, true, at(deg + 250.));
                if let Ok(p) = arc.build() {
                    win.paint_path(p, color);
                }
                win.request_animation_frame();
            },
        )
        .size_full(),
    )
}

/// Flat primary CTA button.
#[allow(clippy::too_many_arguments)]
fn primary_btn(
    t: &Tokens,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    disabled: bool,
    loading: bool,
    min_w_px: f32,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let hover_bg = t.accent_hover;
    let active_bg = t.accent_pressed;
    let ink = t.accent_ink;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(CONTROL_H))
        .min_w(px(min_w_px))
        .px_4()
        .rounded_full()
        .bg(t.accent)
        .text_color(ink)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(disabled || loading, |d| d.opacity(0.45))
        .when(!disabled && !loading, |d| {
            d.cursor_pointer()
                .hover(move |h| h.bg(hover_bg))
                .active(move |a| a.bg(active_bg))
        })
        .when(loading, |d| {
            d.child(spinner(13., ink, rgba(0x0a0a0c33)))
        })
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            if !disabled && !loading {
                f(s, w);
                cx.notify();
            }
        }))
}

/// Flat secondary / tonal button (never beveled).
fn sec_btn(
    t: &Tokens,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    compact: bool,
    disabled: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let hover_bg = t.control_hover;
    let pressed_bg = t.pressed;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(if compact { COMPACT_H } else { CONTROL_H }))
        .px(px(if compact { 10. } else { 12. }))
        .rounded_full()
        .bg(t.control_bg)
        .border_1()
        .border_color(t.border_strong)
        .text_color(t.text_primary)
        .text_size(px(if compact { 12. } else { 13. }))
        .font_weight(FontWeight::MEDIUM)
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |h| h.bg(hover_bg))
                .active(move |a| a.bg(pressed_bg))
        })
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            if !disabled {
                f(s, w);
                cx.notify();
            }
        }))
}

/// Calm destructive button: neutral at rest, solid standard crimson fill on hover.
fn danger_btn(
    t: &Tokens,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    compact: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let hover_bg = t.danger;
    let pressed_bg = t.danger_pressed;
    let hover_ink = t.danger_ink;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(if compact { COMPACT_H } else { CONTROL_H }))
        .px(px(if compact { 10. } else { 12. }))
        .rounded_full()
        .bg(t.control_bg)
        .border_1()
        .border_color(t.border_strong)
        .text_color(t.text_secondary)
        .text_size(px(if compact { 12. } else { 13. }))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |h| h.bg(hover_bg).border_color(hover_bg).text_color(hover_ink))
        .active(move |a| {
            a.bg(pressed_bg)
                .border_color(pressed_bg)
                .text_color(hover_ink)
        })
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w);
            cx.notify();
        }))
}

/// Full-pill elevated segmented control tray (`32px` tall, `2px` inner inset, `1px border.strong`).
fn seg_tray(t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(CONTROL_H))
        .p(px(2.))
        .gap(px(2.))
        .rounded_full()
        .bg(t.surface_elevated)
        .border_1()
        .border_color(t.border_strong)
}

/// Flat concentric pill inside a segmented control tray (`26px` inner pill, `active_tint` when selected).
fn seg_pill(
    t: &Tokens,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let hover_bg = t.hover;
    let active_bg = t.active_tint;
    let primary = t.text_primary;
    let secondary = t.text_secondary;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(26.))
        .px_3()
        .rounded_full()
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer()
        .when(active, move |d| d.bg(active_bg).text_color(primary))
        .when(!active, move |d| {
            d.text_color(secondary)
                .hover(move |h| h.bg(hover_bg).text_color(primary))
        })
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w);
            cx.notify();
        }))
}

/// Flat choice chip for wrapping pickers (sensor list, stream deck presets, action types).
fn chip(
    t: &Tokens,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let hover_bg = t.hover;
    let active_bg = t.active_tint;
    let primary = t.text_primary;
    let secondary = t.text_secondary;
    let b_strong = t.border_strong;
    let b_subtle = t.border_subtle;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(COMPACT_H))
        .px_2p5()
        .rounded_full()
        .border_1()
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer()
        .when(active, move |d| {
            d.bg(active_bg).border_color(b_strong).text_color(primary)
        })
        .when(!active, move |d| {
            d.bg(t.surface_recessed)
                .border_color(b_subtle)
                .text_color(secondary)
                .hover(move |h| h.bg(hover_bg).text_color(primary))
        })
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w);
            cx.notify();
        }))
}

/// Flat pill toggle switch (`40x22px`, accent track when on, neutral track when off).
fn toggle_switch(
    t: &Tokens,
    id: impl Into<ElementId>,
    on: bool,
    disabled: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    let track_bg = if on { t.accent } else { t.selected };
    let track_border = if on { t.accent } else { t.border_strong };
    let knob_bg = if on { t.accent_ink } else { t.text_secondary };
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .w(px(40.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full()
        .bg(track_bg)
        .border_1()
        .border_color(track_border)
        .when(on, |d| d.justify_end())
        .when(!on, |d| d.justify_start())
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| d.cursor_pointer())
        .child(div().size(px(16.)).rounded_full().bg(knob_bg))
        .on_click(cx.listener(move |s, _, w, cx| {
            if !disabled {
                f(s, w);
                cx.notify();
            }
        }))
}

/// Empty / status state block with tonal circular icon badge, title, guidance, and optional CTA.
fn empty_state(
    t: &Tokens,
    icon: icons::Icon,
    icon_color: Rgba,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    let mut box_el = colx()
        .items_center()
        .justify_center()
        .gap_2()
        .py_5()
        .px_6()
        .child(
            div()
                .size(px(44.))
                .rounded_full()
                .bg(t.accent_container)
                .border_1()
                .border_color(t.border_card)
                .flex()
                .items_center()
                .justify_center()
                .child(icon.el(20., icon_color)),
        )
        .child(section_title(t, title))
        .child(
            div()
                .max_w(px(420.))
                .text_center()
                .child(meta(t, body)),
        );
    if let Some(el) = action {
        box_el = box_el.child(div().pt_1().child(el));
    }
    box_el
}

fn swatch(
    t: &Tokens,
    color: u32,
    selected: bool,
    id: impl Into<ElementId>,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(24.))
        .rounded(px(R_SM))
        .bg(rgb(color))
        .border_2()
        .border_color(if selected {
            t.text_primary
        } else {
            t.border_strong
        })
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            f(s);
            s.save();
            s.sync_edge();
            cx.notify();
        }))
}

impl Panel {
    fn tokens(&self) -> Tokens {
        Tokens::of(self.cfg.ui_theme)
    }

    fn slider(&self, t: &Tokens, i: usize, cx: &mut Context<Self>) -> Div {
        let v = self.draft[i];
        let ratio = if self.drag == Some(i) {
            self.thumb
        } else {
            v as f32 / MAX[i] as f32
        };
        let color = [t.accent, t.accent, t.accent, t.chan_r, t.chan_g, t.chan_b][i];
        let value_color = [
            t.text_primary,
            t.text_primary,
            t.text_primary,
            t.chan_r,
            t.chan_g,
            t.chan_b,
        ][i];
        let disabled = self.busy && !self.reading;
        let track = self.tracks[i].clone();
        row()
            .gap_3()
            .child(
                div()
                    .w(px(96.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_secondary)
                    .child(
                        [
                            "Brightness",
                            "Contrast",
                            "Sharpness",
                            "Red",
                            "Green",
                            "Blue",
                        ][i],
                    ),
            )
            .child(sec_btn(
                t,
                ("dec", i),
                "−",
                true,
                disabled || v == 0,
                cx,
                move |s, _| s.set_value(i, s.draft[i].saturating_sub(1)),
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .when(!disabled, |d| d.cursor_pointer())
                    .when(disabled, |d| d.opacity(0.45))
                    .child(
                        canvas(move |b, _, _| track.set(b), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .w_full()
                            .rounded_full()
                            .h(px(6.))
                            .bg(t.selected)
                            .border_1()
                            .border_color(t.border_subtle)
                            .child(
                                div()
                                    .rounded_full()
                                    .bg(color)
                                    .h_full()
                                    .w(relative(ratio)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(ratio))
                            .ml(px(-7.))
                            .size(px(14.))
                            .rounded_full()
                            .bg(color)
                            .border_1()
                            .border_color(t.surface_recessed),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            if s.busy && !s.reading {
                                return;
                            }
                            s.drag = Some(i);
                            s.slide(i, e.position.x);
                            cx.notify();
                        }),
                    ),
            )
            .child(sec_btn(
                t,
                ("inc", i),
                "+",
                true,
                disabled || v >= MAX[i],
                cx,
                move |s, _| s.set_value(i, (s.draft[i] + 1).min(MAX[i])),
            ))
            .child(
                num_text(value_color, format!("{v}"))
                    .w(px(38.))
                    .text_right()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM),
            )
    }

    fn picture(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        if self.on != Some(true) {
            let (title, body, icon_col) = if self.on == Some(false) {
                if self.busy {
                    (
                        "Putting display in standby…",
                        "Waiting for the Xeneon Edge to confirm standby mode.",
                        t.warning,
                    )
                } else {
                    (
                        "Display in standby",
                        "Wake the display to adjust brightness, contrast, sharpness, and color presets.",
                        t.warning,
                    )
                }
            } else if self.busy {
                (
                    "Reading display settings…",
                    "Querying current picture values over DDC/CI.",
                    t.text_secondary,
                )
            } else {
                (
                    "Display unavailable",
                    "The Xeneon Edge did not respond over DDC/CI. Check the video cable or refresh.",
                    t.danger,
                )
            };
            let action = if self.on == Some(false) {
                Some(
                    primary_btn(
                        t,
                        "empty-wake",
                        "Wake display",
                        self.busy,
                        self.busy,
                        120.,
                        cx,
                        |s, _| s.do_action(Action::Power(true)),
                    )
                    .into_any_element(),
                )
            } else {
                Some(
                    sec_btn(t, "empty-refresh", "Refresh display", false, self.busy, cx, |s, _| {
                        s.do_action(Action::Read)
                    })
                    .into_any_element(),
                )
            };
            return card(t).child(empty_state(
                t,
                icons::Icon::Power,
                icon_col,
                title,
                body,
                action,
            ));
        }

        let color = self.tab == 4;
        let mut body = card(t).gap_4().child(
            row()
                .justify_between()
                .child(
                    colx()
                        .gap_0p5()
                        .child(section_title(
                            t,
                            if color {
                                "Color preset"
                            } else {
                                "Picture settings"
                            },
                        ))
                        .child(meta(
                            t,
                            if color {
                                "Choose a display color profile or switch to Custom for RGB gain."
                            } else {
                                "Adjustments apply to the Xeneon Edge immediately over DDC/CI."
                            },
                        )),
                )
                .child(sec_btn(
                    t,
                    "factory-reset",
                    "Factory reset",
                    false,
                    self.busy,
                    cx,
                    |s, _| s.do_action(Action::Reset),
                )),
        );

        if color {
            let mut tray = seg_tray(t);
            for (v, n) in PRESETS {
                tray = tray.child(seg_pill(
                    t,
                    ("preset", v as usize),
                    n,
                    self.draft[6] == v,
                    cx,
                    move |s, _| {
                        if s.draft[6] != v {
                            let mut p = s.draft;
                            p[6] = v;
                            s.do_action(Action::Apply(p));
                        }
                    },
                ));
            }
            body = body.child(row().child(tray));
        }

        body = body.child(hairline(t));
        if !color || self.draft[6] == 11 {
            for i in if color { 3..6 } else { 0..3 } {
                body = body.child(self.slider(t, i, cx));
            }
        } else {
            body = body.child(meta(
                t,
                "Select the Custom preset above to adjust individual Red, Green, and Blue channels.",
            ));
        }
        body
    }

    fn profiles(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let can_save = self.on == Some(true);
        let mut list = card(t)
            .gap_3()
            .child(
                colx()
                    .gap_0p5()
                    .child(section_title(t, "Picture profiles"))
                    .child(meta(
                        t,
                        "Store your current display calibration or apply a saved preset.",
                    )),
            );

        for (i, name) in NAMES.into_iter().enumerate() {
            let p = self.cfg.profiles[i];
            let summary = p
                .map(|v| format!("{}% brightness · {} contrast · {} sharpness", v[0], v[1], v[2]))
                .unwrap_or_else(|| "Not saved yet".into());
            list = list.child(hairline(t)).child(
                row()
                    .py_1()
                    .child(
                        colx()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child(name),
                            )
                            .child(
                                num_text(
                                    if p.is_some() {
                                        t.text_secondary
                                    } else {
                                        t.text_muted
                                    },
                                    summary,
                                )
                                .text_size(px(12.)),
                            ),
                    )
                    .child(sec_btn(
                        t,
                        ("save", i),
                        if p.is_some() { "Overwrite" } else { "Save current" },
                        true,
                        !can_save,
                        cx,
                        move |s, _| {
                            if s.on == Some(true) {
                                s.cfg.profiles[i] = Some(s.draft);
                                s.persist();
                            } else {
                                s.msg = "Wake the display first".into();
                            }
                        },
                    ))
                    .child(sec_btn(
                        t,
                        ("load", i),
                        "Apply",
                        true,
                        p.is_none() || self.busy,
                        cx,
                        move |s, _| s.do_action(Action::Profile(i)),
                    )),
            );
        }

        let schedule_ready = self.cfg.schedule || self.cfg.profiles[..2].iter().all(Option::is_some);
        let automation = card(t)
            .gap_3()
            .child(
                colx()
                    .gap_0p5()
                    .child(section_title(t, "Automation"))
                    .child(meta(
                        t,
                        "Active while Xeneon Edge runs in the window or system tray.",
                    )),
            )
            .child(hairline(t))
            .child(
                row()
                    .justify_between()
                    .py_1()
                    .child(
                        colx()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child("Standby on screen lock"),
                            )
                            .child(meta(
                                t,
                                "Put the Edge to sleep when KDE locks and wake it on unlock.",
                            )),
                    )
                    .child(toggle_switch(t, "lock", self.cfg.lock, false, cx, |s, _| {
                        s.cfg.lock = !s.cfg.lock;
                        s.persist();
                    })),
            )
            .child(hairline(t))
            .child(
                row()
                    .justify_between()
                    .py_1()
                    .child(
                        colx()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child("Day & night schedule"),
                            )
                            .child(
                                num_text(
                                    t.text_secondary,
                                    if schedule_ready {
                                        "Apply Day at 07:00 and Night at 21:00"
                                    } else {
                                        "Save both Day and Night profiles above to enable scheduling"
                                    },
                                )
                                .text_size(px(12.)),
                            ),
                    )
                    .child(toggle_switch(
                        t,
                        "schedule",
                        self.cfg.schedule,
                        !schedule_ready,
                        cx,
                        |s, _| {
                            if s.cfg.schedule || s.cfg.profiles[..2].iter().all(Option::is_some) {
                                s.cfg.schedule = !s.cfg.schedule;
                                s.last_slot = None;
                                s.persist();
                            } else {
                                s.msg = "Save both Day and Night first".into();
                            }
                        },
                    )),
            );

        colx().gap_4().child(list).child(automation)
    }

    fn field(
        &self,
        t: &Tokens,
        id: String,
        edit: Edit,
        value: &str,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.editing == Some(edit);
        let selected_all = active && self.edit_all && !value.is_empty();
        let show_clear = matches!(edit, Edit::HaSearch | Edit::Apps) && !value.is_empty();
        let inner: AnyElement = if selected_all {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .child(
                    div()
                        .px_1()
                        .rounded(px(3.))
                        .bg(t.accent_selection)
                        .text_color(t.text_primary)
                        .truncate()
                        .child(value.to_string()),
                )
                .into_any_element()
        } else if active {
            let char_len = value.chars().count();
            let cursor = self.edit_cursor.min(char_len);
            let split = char_to_byte_idx(value, cursor);
            let (before, after) = value.split_at(split);
            let mut line = div()
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(t.text_primary);
            if !before.is_empty() {
                line = line.child(before.to_string());
            }
            line = line.child(
                div()
                    .flex_none()
                    .w(px(1.5))
                    .h(px(15.))
                    .bg(t.accent_text),
            );
            if !after.is_empty() {
                line = line.child(after.to_string());
            }
            line.into_any_element()
        } else if value.is_empty() {
            div()
                .truncate()
                .text_color(t.text_placeholder)
                .child(placeholder)
                .into_any_element()
        } else {
            div()
                .truncate()
                .text_color(t.text_primary)
                .child(value.to_string())
                .into_any_element()
        };

        let clear_id = format!("{id}-clear");
        let muted_fg = t.text_muted;
        let primary_fg = t.text_primary;
        let hover_bg = t.hover;
        let hover_border = t.text_muted;
        let focus = self.focus.clone();
        let entity = cx.entity().clone();
        let clear_click = cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            if let Some(target) = s.edit_target_for(edit) {
                target.clear();
            }
            s.start_editing(edit, false);
            w.focus(&s.focus, cx);
            w.refresh();
            cx.notify();
        });
        let field_click = cx.listener(move |s, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            s.start_editing(edit, e.click_count >= 2);
            w.focus(&s.focus, cx);
            w.refresh();
            cx.notify();
        });
        div()
            .id(id)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .h(px(CONTROL_H))
            .px_3()
            .rounded(px(R_MD))
            .bg(t.surface_recessed)
            .border_1()
            .border_color(if active {
                t.border_focus
            } else {
                t.border_strong
            })
            .when(!active, move |d| d.hover(move |h| h.border_color(hover_border)))
            .text_size(px(13.))
            .cursor_text()
            .when(active, move |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, win, cx| {
                            win.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, entity.clone()),
                                cx,
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(div().flex_1().min_w_0().overflow_hidden().child(inner))
            .when(show_clear, move |d| {
                d.child(
                    div()
                        .id(clear_id)
                        .flex_none()
                        .size(px(20.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(muted_fg)
                        .cursor_pointer()
                        .hover(move |h| h.bg(hover_bg).text_color(primary_fg))
                        .child("×")
                        .on_mouse_down(MouseButton::Left, clear_click),
                )
            })
            .on_mouse_down(MouseButton::Left, field_click)
    }

    fn catalog(&self, t: &Tokens, compact: bool, cx: &mut Context<Self>) -> Div {
        let hover_bg = t.selected;
        let hover_border = t.border_strong;
        let rows = widgets::CATALOG.len().div_ceil(6) as u16;
        let mut cards = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .grid()
            .grid_cols(6)
            .grid_rows(rows)
            .gap_2();
        for kind in widgets::CATALOG {
            let placing = self.placing == Some(kind);
            cards = cards.child(
                div()
                    .id(format!("cat-{}", kind as usize))
                    .size_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_1p5()
                    .px_2()
                    .rounded(px(R_LG))
                    .bg(if placing {
                        t.active_tint
                    } else {
                        t.surface_elevated
                    })
                    .border_1()
                    .border_color(if placing {
                        t.border_strong
                    } else {
                        t.border_card
                    })
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover_bg).border_color(hover_border))
                    .child(
                        div()
                            .size(px(if compact { 28. } else { 32. }))
                            .rounded(px(R_MD))
                            .bg(t.accent_container)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::kind(kind).el(
                                if compact { 15. } else { 17. },
                                if placing {
                                    t.accent_text
                                } else {
                                    t.text_primary
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(if compact { 11.5 } else { 12.5 }))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_primary)
                            .truncate()
                            .child(kind.name()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            s.select(None);
                            s.placing = Some(kind);
                            s.place_target = None;
                            cx.notify();
                        }),
                    ),
            );
        }
        colx()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(section_title(t, "Create widget"))
                    .child(muted(t, "Drag any widget onto the preview above")),
            )
            .child(cards)
    }

    fn settings(&self, t: &Tokens, id: u64, kind: Kind, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return div();
        };
        let s = w.settings.clone();
        let mut c = colx().gap_3();
        let path_input = |c: Div,
                          placeholder: &'static str,
                          target: Option<PickTarget>,
                          dir: bool,
                          cx: &mut Context<Panel>| {
            let mut r = row().gap_2();
            r = r.child(self.field(t, format!("path-{id}"), Edit::Path, &s.path, placeholder, cx));
            if let Some(target) = target {
                r = r.child(sec_btn(
                    t,
                    format!("browse-{id}"),
                    "Browse…",
                    false,
                    false,
                    cx,
                    move |s, _| s.browse(target, "Choose a file", dir),
                ));
            }
            c.child(r)
        };
        match kind {
            Kind::ImageVideo => {
                c = c.child(field_label(t, "Image file"));
                c = path_input(
                    c,
                    "Choose an image or GIF",
                    Some(PickTarget::Image(id)),
                    false,
                    cx,
                );
                let mut scale_tray = seg_tray(t);
                for (fill_val, name) in [(false, "Fit"), (true, "Fill")] {
                    scale_tray = scale_tray.child(seg_pill(
                        t,
                        format!("fill-{id}-{}", usize::from(fill_val)),
                        name,
                        s.fill == fill_val,
                        cx,
                        move |s, _| {
                            if let Some(w) = s.layout.widget_mut(id) {
                                w.settings.fill = fill_val;
                            }
                            s.save();
                            s.sync_edge();
                        },
                    ));
                }
                c = c.child(
                    row()
                        .justify_between()
                        .child(field_label(t, "Scaling"))
                        .child(scale_tray),
                );
            }
            Kind::Gallery => {
                c = c.child(field_label(t, "Image folder"));
                c = path_input(
                    c,
                    "Choose a folder of images",
                    Some(PickTarget::Gallery(id)),
                    true,
                    cx,
                );
                let delay = row()
                    .justify_between()
                    .child(field_label(t, "Slideshow interval"))
                    .child(
                        row()
                            .gap_2()
                            .child(sec_btn(
                                t,
                                format!("ddec-{id}"),
                                "−",
                                true,
                                s.delay <= 1,
                                cx,
                                move |s, _| {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.delay = w.settings.delay.saturating_sub(1).max(1);
                                    }
                                    s.save();
                                    s.sync_edge();
                                },
                            ))
                            .child(
                                num_text(t.text_primary, format!("{} s", s.delay))
                                    .w(px(52.))
                                    .text_center()
                                    .text_size(px(13.)),
                            )
                            .child(sec_btn(
                                t,
                                format!("dinc-{id}"),
                                "+",
                                true,
                                s.delay >= 120,
                                cx,
                                move |s, _| {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.delay = (w.settings.delay + 1).min(120);
                                    }
                                    s.save();
                                    s.sync_edge();
                                },
                            )),
                    );
                c = c.child(delay);
            }
            Kind::IFrame => {
                c = c.child(field_label(t, "Web address"));
                c = path_input(c, "https://example.com", None, false, cx);
                c = c.child(muted(
                    t,
                    "Tap the widget on the Edge to open this page in your browser.",
                ));
            }
            Kind::YouTube => {
                c = c.child(field_label(t, "YouTube link"));
                c = path_input(c, "https://youtu.be/…", None, false, cx);
                c = c.child(muted(t, "Shows the video thumbnail. Tap to open it."));
            }
            Kind::TwitchChat => {
                c = c.child(field_label(t, "Channel name"));
                c = c.child(self.field(
                    t,
                    format!("channel-{id}"),
                    Edit::Channel,
                    &s.channel,
                    "Enter Twitch channel",
                    cx,
                ));
                c = c.child(muted(t, "Reads public chat anonymously."));
            }
            Kind::LaunchApp => {
                let mut assigned = colx().gap_2().child(section_title(t, "Assigned apps"));
                if s.apps.is_empty() {
                    assigned = assigned.child(muted(
                        t,
                        "No apps added yet. Select from the list on the right.",
                    ));
                }
                for (i, app) in s.apps.iter().enumerate() {
                    let name = app.name.clone();
                    let key = name.clone();
                    assigned = assigned.child(hairline(t)).child(
                        row()
                            .py_0p5()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(t.text_primary)
                                    .child(name),
                            )
                            .child(danger_btn(
                                t,
                                format!("rmapp-{id}-{i}"),
                                "Remove",
                                true,
                                cx,
                                move |s, _| {
                                    if let Some(w) = s.layout.widget_mut(id) {
                                        w.settings.apps.retain(|a| a.name != key);
                                    }
                                    s.save();
                                    s.sync_edge();
                                },
                            )),
                    );
                }

                let query = self.app_query.trim().to_lowercase();
                let filtered_apps = Arc::new(
                    feeds::apps()
                        .iter()
                        .filter(|app| {
                            (query.is_empty() || app.name.to_lowercase().contains(&query))
                                && !s.apps.iter().any(|a| a.id == app.id)
                        })
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                let app_count = filtered_apps.len();
                let entity = cx.entity().clone();
                let hover_bg = t.hover;
                let text_primary = t.text_primary;
                let accent_text = t.accent_text;
                let border_subtle = t.border_subtle;
                let picker_body: AnyElement = if app_count == 0 {
                    colx()
                        .flex_1()
                        .child(muted(t, "No matching apps"))
                        .into_any_element()
                } else {
                    uniform_list(
                        ("applist", id),
                        app_count,
                        move |range, _window, _cx| {
                            range
                                .map(|ix| {
                                    let app = filtered_apps[ix].clone();
                                    let app_click = app.clone();
                                    let entity = entity.clone();
                                    div()
                                        .id(("pickapp", (id as usize).wrapping_mul(4096) + ix))
                                        .h(px(40.))
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .px_2p5()
                                        .border_b_1()
                                        .border_color(border_subtle)
                                        .cursor_pointer()
                                        .hover(move |d| d.bg(hover_bg))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(13.))
                                                .text_color(text_primary)
                                                .child(app.name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(accent_text)
                                                .child("Add"),
                                        )
                                        .on_click(move |_, window, cx| {
                                            let app_click = app_click.clone();
                                            entity.update(cx, |s, cx| {
                                                if let Some(w) = s.layout.widget_mut(id) {
                                                    w.settings.apps.push(app_click);
                                                }
                                                s.save();
                                                s.sync_edge();
                                                cx.notify();
                                            });
                                            window.refresh();
                                        })
                                })
                                .collect()
                        },
                    )
                    .flex_1()
                    .min_h_0()
                    .h_full()
                    .w_full()
                    .track_scroll(&self.app_picker_scroll)
                    .into_any_element()
                };
                return div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .h_full()
                    .gap_3()
                    .child(
                        card(t)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .overflow_hidden()
                            .gap_2p5()
                            .child(
                                div()
                                    .id(("assigned", id))
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(assigned),
                            ),
                    )
                    .child(
                        card(t)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .overflow_hidden()
                            .gap_2p5()
                            .child(
                                row()
                                    .flex_none()
                                    .justify_between()
                                    .child(section_title(t, "Installed apps"))
                                    .child(
                                        num_text(t.text_muted, format!("{app_count} available"))
                                            .text_size(px(12.)),
                                    ),
                            )
                            .child(row().flex_none().w_full().child(self.field(
                                t,
                                format!("apps-{id}"),
                                Edit::Apps,
                                &self.app_query,
                                "Search installed apps…",
                                cx,
                            )))
                            .child(picker_body),
                    );
            }
            Kind::StreamDeck => return self.stream_deck_settings(t, id, cx),
            Kind::HomeAssistant => return self.ha_widget_settings(t, id, cx),
            Kind::SensorChart => {
                c = c.child(field_label(t, "Sensor"));
                c = c.child(self.sensor_picker(t, id, 0, s.sensors[0], cx));
            }
            Kind::TwoSensors => {
                c = c.child(field_label(t, "Left sensor"));
                c = c.child(self.sensor_picker(t, id, 0, s.sensors[0], cx));
                c = c.child(field_label(t, "Right sensor"));
                c = c.child(self.sensor_picker(t, id, 1, s.sensors[1], cx));
            }
            Kind::DigitalClock | Kind::FlipClock => {
                c = c.child(self.toggle_row(t, id, "24-hour clock", s.h24, |s| &mut s.h24, cx));
            }
            Kind::AnalogClock => {}
            _ => {}
        }
        if matches!(
            kind,
            Kind::DigitalClock | Kind::FlipClock | Kind::AnalogClock
        ) {
            let secs = s.seconds;
            c = c.child(
                row()
                    .justify_between()
                    .child(field_label(t, "Show seconds"))
                    .child(toggle_switch(
                        t,
                        format!("secs-{id}"),
                        secs,
                        false,
                        cx,
                        move |s, _| {
                            if let Some(w) = s.layout.widget_mut(id) {
                                w.settings.seconds = !w.settings.seconds;
                            }
                            s.save();
                            s.sync_edge();
                        },
                    )),
            );
        }
        if kind == Kind::AiUsage {
            let snap = crate::ai_usage::snapshot();
            c = c
                .child(meta(t, kind.info()))
                .child(self.toggle_row(
                    t,
                    id,
                    "Antigravity (agy CLI)",
                    s.ai_show_antigravity,
                    |s| &mut s.ai_show_antigravity,
                    cx,
                ))
                .child(self.toggle_row(
                    t,
                    id,
                    "Codex (codex app-server)",
                    s.ai_show_codex,
                    |s| &mut s.ai_show_codex,
                    cx,
                ))
                .child(
                    row()
                        .justify_between()
                        .child(meta(
                            t,
                            if snap.loading {
                                "Refreshing usage windows…"
                            } else if let Some(n) = snap.total_reset_credits() {
                                if n == 0 {
                                    "Codex usage resets: 0 available"
                                } else {
                                    "Codex usage resets available"
                                }
                            } else {
                                "Tap the widget on the Edge to refresh anytime."
                            },
                        ))
                        .child(sec_btn(
                            t,
                            format!("ai-refresh-{id}"),
                            if snap.loading {
                                "Refreshing…"
                            } else {
                                "Refresh now"
                            },
                            true,
                            snap.loading,
                            cx,
                            |st, _| {
                                crate::ai_usage::refresh_now();
                                st.msg = "Refreshing AI usage…".into();
                            },
                        )),
                );
            if let Some(err) = &snap.agy_error
                && s.ai_show_antigravity
            {
                c = c.child(muted(t, format!("Antigravity: {err}")));
            }
            if let Some(err) = &snap.codex_error
                && s.ai_show_codex
            {
                c = c.child(muted(t, format!("Codex: {err}")));
            }
        }
        if matches!(
            kind,
            Kind::Media
                | Kind::VolumeControl
                | Kind::VolumeFaders
                | Kind::Notifications
                | Kind::Standby
        ) {
            c = c.child(meta(t, kind.info()));
        }
        c
    }

    fn toggle_row(
        &self,
        t: &Tokens,
        id: u64,
        name: &'static str,
        value: bool,
        field: fn(&mut widgets::Settings) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .justify_between()
            .child(field_label(t, name))
            .child(toggle_switch(
                t,
                format!("tg-{id}-{name}"),
                value,
                false,
                cx,
                move |s, _| {
                    if let Some(w) = s.layout.widget_mut(id) {
                        *field(&mut w.settings) = !*field(&mut w.settings);
                    }
                    s.save();
                    s.sync_edge();
                },
            ))
    }

    fn sensor_picker(
        &self,
        t: &Tokens,
        id: u64,
        slot: usize,
        current: Sensor,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut chips = div().flex().flex_wrap().gap_1p5();
        for sensor in SENSORS {
            chips = chips.child(chip(
                t,
                format!("sensor-{id}-{slot}-{}", sensor as usize),
                sensor.name(),
                current == sensor,
                cx,
                move |s, _| {
                    if let Some(w) = s.layout.widget_mut(id) {
                        w.settings.sensors[slot] = sensor;
                    }
                    s.save();
                    s.sync_edge();
                },
            ));
        }
        chips
    }

    fn configure(&self, t: &Tokens, id: u64, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return div();
        };
        let (kind, size, slot) = (w.kind, w.size, w.slot);
        let mut sizes = seg_tray(t);
        for s in SIZES {
            sizes = sizes.child(
                seg_pill(
                    t,
                    format!("size-{id}-{}", s as usize),
                    s.name(),
                    size == s,
                    cx,
                    move |st, _| {
                        if st.layout.resize(id, s) {
                            st.save();
                            st.sync_edge();
                        } else {
                            st.msg = "No room for that size on this page".into();
                        }
                    },
                )
                .px_2p5(),
            );
        }
        let header = row()
            .flex_none()
            .gap_2p5()
            .child(
                div()
                    .size(px(30.))
                    .rounded(px(R_MD))
                    .bg(t.accent_container)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::kind(kind).el(16., t.text_primary)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(section_title(t, kind.name())),
            )
            .child(
                num_text(t.text_muted, format!("Slot {}", slot + 1))
                    .text_size(px(12.)),
            )
            .child(sizes)
            .child(danger_btn(
                t,
                ("delete", id),
                "Delete widget",
                false,
                cx,
                move |s, _| {
                    s.layout.remove(id);
                    s.select(None);
                    s.save();
                    s.sync_edge();
                },
            ))
            .child(primary_btn(
                t,
                ("done", id),
                "Done",
                false,
                false,
                76.,
                cx,
                |s, _| s.select(None),
            ));
        let settings = self.settings(t, id, kind, cx);
        let body = if matches!(
            kind,
            Kind::LaunchApp | Kind::StreamDeck | Kind::HomeAssistant
        ) {
            // Split editors manage their own per-column scroll areas; an outer
            // scroll wrapper would remove their height bound and prevent inner scrolling.
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(settings)
                .into_any_element()
        } else {
            div()
                .id(("settings", id))
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(card(t).min_h_full().child(settings))
                .into_any_element()
        };
        colx().flex_1().min_h_0().gap_2p5().child(header).child(body)
    }

    fn widgets(&self, t: &Tokens, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let vw = f32::from(w.viewport_size().width);
        let vh = f32::from(w.viewport_size().height);
        let editing = self.sel.filter(|&id| self.widget(id).is_some());
        let available = (vw - SIDEBAR_W - 64.).max(320.);
        // Keep the preview size consistent whether a widget is selected or not so
        // clicking a widget never shrinks or jumps the screen, while still leaving
        // comfortable vertical space for widget editors below.
        let max_ph = ((vh - 136.) * 0.36).clamp(160., 300.);
        let pw = available
            .min(max_ph * render::EDGE.0 / render::EDGE.1)
            .max(1.);
        let scale = pw / render::EDGE.0;
        let ph = render::EDGE.1 * scale;
        let page = self.wpage.min(l.pages.len().saturating_sub(1));
        let live = self
            .state
            .lock()
            .map(|s| s.live.clone())
            .unwrap_or_default();
        let c = render::Ctx {
            live: &live,
            theme: l.theme,
            scale,
            interactive: false,
            now: self.now,
            state: Some(self.state.clone()),
            layout: None,
        };

        let page_count = l.pages.len();
        {
            let mut pb = self.page_pill_bounds.borrow_mut();
            pb.resize(page_count, Bounds::default());
        }
        let drag_from = if self.drag_page_moved {
            self.drag_page
        } else {
            None
        };
        let valid_gap = drag_from.and_then(|from| {
            let gap = self.drag_page_gap?;
            widgets::Layout::gap_to_target(from, gap, page_count).map(|_| gap)
        });

        let mut page_tray = seg_tray(t);
        for i in 0..page_count {
            let active = i == page;
            let is_dragged = drag_from == Some(i);
            let show_left_bar = valid_gap == Some(i);
            let show_right_bar = i + 1 == page_count && valid_gap == Some(page_count);
            let bounds_ref = self.page_pill_bounds.clone();
            let hover_bg = t.hover;
            let active_bg = t.active_tint;
            let primary = t.text_primary;
            let secondary = t.text_secondary;
            let accent = t.accent;
            let pill = div()
                .id(("wpage", i))
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .h(px(26.))
                .px_3()
                .rounded_full()
                .text_size(px(12.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .cursor_pointer()
                .when(active, move |d| d.bg(active_bg).text_color(primary))
                .when(!active, move |d| {
                    d.text_color(secondary)
                        .hover(move |h| h.bg(hover_bg).text_color(primary))
                })
                .when(is_dragged, |d| d.opacity(0.38))
                .child(
                    canvas(
                        move |b, _, _| {
                            if let Some(slot) = bounds_ref.borrow_mut().get_mut(i) {
                                *slot = b;
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(show_left_bar, move |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(-2.5))
                            .top(px(3.))
                            .w(px(2.5))
                            .h(px(20.))
                            .rounded_full()
                            .bg(accent),
                    )
                })
                .when(show_right_bar, move |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(-2.5))
                            .top(px(3.))
                            .w(px(2.5))
                            .h(px(20.))
                            .rounded_full()
                            .bg(accent),
                    )
                })
                .child(format!("Page {}", i + 1))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, _, _| {
                        s.drag_page = Some(i);
                        s.drag_page_origin = e.position;
                        s.drag_page_cursor = e.position;
                        s.drag_page_moved = false;
                        s.drag_page_gap = None;
                    }),
                );
            page_tray = page_tray.child(pill);
        }

        let header = row()
            .flex_none()
            .justify_between()
            .child(
                row()
                    .id("page-tabs")
                    .min_w_0()
                    .flex_1()
                    .overflow_x_scroll()
                    .gap_2()
                    .child(page_tray)
                    .child(sec_btn(t, "addpage", "+ Add page", false, false, cx, |s, _| {
                        s.layout.pages.push(widgets::Page::default());
                        s.wpage = s.layout.pages.len() - 1;
                        s.layout.active_page = s.wpage;
                        s.select(None);
                        s.save();
                        s.sync_edge();
                    })),
            )
            .when(l.pages.len() > 1, |d| {
                d.child(danger_btn(
                    t,
                    "remove-page",
                    format!("Remove page {}", page + 1),
                    false,
                    cx,
                    move |s, _| {
                        if s.layout.pages.len() > 1 && page < s.layout.pages.len() {
                            s.layout.pages.remove(page);
                            s.wpage = page.min(s.layout.pages.len() - 1);
                            s.layout.active_page = s.wpage;
                            s.select(None);
                            s.save();
                            s.sync_edge();
                        }
                    },
                ))
            });

        // Screen preview with edit overlays. Always framed against dark hardware backdrop.
        let preview = self.preview.clone();
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(pw))
            .h(px(ph))
            .rounded(px(R_MD))
            .overflow_hidden()
            .border_1()
            .border_color(t.border_strong)
            .child(render::screen(l, page, &c))
            .child(
                canvas(move |b, _, _| preview.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );

        if let Some(p) = l.pages.get(page) {
            if p.widgets.is_empty() && self.placing.is_none() {
                screen = screen.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .child(icons::Icon::Grid.el(20., rgba(0xffffff44)))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xffffff77))
                                .child("Drag a widget from below onto the preview"),
                        ),
                );
            }
            for widget in &p.widgets {
                let wid = widget.id;
                let (x, y, fw, fh) = render::rect(widget.slot, widget.size, l.portrait);
                let selected = self.sel == Some(wid);
                let slot = widget.slot;
                let dragging = self.moving == Some(wid);
                screen = screen.child(
                    div()
                        .id(("wslot", wid))
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .w(relative(fw))
                        .h(relative(fh))
                        .when(selected, |d| d.border_2().border_color(rgba(0xffffffcc)))
                        .when(dragging, |d| d.bg(rgba(0xffffff14)))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, _, cx| {
                                s.moving = Some(wid);
                                s.move_target = Some(slot);
                                cx.notify();
                            }),
                        ),
                );
            }
            if self.moving.is_some() || self.placing.is_some() {
                for cell in 0..widgets::SLOTS {
                    let (x, y, fw, fh) = render::rect(cell, widgets::Size::S, l.portrait);
                    screen = screen.child(
                        div()
                            .absolute()
                            .left(relative(x))
                            .top(relative(y))
                            .w(relative(fw))
                            .h(relative(fh))
                            .border_1()
                            .border_color(rgba(0xffffff1a)),
                    );
                }
            }
            let active_plan = if let Some(id) = self.moving {
                self.move_target.and_then(|raw| p.plan_move(id, raw))
            } else if let Some(kind) = self.placing {
                self.place_target
                    .and_then(|raw| p.plan_place_new(raw, kind.default_size()))
            } else {
                None
            };
            if let Some(plan) = active_plan {
                let stationary = self
                    .moving
                    .and_then(|id| p.widgets.iter().find(|w| w.id == id))
                    .is_some_and(|w| w.slot == plan.slot && plan.changes.is_empty());
                for &change in &plan.changes {
                    match change {
                        widgets::OverlapAction::Resize {
                            new_slot, new_size, ..
                        } => {
                            let (x, y, fw, fh) = render::rect(new_slot, new_size, l.portrait);
                            screen = screen.child(
                                div()
                                    .absolute()
                                    .left(relative(x))
                                    .top(relative(y))
                                    .w(relative(fw))
                                    .h(relative(fh))
                                    .border_1()
                                    .border_color(rgba(0xffffff2e))
                                    .bg(rgba(0x0d1018d4))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .px_2p5()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(t.info)
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .child(format!("Resize → {}", new_size.name())),
                                    ),
                            );
                        }
                        widgets::OverlapAction::Swap { id, new_slot } => {
                            if let Some(other) = p.widgets.iter().find(|w| w.id == id) {
                                let (x, y, fw, fh) =
                                    render::rect(new_slot, other.size, l.portrait);
                                screen = screen.child(
                                    div()
                                        .absolute()
                                        .left(relative(x))
                                        .top(relative(y))
                                        .w(relative(fw))
                                        .h(relative(fh))
                                        .border_1()
                                        .border_color(rgba(0xffffff2e))
                                        .bg(rgba(0x0d1018d4))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .px_2p5()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(t.info)
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xffffff))
                                                .child("Swap"),
                                        ),
                                );
                            }
                        }
                        widgets::OverlapAction::Replace { id } => {
                            if let Some(other) = p.widgets.iter().find(|w| w.id == id) {
                                let (x, y, fw, fh) =
                                    render::rect(other.slot, other.size, l.portrait);
                                screen = screen.child(
                                    div()
                                        .absolute()
                                        .left(relative(x))
                                        .top(relative(y))
                                        .w(relative(fw))
                                        .h(relative(fh))
                                        .border_1()
                                        .border_color(rgba(0xffffff2e))
                                        .bg(rgba(0x140d0ed8))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .px_2p5()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(t.danger)
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xffffff))
                                                .child("Replace"),
                                        ),
                                );
                            }
                        }
                    }
                }
                let (x, y, fw, fh) = render::rect(plan.slot, plan.size, l.portrait);
                screen = screen.child(
                    div()
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .w(relative(fw))
                        .h(relative(fh))
                        .border_1()
                        .border_color(rgba(0xffffff66))
                        .bg(rgba(0xffffff22))
                        .when(!stationary, |d| {
                            d.flex().items_center().justify_center().child(
                                div()
                                    .px_2p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(rgb(0xf4f4f6))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x0a0a0c))
                                    .child(plan.size.name()),
                            )
                        }),
                );
            }
        }

        let hint = if self.drag_page_moved {
            "Drop between page tabs to reorder. Press Escape to cancel."
        } else if self.moving.is_some() {
            "Drop on the grid to move. Larger neighbors resize automatically to fit."
        } else if self.placing.is_some() {
            "Drop on the grid to place. Neighbors resize to fit, or get replaced if fully covered."
        } else if l.pages.len() > 1 {
            "Click a widget to configure it, drag widgets to rearrange, or drag page tabs to reorder."
        } else {
            "Click a widget on the preview to configure it, or drag to rearrange."
        };

        // Dark hardware bezel hugs the actual 2560x720 screen bounds tightly so
        // there is never phantom black space on the sides pretending to be screen area.
        let bezel = div()
            .flex_none()
            .p_2()
            .bg(rgb(0x0b0b0e))
            .border_1()
            .border_color(t.border_card)
            .rounded(px(R_LG))
            .child(screen);
        let stage = div()
            .w_full()
            .flex()
            .flex_none()
            .justify_center()
            .child(bezel);

        colx()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .child(header)
            .child(stage)
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(muted(t, hint))
                    .when(available > 520., |d| {
                        d.child(
                            num_text(
                                t.text_muted,
                                if l.portrait {
                                    "720 × 2560 · Portrait"
                                } else {
                                    "2560 × 720 · Landscape"
                                },
                            )
                            .text_size(px(12.)),
                        )
                    }),
            )
            .child(if let Some(id) = editing {
                self.configure(t, id, cx)
            } else {
                self.catalog(t, vh < 720., cx)
            })
    }

    fn stream_deck_settings(&self, t: &Tokens, id: u64, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return div();
        };
        let s = w.settings.clone();
        let (cols, rows) = s.deck_dims();
        let total = cols * rows;
        let selected = self.deck_key.min(total.saturating_sub(1));
        let key = s.deck_slot(selected);

        let mut presets = div().flex().flex_wrap().gap_1p5();
        for (pc, pr) in DECK_PRESETS {
            presets = presets.child(chip(
                t,
                format!("deck-pre-{id}-{pc}x{pr}"),
                format!("{pc}×{pr}"),
                s.deck_cols == pc && s.deck_rows == pr,
                cx,
                move |st, _| {
                    if let Some(w) = st.layout.widget_mut(id) {
                        w.settings.deck_cols = pc;
                        w.settings.deck_rows = pr;
                    }
                    let max_idx = (pc as usize * pr as usize).saturating_sub(1);
                    st.deck_key = st.deck_key.min(max_idx);
                    st.save();
                    st.sync_edge();
                },
            ));
        }

        let dims = row()
            .gap_4()
            .child(
                row()
                    .gap_1p5()
                    .child(field_label(t, "Cols"))
                    .child(sec_btn(
                        t,
                        format!("dcol-dec-{id}"),
                        "−",
                        true,
                        cols <= 1,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_cols = w.settings.deck_cols.saturating_sub(1).max(1);
                                let max_idx = (w.settings.deck_cols as usize
                                    * w.settings.deck_rows as usize)
                                    .saturating_sub(1);
                                st.deck_key = st.deck_key.min(max_idx);
                            }
                            st.save();
                            st.sync_edge();
                        },
                    ))
                    .child(
                        num_text(t.text_primary, cols.to_string())
                            .w(px(24.))
                            .text_center()
                            .text_size(px(13.)),
                    )
                    .child(sec_btn(
                        t,
                        format!("dcol-inc-{id}"),
                        "+",
                        true,
                        cols >= 8,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_cols = (w.settings.deck_cols + 1).min(8);
                            }
                            st.save();
                            st.sync_edge();
                        },
                    )),
            )
            .child(
                row()
                    .gap_1p5()
                    .child(field_label(t, "Rows"))
                    .child(sec_btn(
                        t,
                        format!("drow-dec-{id}"),
                        "−",
                        true,
                        rows <= 1,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_rows = w.settings.deck_rows.saturating_sub(1).max(1);
                                let max_idx = (w.settings.deck_cols as usize
                                    * w.settings.deck_rows as usize)
                                    .saturating_sub(1);
                                st.deck_key = st.deck_key.min(max_idx);
                            }
                            st.save();
                            st.sync_edge();
                        },
                    ))
                    .child(
                        num_text(t.text_primary, rows.to_string())
                            .w(px(24.))
                            .text_center()
                            .text_size(px(13.)),
                    )
                    .child(sec_btn(
                        t,
                        format!("drow-inc-{id}"),
                        "+",
                        true,
                        rows >= 4,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_rows = (w.settings.deck_rows + 1).min(4);
                            }
                            st.save();
                            st.sync_edge();
                        },
                    )),
            );

        // Keep Stream Deck squircle keys 42x42 (matching hardware preview on dark bezel).
        let key_sz: f32 = if cols <= 6 {
            42.
        } else {
            (276. / cols as f32).floor().max(32.)
        };
        let key_r = (key_sz * 0.24).round();
        let mut mini_deck = colx()
            .items_center()
            .gap_1p5()
            .p_2p5()
            .rounded(px(R_LG))
            .bg(rgb(0x0b0b0e))
            .border_1()
            .border_color(t.border_card);
        for r in 0..rows {
            let mut row_el = row().justify_center().gap_1p5();
            for c_idx in 0..cols {
                let idx = r * cols + c_idx;
                let k = s.deck_slot(idx);
                let is_sel = idx == selected;
                let bg_hex = if k.action.is_empty() {
                    0x17171b
                } else if k.color == 0 {
                    DECK_DEFAULT_COLOR
                } else {
                    k.color
                };
                let title_text = if !k.label.trim().is_empty() {
                    k.label.clone()
                } else if k.action.is_empty() {
                    format!("{}", idx + 1)
                } else {
                    k.action.kind_name().to_string()
                };
                row_el = row_el.child(
                    div()
                        .id(format!("deck-slot-{id}-{idx}"))
                        .flex_none()
                        .size(px(key_sz))
                        .px_1()
                        .rounded(px(key_r))
                        .bg(rgb(bg_hex))
                        .border_2()
                        .border_color(if is_sel {
                            rgba(0xffffffcc)
                        } else {
                            rgb(0x282830)
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .truncate()
                                .text_xs()
                                .font_features(tnum())
                                .font_weight(if is_sel {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgb(if k.action.is_empty() && !is_sel {
                                    0x87888f
                                } else {
                                    0xffffff
                                }))
                                .child(title_text),
                        )
                        .on_click(cx.listener(move |st, _, _, cx| {
                            st.deck_key = idx;
                            st.editing = None;
                            cx.notify();
                        })),
                );
            }
            mini_deck = mini_deck.child(row_el);
        }

        let left = colx()
            .gap_2p5()
            .child(section_title(t, "Deck grid"))
            .child(presets)
            .child(dims)
            .child(muted(t, "Select a key to configure its action."))
            .child(mini_deck);

        let mut right = colx().gap_2p5().child(
            row()
                .justify_between()
                .child(section_title(t, format!("Key #{}", selected + 1)))
                .when(
                    !key.action.is_empty() || !key.label.is_empty() || key.icon.is_some(),
                    |d| {
                        d.child(danger_btn(
                            t,
                            format!("deck-clr-{id}-{selected}"),
                            "Clear key",
                            true,
                            cx,
                            move |st, _| {
                                if let Some(w) = st.layout.widget_mut(id) {
                                    *w.settings.deck_slot_mut(selected) = DeckKey::default();
                                }
                                st.editing = None;
                                st.save();
                                st.sync_edge();
                            },
                        ))
                    },
                ),
        );

        let cur_kind = match key.action {
            DeckAction::None => 0,
            DeckAction::LaunchApp { .. } => 1,
            DeckAction::Command { .. } => 2,
            DeckAction::Url { .. } => 3,
            DeckAction::Media { .. } => 4,
            DeckAction::SwitchPage { .. } => 5,
            DeckAction::HomeAssistant { .. } => 6,
        };
        let action_kinds = [
            (0, "Empty"),
            (1, "App"),
            (2, "Command"),
            (3, "URL"),
            (4, "Media"),
            (5, "Page"),
            (6, "Home Assistant"),
        ];
        let mut kind_row = div().flex().flex_wrap().gap_1p5();
        for (k_idx, k_name) in action_kinds {
            kind_row = kind_row.child(chip(
                t,
                format!("dkind-{id}-{selected}-{k_idx}"),
                k_name,
                cur_kind == k_idx,
                cx,
                move |st, _| {
                    if let Some(w) = st.layout.widget_mut(id) {
                        let slot = w.settings.deck_slot_mut(selected);
                        slot.action = match k_idx {
                            0 => DeckAction::None,
                            1 => DeckAction::LaunchApp {
                                id: String::new(),
                                app_icon: None,
                            },
                            2 => DeckAction::Command {
                                command: String::new(),
                            },
                            3 => DeckAction::Url { url: String::new() },
                            4 => DeckAction::Media {
                                control: MediaControl::PlayPause,
                            },
                            5 => DeckAction::SwitchPage { page: 0 },
                            _ => DeckAction::HomeAssistant {
                                entity_id: String::new(),
                                service: String::new(),
                            },
                        };
                    }
                    st.editing = None;
                    st.save();
                    st.sync_edge();
                },
            ));
        }
        right = right.child(field_label(t, "Action")).child(kind_row);

        let hover_bg = t.hover;
        match &key.action {
            DeckAction::None => {
                right = right.child(muted(
                    t,
                    "Choose an action type above to assign a command, app, or Home Assistant toggle.",
                ));
            }
            DeckAction::LaunchApp { id: cur_app, .. } => {
                if !cur_app.is_empty() {
                    right = right.child(meta(t, format!("Assigned: {cur_app}")));
                }
                right = right.child(self.field(
                    t,
                    format!("deck-appq-{id}-{selected}"),
                    Edit::Apps,
                    &self.app_query,
                    "Search installed apps…",
                    cx,
                ));
                let query = self.app_query.to_lowercase();
                let mut list = colx().gap_0();
                let mut count = 0;
                for app in feeds::apps() {
                    if !query.is_empty() && !app.name.to_lowercase().contains(&query) {
                        continue;
                    }
                    if count >= 24 {
                        break;
                    }
                    count += 1;
                    let picked = cur_app == &app.id;
                    let app = app.clone();
                    if count > 1 {
                        list = list.child(hairline(t));
                    }
                    list = list.child(
                        div()
                            .id(format!("dapp-{id}-{selected}-{}", app.id))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(px(R_MD))
                            .when(picked, |d| d.bg(t.selected))
                            .cursor_pointer()
                            .hover(move |d| d.bg(hover_bg))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(t.text_primary)
                                    .child(app.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if picked {
                                        t.accent_text
                                    } else {
                                        t.text_muted
                                    })
                                    .child(if picked { "Selected" } else { "Use" }),
                            )
                            .on_click(cx.listener(move |st, _, _, cx| {
                                if let Some(w) = st.layout.widget_mut(id) {
                                    let slot = w.settings.deck_slot_mut(selected);
                                    slot.action = DeckAction::LaunchApp {
                                        id: app.id.clone(),
                                        app_icon: app.icon.clone(),
                                    };
                                    if slot.label.trim().is_empty() {
                                        slot.label = app.name.clone();
                                    }
                                }
                                st.save();
                                st.sync_edge();
                                cx.notify();
                            })),
                    );
                }
                right = right.child(if count > 0 {
                    list
                } else {
                    muted(t, "No matching apps")
                });
            }
            DeckAction::Command { command } => {
                right = right.child(field_label(t, "Shell command (sh -c)")).child(
                    self.field(
                        t,
                        format!("deck-cmd-{id}-{selected}"),
                        Edit::DeckCommand,
                        command,
                        "e.g. pactl set-source-mute @DEFAULT_SOURCE@ toggle",
                        cx,
                    ),
                );
            }
            DeckAction::Url { url } => {
                right = right.child(field_label(t, "Web address")).child(self.field(
                    t,
                    format!("deck-url-{id}-{selected}"),
                    Edit::DeckUrl,
                    url,
                    "https://example.com",
                    cx,
                ));
            }
            DeckAction::Media { control } => {
                let mut mrow = div().flex().flex_wrap().gap_1p5();
                for mc in MEDIA_CONTROLS {
                    mrow = mrow.child(chip(
                        t,
                        format!("dmed-{id}-{selected}-{}", mc as usize),
                        mc.name(),
                        *control == mc,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_slot_mut(selected).action =
                                    DeckAction::Media { control: mc };
                            }
                            st.save();
                            st.sync_edge();
                        },
                    ));
                }
                right = right.child(field_label(t, "Media control")).child(mrow);
            }
            DeckAction::SwitchPage { page } => {
                let mut prow = div().flex().flex_wrap().gap_1p5();
                for p in 0..self.layout.pages.len().max(1) {
                    prow = prow.child(chip(
                        t,
                        format!("dpg-{id}-{selected}-{p}"),
                        format!("Page {}", p + 1),
                        *page == p,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id) {
                                w.settings.deck_slot_mut(selected).action =
                                    DeckAction::SwitchPage { page: p };
                            }
                            st.save();
                            st.sync_edge();
                        },
                    ));
                }
                right = right.child(field_label(t, "Target page")).child(prow);
            }
            DeckAction::HomeAssistant { entity_id, service } => {
                right = right
                    .child(field_label(t, "Entity ID"))
                    .child(self.field(
                        t,
                        format!("deck-hae-{id}-{selected}"),
                        Edit::DeckHaEntity,
                        entity_id,
                        "light.desk_lamp",
                        cx,
                    ))
                    .child(field_label(t, "Service override (optional)"))
                    .child(self.field(
                        t,
                        format!("deck-has-{id}-{selected}"),
                        Edit::DeckHaService,
                        service,
                        "Blank for smart toggle, or e.g. light.turn_on",
                        cx,
                    ));
                if !self.cfg.home_assistant.is_configured() {
                    right = right.child(
                        row()
                            .gap_2()
                            .child(muted(t, "Home Assistant is not connected yet."))
                            .child(primary_btn(
                                t,
                                format!("deck-ha-go-{id}"),
                                "Configure HA",
                                false,
                                false,
                                110.,
                                cx,
                                |st, _| {
                                    st.finish_editing();
                                    st.tab = 2;
                                    if !st.ha_discover_done && !st.ha_discovering {
                                        st.discover_ha();
                                    }
                                },
                            )),
                    );
                } else {
                    right = right.child(self.field(
                        t,
                        format!("deck-haq-{id}-{selected}"),
                        Edit::HaSearch,
                        &self.ha_query,
                        "Search Home Assistant entities…",
                        cx,
                    ));
                    let query = self.ha_query.trim().to_lowercase();
                    let mut list = colx().gap_0();
                    let mut count = 0;
                    for ent in ha::entities().iter() {
                        if !query.is_empty() && !ent.search_key.contains(&query) {
                            continue;
                        }
                        if count >= 20 {
                            break;
                        }
                        count += 1;
                        let picked = entity_id == &ent.entity_id;
                        let eid = ent.entity_id.clone();
                        let ename = ent.name.clone();
                        let estate = ent.display_state();
                        if count > 1 {
                            list = list.child(hairline(t));
                        }
                        list = list.child(
                            div()
                                .id(format!("dha-{id}-{selected}-{eid}"))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1p5()
                                .rounded(px(R_MD))
                                .when(picked, |d| d.bg(t.selected))
                                .cursor_pointer()
                                .hover(move |d| d.bg(hover_bg))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(t.text_primary)
                                        .child(ename.clone()),
                                )
                                .child(muted(t, estate))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if picked {
                                            t.accent_text
                                        } else {
                                            t.text_muted
                                        })
                                        .child(if picked { "Selected" } else { "Use" }),
                                )
                                .on_click(cx.listener(move |st, _, _, cx| {
                                    if let Some(w) = st.layout.widget_mut(id) {
                                        let slot = w.settings.deck_slot_mut(selected);
                                        let prev_svc = match &slot.action {
                                            DeckAction::HomeAssistant { service, .. } => {
                                                service.clone()
                                            }
                                            _ => String::new(),
                                        };
                                        slot.action = DeckAction::HomeAssistant {
                                            entity_id: eid.clone(),
                                            service: prev_svc,
                                        };
                                        if slot.label.trim().is_empty() {
                                            slot.label = ename.clone();
                                        }
                                    }
                                    st.save();
                                    st.sync_edge();
                                    cx.notify();
                                })),
                        );
                    }
                    right = right.child(if count > 0 {
                        list
                    } else {
                        muted(t, "No matching Home Assistant entities")
                    });
                }
            }
        }

        if !key.action.is_empty() {
            let mut swatches = row().flex_wrap().gap_1p5();
            for col_hex in DECK_COLORS {
                let sel_c =
                    key.color == col_hex || (key.color == 0 && col_hex == DECK_DEFAULT_COLOR);
                swatches = swatches.child(swatch(
                    t,
                    col_hex,
                    sel_c,
                    format!("dcol-{id}-{selected}-{col_hex:x}"),
                    cx,
                    move |st| {
                        if let Some(w) = st.layout.widget_mut(id) {
                            w.settings.deck_slot_mut(selected).color = col_hex;
                        }
                    },
                ));
            }
            let icon_label = key
                .icon
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Default icon")
                .to_string();
            let mut icon_row = row()
                .gap_2()
                .child(meta(t, icon_label).flex_1().truncate())
                .child(sec_btn(
                    t,
                    format!("dicon-pick-{id}-{selected}"),
                    "Image…",
                    true,
                    false,
                    cx,
                    move |st, _| {
                        st.browse(
                            PickTarget::DeckIcon(id, selected),
                            "Choose key image",
                            false,
                        )
                    },
                ));
            if key.icon.is_some() {
                icon_row = icon_row.child(sec_btn(
                    t,
                    format!("dicon-clr-{id}-{selected}"),
                    "Clear",
                    true,
                    false,
                    cx,
                    move |st, _| {
                        if let Some(w) = st.layout.widget_mut(id) {
                            w.settings.deck_slot_mut(selected).icon = None;
                        }
                        st.save();
                        st.sync_edge();
                    },
                ));
            }

            right = right
                .child(hairline(t))
                .child(field_label(t, "Label"))
                .child(self.field(
                    t,
                    format!("deck-lbl-{id}-{selected}"),
                    Edit::DeckLabel,
                    &key.label,
                    "Auto label (optional)",
                    cx,
                ))
                .child(field_label(t, "Key color"))
                .child(swatches)
                .child(field_label(t, "Custom image"))
                .child(icon_row);
        }

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .h_full()
            .gap_3()
            .child(
                div()
                    .id(("deck-left", id))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(card(t).min_h_full().child(left)),
            )
            .child(
                div()
                    .id(("deck-right", id))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(card(t).min_h_full().child(right)),
            )
    }

    fn ha_widget_settings(&self, t: &Tokens, id: u64, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return div();
        };
        let tiles = w.settings.ha_tiles.clone();
        let tile_count = tiles.len();
        {
            let mut b = self.ha_tile_bounds.borrow_mut();
            if b.len() != tile_count {
                b.resize(tile_count, Bounds::default());
            }
        }
        let drag_from = match self.drag_ha_tile {
            Some((wid, from)) if wid == id && self.drag_ha_moved => Some(from),
            _ => None,
        };
        let valid_gap = drag_from.and_then(|from| {
            self.drag_ha_gap.and_then(|g| {
                widgets::Layout::gap_to_target(from, g, tile_count).map(|_| g)
            })
        });
        let bar_color = t.text_primary;

        let mut left_list = colx().gap_2();
        if tiles.is_empty() {
            left_list = left_list.child(muted(
                t,
                "No entities added yet. Pick from the right or enter an entity ID below.",
            ));
        }
        for (i, tile) in tiles.iter().enumerate() {
            let live = ha::entity(&tile.entity_id);
            let is_colored = live.as_ref().is_some_and(|e| e.is_colored(tile.color));
            let accent = if tile.color != 0 {
                tile.color
            } else if let Some(e) = &live {
                e.accent_color()
            } else {
                ha::DEFAULT_ACTIVE_COLOR
            };
            let title = if !tile.label.trim().is_empty() {
                tile.label.clone()
            } else if let Some(e) = &live {
                e.tile_name().to_string()
            } else {
                tile.entity_id.clone()
            };
            let sub = live
                .as_ref()
                .map(|e| format!("{} · {}", e.entity_id, e.display_state()))
                .unwrap_or_else(|| tile.entity_id.clone());
            let mut color_row = row().gap_1p5();
            for col_hex in [0u32, 0xf5b800, 0x26c6da, 0x22c55e, 0xa855f7, 0xe04848] {
                let active = tile.color == col_hex;
                if col_hex == 0 {
                    color_row = color_row.child(chip(
                        t,
                        format!("hatc-{id}-{i}-auto"),
                        "Auto",
                        active,
                        cx,
                        move |st, _| {
                            if let Some(w) = st.layout.widget_mut(id)
                                && let Some(tile) = w.settings.ha_tiles.get_mut(i)
                            {
                                tile.color = 0;
                            }
                            st.save();
                            st.sync_edge();
                        },
                    ));
                } else {
                    color_row = color_row.child(swatch(
                        t,
                        col_hex,
                        active,
                        format!("hatc-{id}-{i}-{col_hex:x}"),
                        cx,
                        move |st| {
                            if let Some(w) = st.layout.widget_mut(id)
                                && let Some(tile) = w.settings.ha_tiles.get_mut(i)
                            {
                                tile.color = col_hex;
                            }
                        },
                    ));
                }
            }
            if i > 0 {
                left_list = left_list.child(hairline(t));
            }
            let is_dragged = drag_from == Some(i);
            let show_top_bar = valid_gap == Some(i);
            let show_bot_bar = i + 1 == tile_count && valid_gap == Some(tile_count);
            let bounds_ref = self.ha_tile_bounds.clone();

            let mut drag_handle = row()
                .id(("hadrag", id * 1024 + i as u64))
                .flex_1()
                .min_w_0()
                .gap_2p5()
                .child(
                    div()
                        .flex_none()
                        .size(px(30.))
                        .rounded_full()
                        .bg(t.accent_container)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::ha_entity(
                            live.as_ref(),
                            15.,
                            if is_colored {
                                rgb(accent)
                            } else {
                                t.text_muted
                            },
                        )),
                )
                .child(
                    colx()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(title),
                        )
                        .child(muted(t, sub).truncate()),
                );
            if tile_count > 1 {
                drag_handle = drag_handle.cursor_grab().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, _, _| {
                        s.drag_ha_tile = Some((id, i));
                        s.drag_ha_origin = e.position;
                        s.drag_ha_cursor = e.position;
                        s.drag_ha_moved = false;
                        s.drag_ha_gap = None;
                    }),
                );
            }

            let mut actions = row().flex_none().gap_1p5();
            if tile_count > 1 {
                actions = actions
                    .child(
                        sec_btn(
                            t,
                            format!("haup-{id}-{i}"),
                            "↑",
                            true,
                            i == 0,
                            cx,
                            move |st, _| {
                                if i > 0 {
                                    st.move_ha_tile(id, i, i - 1);
                                }
                            },
                        )
                        .w(px(COMPACT_H))
                        .px_0(),
                    )
                    .child(
                        sec_btn(
                            t,
                            format!("hadn-{id}-{i}"),
                            "↓",
                            true,
                            i + 1 >= tile_count,
                            cx,
                            move |st, _| {
                                st.move_ha_tile(id, i, i + 1);
                            },
                        )
                        .w(px(COMPACT_H))
                        .px_0(),
                    );
            }
            actions = actions.child(danger_btn(
                t,
                format!("rmha-{id}-{i}"),
                "Remove",
                true,
                cx,
                move |st, _| {
                    if let Some(w) = st.layout.widget_mut(id)
                        && i < w.settings.ha_tiles.len()
                    {
                        w.settings.ha_tiles.remove(i);
                    }
                    st.clear_ha_drag();
                    st.save();
                    st.sync_edge();
                },
            ));

            left_list = left_list.child(
                colx()
                    .relative()
                    .gap_2()
                    .py_1p5()
                    .when(is_dragged, |d| d.opacity(0.38))
                    .child(
                        canvas(
                            move |b, _, _| {
                                if let Some(slot) = bounds_ref.borrow_mut().get_mut(i) {
                                    *slot = b;
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(show_top_bar, move |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(-5.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(bar_color),
                        )
                    })
                    .when(show_bot_bar, move |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom(px(-5.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(bar_color),
                        )
                    })
                    .child(row().gap_2().child(drag_handle).child(actions))
                    .child(div().pl(px(40.)).child(color_row)),
            );
        }

        let left_card = card(t)
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .gap_3()
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(
                        row()
                            .gap_2()
                            .child(section_title(t, "Assigned entities"))
                            .child(
                                num_text(t.text_muted, format!("{tile_count}")).text_size(px(12.)),
                            ),
                    )
                    .when(tile_count > 1, |d| {
                        d.child(sec_btn(
                            t,
                            format!("ha-sort-{id}"),
                            "Sort A-Z",
                            true,
                            false,
                            cx,
                            move |st, _| {
                                if let Some(w) = st.layout.widget_mut(id) {
                                    w.settings.ha_tiles.sort_by_cached_key(|tile| {
                                        let primary = if !tile.label.trim().is_empty() {
                                            tile.label.trim().to_lowercase()
                                        } else if let Some(e) = ha::entity(&tile.entity_id) {
                                            e.tile_name().to_lowercase()
                                        } else {
                                            tile.entity_id.to_lowercase()
                                        };
                                        (primary, tile.entity_id.to_lowercase())
                                    });
                                }
                                st.clear_ha_drag();
                                st.save();
                                st.sync_edge();
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .id(("ha-assigned", id))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(left_list),
            )
            .child(hairline(t))
            .child(
                row()
                    .flex_none()
                    .gap_2()
                    .child(self.field(
                        t,
                        format!("ha-man-{id}"),
                        Edit::HaManualEntity,
                        &self.ha_manual,
                        "Add entity ID (e.g. light.office)",
                        cx,
                    ))
                    .child(sec_btn(
                        t,
                        format!("ha-man-add-{id}"),
                        "Add",
                        false,
                        self.ha_manual.trim().is_empty(),
                        cx,
                        move |st, _| {
                            let eid = st.ha_manual.trim().to_string();
                            if eid.is_empty() {
                                return;
                            }
                            if let Some(w) = st.layout.widget_mut(id)
                                && !w.settings.ha_tiles.iter().any(|tile| tile.entity_id == eid)
                            {
                                w.settings.ha_tiles.push(HaTile {
                                    entity_id: eid,
                                    label: String::new(),
                                    color: 0,
                                });
                            }
                            st.ha_manual.clear();
                            st.save();
                            st.sync_edge();
                        },
                    )),
            );

        let right_card = if !self.cfg.home_assistant.is_configured() {
            card(t)
                .flex_1()
                .min_w_0()
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .gap_3()
                .child(section_title(t, "Home Assistant entities"))
                .child(empty_state(
                    t,
                    icons::Icon::HomeAssistant,
                    t.text_secondary,
                    "Not connected",
                    "Connect your Home Assistant server to browse and add entities with one click.",
                    Some(
                        primary_btn(
                            t,
                            format!("ha-open-tab-{id}"),
                            "Open Home Assistant",
                            false,
                            false,
                            150.,
                            cx,
                            |st, _| {
                                st.finish_editing();
                                st.tab = 2;
                                if !st.ha_discover_done && !st.ha_discovering {
                                    st.discover_ha();
                                }
                            },
                        )
                        .into_any_element(),
                    ),
                ))
        } else {
            let filtered = self.filtered_ha_picker(&tiles);
            let total_matching = filtered.len();
            let entity = cx.entity().clone();
            let hover_bg = t.hover;
            let border_subtle = t.border_subtle;
            let border_strong = t.border_strong;
            let control_bg = t.control_bg;
            let control_hover = t.control_hover;
            let accent_container = t.accent_container;
            let text_primary = t.text_primary;
            let text_muted = t.text_muted;
            let accent_text = t.accent_text;

            let picker_body: AnyElement = if total_matching == 0 {
                colx()
                    .flex_1()
                    .pt_2()
                    .child(muted(t, "No matching entities"))
                    .into_any_element()
            } else {
                uniform_list(
                    ("ha-picker", id),
                    total_matching,
                    move |range, _window, _cx| {
                        range
                            .map(|ix| {
                                let ent = &filtered[ix];
                                let eid = ent.entity_id.clone();
                                let ename = ent.name.clone();
                                let sub = format!("{} · {}", ent.entity_id, ent.display_state());
                                let is_colored = ent.is_colored(0);
                                let accent = ent.accent_color();
                                let entity = entity.clone();
                                div()
                                    .id(("pickha", (id as usize).wrapping_mul(65536) + ix))
                                    .h(px(60.))
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .px_2p5()
                                    .border_b_1()
                                    .border_color(border_subtle)
                                    .cursor_pointer()
                                    .hover(move |d| d.bg(hover_bg))
                                    .child(
                                        div()
                                            .flex_none()
                                            .size(px(32.))
                                            .rounded_full()
                                            .bg(accent_container)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icons::ha_entity(
                                                Some(ent),
                                                16.,
                                                if is_colored { rgb(accent) } else { text_muted },
                                            )),
                                    )
                                    .child(
                                        colx()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(13.5))
                                                    .line_height(px(18.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(text_primary)
                                                    .child(ename),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .line_height(px(16.))
                                                    .text_color(text_muted)
                                                    .child(sub),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .h(px(26.))
                                            .px_3()
                                            .rounded_full()
                                            .bg(control_bg)
                                            .border_1()
                                            .border_color(border_strong)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(accent_text)
                                            .hover(move |h| h.bg(control_hover))
                                            .child("Add"),
                                    )
                                    .on_click(move |_, window, cx| {
                                        let eid = eid.clone();
                                        entity.update(cx, |st, cx| {
                                            if let Some(w) = st.layout.widget_mut(id) {
                                                w.settings.ha_tiles.push(HaTile {
                                                    entity_id: eid,
                                                    label: String::new(),
                                                    color: 0,
                                                });
                                            }
                                            st.save();
                                            st.sync_edge();
                                            cx.notify();
                                        });
                                        window.refresh();
                                    })
                            })
                            .collect()
                    },
                )
                .flex_1()
                .min_h_0()
                .h_full()
                .w_full()
                .track_scroll(&self.ha_picker_scroll)
                .into_any_element()
            };

            card(t)
                .flex_1()
                .min_w_0()
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .gap_3()
                .child(
                    row()
                        .flex_none()
                        .justify_between()
                        .child(section_title(t, "Home Assistant entities"))
                        .child(
                            num_text(t.text_muted, format!("{total_matching} available"))
                                .text_size(px(12.)),
                        ),
                )
                .child(row().flex_none().w_full().child(self.field(
                    t,
                    format!("ha-search-{id}"),
                    Edit::HaSearch,
                    &self.ha_query,
                    "Search entities by name or ID…",
                    cx,
                )))
                .child(picker_body)
        };

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .h_full()
            .gap_3()
            .child(left_card)
            .child(right_card)
    }

    fn home_assistant_tab(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {

        let url_val = &self.cfg.home_assistant.url;
        let normalized_current_url = ha::normalize_url(url_val);
        let token_val = &self.cfg.home_assistant.token;
        let token_display = if self.ha_show_token || token_val.is_empty() {
            token_val.clone()
        } else {
            let n = token_val.chars().count().min(36);
            "•".repeat(n)
        };

        let test_btn = primary_btn(
            t,
            "ha-test",
            if self.ha_testing {
                "Testing…"
            } else {
                "Save & test connection"
            },
            false,
            self.ha_testing,
            176.,
            cx,
            |st, _| {
                st.finish_editing();
                st.test_ha();
            },
        );

        let scan_btn = div()
            .id("ha-discover")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(COMPACT_H))
            .min_w(px(116.))
            .px_3()
            .rounded_full()
            .bg(t.control_bg)
            .border_1()
            .border_color(t.border_strong)
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text_primary)
            .when(self.ha_discovering, |d| {
                d.opacity(0.65)
                    .child(spinner(12., t.text_primary, t.border_strong))
            })
            .when(!self.ha_discovering, |d| {
                let hbg = t.control_hover;
                d.cursor_pointer().hover(move |h| h.bg(hbg))
            })
            .child(if self.ha_discovering {
                "Scanning…"
            } else {
                "Scan network"
            })
            .on_click(cx.listener(|st, _, _, cx| {
                if !st.ha_discovering {
                    st.discover_ha();
                    cx.notify();
                }
            }));

        let mut discovery_section = colx()
            .gap_2p5()
            .pt_3()
            .border_t_1()
            .border_color(t.border_subtle)
            .child(
                row()
                    .justify_between()
                    .child(kicker(t, "NETWORK DISCOVERY (TAILSCALE & LOCAL)"))
                    .child(scan_btn),
            );
        if self.ha_discovered.is_empty() {
            discovery_section = discovery_section.child(muted(
                t,
                if self.ha_discovering {
                    "Scanning Tailscale peers and local network for Home Assistant…"
                } else if self.ha_discover_done {
                    "No Home Assistant instances found. Check that Tailscale is running or enter an IP above."
                } else {
                    "Click Scan network to discover Home Assistant on Tailscale or your local network."
                },
            ));
        } else {
            let mut found_list = colx().gap_0();
            let hover_bg = t.hover;
            for (i, item) in self.ha_discovered.iter().enumerate() {
                let is_selected =
                    !normalized_current_url.is_empty() && normalized_current_url == item.url;
                let pick_url = item.url.clone();
                let pick_name = item.name.clone();
                if i > 0 {
                    found_list = found_list.child(hairline(t));
                }
                found_list = found_list.child(
                    row()
                        .gap_3()
                        .px_2p5()
                        .py_2()
                        .rounded(px(R_MD))
                        .when(is_selected, |d| d.bg(t.selected))
                        .when(!is_selected, move |d| d.hover(move |h| h.bg(hover_bg)))
                        .child(
                            colx()
                                .gap_0p5()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .truncate()
                                        .child(item.name.clone()),
                                )
                                .child(
                                    num_text(
                                        t.text_muted,
                                        format!("{} · {} · {}", item.source, item.url, item.detail),
                                    )
                                    .text_size(px(12.))
                                    .truncate(),
                                ),
                        )
                        .child(sec_btn(
                            t,
                            format!("ha-use-disc-{i}"),
                            if is_selected { "Selected" } else { "Use" },
                            true,
                            is_selected,
                            cx,
                            move |st, _| {
                                st.finish_editing();
                                st.cfg.home_assistant.url = pick_url.clone();
                                st.save();
                                st.msg = format!("Selected {pick_name} ({pick_url})");
                                if !st.cfg.home_assistant.token.trim().is_empty() && !st.ha_testing
                                {
                                    st.test_ha();
                                }
                            },
                        )),
                );
            }
            discovery_section = discovery_section.child(found_list);
        }

        let conn_card = card(t)
            .gap_3p5()
            .child(
                colx()
                    .gap_0p5()
                    .child(section_title(t, "Home Assistant connection"))
                    .child(meta(
                        t,
                        "Connect an instance to power Home Assistant tiles and Stream Deck keys.",
                    )),
            )
            .child(hairline(t))
            .child(
                colx()
                    .gap_1p5()
                    .child(field_label(t, "Server URL"))
                    .child(
                        row()
                            .w_full()
                            .gap_2()
                            .child(self.field(
                                t,
                                "ha-url".into(),
                                Edit::HaUrl,
                                url_val,
                                "192.168.1.50 or http://homeassistant.local:8123",
                                cx,
                            ))
                            .child(
                                div()
                                    .id("ha-url-paste")
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(CONTROL_H))
                                    .px_3()
                                    .rounded_full()
                                    .bg(t.control_bg)
                                    .border_1()
                                    .border_color(t.border_strong)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover({
                                        let hbg = t.control_hover;
                                        move |h| h.bg(hbg)
                                    })
                                    .child("Paste")
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|st, _, _, cx| {
                                        st.request_paste(Edit::HaUrl, true, cx);
                                    })),
                            )
                            .when(!url_val.is_empty(), |d| {
                                d.child(sec_btn(t, "ha-clr-url", "Clear", false, false, cx, |st, _| {
                                    st.cfg.home_assistant.url.clear();
                                    st.edit_all = false;
                                    st.save();
                                }))
                            }),
                    )
                    .child(muted(
                        t,
                        "Bare IP addresses automatically format to http://<ip>:8123.",
                    )),
            )
            .child(
                colx()
                    .gap_1p5()
                    .child(field_label(t, "Long-lived access token"))
                    .child(
                        row()
                            .w_full()
                            .gap_2()
                            .child(self.field(
                                t,
                                "ha-token".into(),
                                Edit::HaToken,
                                &token_display,
                                "Paste your Long-Lived Access Token",
                                cx,
                            ))
                            .child(
                                div()
                                    .id("ha-paste")
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(CONTROL_H))
                                    .px_3()
                                    .rounded_full()
                                    .bg(t.control_bg)
                                    .border_1()
                                    .border_color(t.border_strong)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover({
                                        let hbg = t.control_hover;
                                        move |h| h.bg(hbg)
                                    })
                                    .child("Paste")
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|st, _, _, cx| {
                                        st.request_paste(Edit::HaToken, true, cx);
                                    })),
                            )
                            .child(sec_btn(
                                t,
                                "ha-show-tok",
                                if self.ha_show_token { "Hide" } else { "Show" },
                                false,
                                token_val.is_empty(),
                                cx,
                                |st, _| st.ha_show_token = !st.ha_show_token,
                            ))
                            .when(!token_val.is_empty(), |d| {
                                d.child(sec_btn(t, "ha-clr-tok", "Clear", false, false, cx, |st, _| {
                                    st.cfg.home_assistant.token.clear();
                                    st.edit_all = false;
                                    st.save();
                                }))
                            }),
                    )
                    .child(muted(
                        t,
                        "Create one in Home Assistant under Profile -> Security -> Long-Lived Access Tokens. Stored locally with 0600 permissions.",
                    )),
            )
            .child(
                row()
                    .gap_2()
                    .child(test_btn)
                    .child(sec_btn(
                        t,
                        "ha-refresh",
                        "Refresh entities",
                        false,
                        !self.cfg.home_assistant.is_configured(),
                        cx,
                        |st, _| {
                            st.finish_editing();
                            st.save();
                            ha::wake();
                            st.msg = "Refreshing Home Assistant entities…".into();
                        },
                    )),
            )
            .child(discovery_section);

        let (total_loaded, filtered) = self.filtered_ha_tab();
        let filtered_count = filtered.len();
        let count_label = if self.ha_query.trim().is_empty() {
            format!("{total_loaded} loaded")
        } else {
            format!("{filtered_count} of {total_loaded}")
        };
        let mut browser = card(t)
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(section_title(t, "Entities"))
                    .child(num_text(t.text_muted, count_label).text_size(px(12.))),
            )
            .child(
                colx()
                    .gap_1p5()
                    .child(field_label(t, "Filter entities"))
                    .child(row().w_full().child(self.field(
                        t,
                        "ha-tab-search".into(),
                        Edit::HaSearch,
                        &self.ha_query,
                        "Search entities by name or ID…",
                        cx,
                    ))),
            );

        if total_loaded == 0 {
            browser = browser.child(empty_state(
                t,
                icons::Icon::HomeAssistant,
                t.text_muted,
                if self.cfg.home_assistant.is_configured() {
                    "No entities loaded yet"
                } else {
                    "Connect Home Assistant"
                },
                if self.cfg.home_assistant.is_configured() {
                    "Click Save & test connection above to verify credentials and load entities."
                } else {
                    "Enter your server URL and access token above, or pick a discovered server."
                },
                None,
            ));
        } else if filtered_count == 0 {
            browser = browser.child(empty_state(
                t,
                icons::Icon::HomeAssistant,
                t.text_muted,
                "No matching entities",
                "Try a different name or entity ID filter.",
                None,
            ));
        } else {
            let hover_bg = t.hover;
            let border_subtle = t.border_subtle;
            let border_strong = t.border_strong;
            let control_bg = t.control_bg;
            let control_hover = t.control_hover;
            let accent_container = t.accent_container;
            let text_primary = t.text_primary;
            let text_muted = t.text_muted;
            let list_el = uniform_list(
                "ha-tab-list",
                filtered_count,
                move |range, _window, _cx| {
                    range
                        .map(|ix| {
                            let ent = &filtered[ix];
                            let eid = ent.entity_id.clone();
                            let interactive = ent.is_interactive();
                            let activatable = ent.is_activatable();
                            let is_on = ent.is_on();
                            let is_colored = ent.is_colored(0);
                            let accent = ent.accent_color();
                            let name = ent.name.clone();
                            let state = ent.display_state();
                            let mut item = div()
                                .id(("hatab", ix))
                                .h(px(60.))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_3()
                                .px_2p5()
                                .border_b_1()
                                .border_color(border_subtle)
                                .hover(move |d| d.bg(hover_bg))
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(32.))
                                        .rounded_full()
                                        .bg(accent_container)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::ha_entity(
                                            Some(ent),
                                            16.,
                                            if is_colored { rgb(accent) } else { text_muted },
                                        )),
                                )
                                .child(
                                    colx()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.5))
                                                .line_height(px(18.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(text_primary)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .line_height(px(16.))
                                                .text_color(text_muted)
                                                .child(eid.clone()),
                                        ),
                                )
                                .child(
                                    num_text(
                                        if is_on { text_primary } else { text_muted },
                                        state,
                                    )
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM),
                                );
                            if interactive {
                                let trig_id = eid.clone();
                                item = item.child(
                                    div()
                                        .id(("hatog", ix))
                                        .flex_none()
                                        .h(px(28.))
                                        .px_3()
                                        .rounded_full()
                                        .bg(control_bg)
                                        .border_1()
                                        .border_color(border_strong)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(text_primary)
                                        .cursor_pointer()
                                        .hover(move |h| h.bg(control_hover))
                                        .child(if activatable { "Run" } else { "Toggle" })
                                        .on_click(move |_, window, _| {
                                            ha::trigger(&trig_id, "");
                                            window.refresh();
                                        }),
                                );
                            }
                            item
                        })
                        .collect()
                },
            )
            .h(px(420.))
            .w_full()
            .track_scroll(&self.ha_tab_scroll);
            browser = browser.child(list_el);
        }

        colx().gap_4().child(conn_card).child(browser)
    }

    fn screen_setup(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let mut mode_tray = seg_tray(t);
        for p in [false, true] {
            mode_tray = mode_tray.child(seg_pill(
                t,
                ("orient", usize::from(p)),
                if p { "Portrait" } else { "Landscape" },
                l.portrait == p,
                cx,
                move |s, _| {
                    s.layout.portrait = p;
                    s.save();
                    s.sync_edge();
                },
            ));
        }

        let display_card = card(t)
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        colx()
                            .gap_0p5()
                            .child(section_title(t, "Widget overlay"))
                            .child(meta(
                                t,
                                if l.show {
                                    "Widget pages are running fullscreen on the Xeneon Edge."
                                } else {
                                    "Enable to show your widget pages fullscreen on the Edge."
                                },
                            )),
                    )
                    .child(toggle_switch(t, "show", l.show, false, cx, |s, _| {
                        s.layout.show = !s.layout.show;
                        s.save();
                        s.sync_edge();
                        s.msg = if s.layout.show {
                            "Widget display started".into()
                        } else {
                            "Widget display stopped".into()
                        };
                    })),
            )
            .child(hairline(t))
            .child(
                row()
                    .justify_between()
                    .child(
                        colx()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child("Orientation"),
                            )
                            .child(meta(
                                t,
                                "Match how the Edge is rotated in your KDE display settings.",
                            )),
                    )
                    .child(mode_tray),
            );

        let mut pages = card(t)
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(section_title(t, "Pages"))
                    .child(sec_btn(t, "addpage2", "+ Add page", true, false, cx, |s, _| {
                        s.layout.pages.push(widgets::Page::default());
                        s.save();
                        s.sync_edge();
                    })),
            );
        for (i, pg) in l.pages.iter().enumerate() {
            pages = pages.child(hairline(t)).child(
                row()
                    .justify_between()
                    .py_0p5()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_primary)
                            .child(format!("Page {}", i + 1)),
                    )
                    .child(
                        num_text(
                            t.text_secondary,
                            format!(
                                "{} {}",
                                pg.widgets.len(),
                                if pg.widgets.len() == 1 {
                                    "widget"
                                } else {
                                    "widgets"
                                }
                            ),
                        )
                        .text_size(px(12.)),
                    ),
            );
        }

        let mut theme_rows = colx().gap_2p5();
        for (name, field, current) in [
            ("Device background", 0usize, l.theme.background),
            ("Widget background", 1, l.theme.widget),
            ("Widget accent", 2, l.theme.accent),
            ("Widget text", 3, l.theme.text),
        ] {
            let mut sw = row().gap_1p5();
            for color in PALETTE {
                sw = sw.child(swatch(
                    t,
                    color,
                    current == color,
                    format!("sw-{field}-{color:06x}"),
                    cx,
                    move |s| s.set_theme(field, color),
                ));
            }
            theme_rows = theme_rows.child(
                row()
                    .justify_between()
                    .child(field_label(t, name).w(px(148.)))
                    .child(sw),
            );
        }

        let transparency = row()
            .justify_between()
            .child(field_label(t, "Widget transparency"))
            .child(
                row()
                    .gap_2()
                    .child(sec_btn(
                        t,
                        "tr-dec",
                        "−",
                        true,
                        l.theme.transparency == 0,
                        cx,
                        |s, _| {
                            s.layout.theme.transparency =
                                s.layout.theme.transparency.saturating_sub(10);
                            s.save();
                            s.sync_edge();
                        },
                    ))
                    .child(
                        num_text(t.text_primary, format!("{}%", l.theme.transparency))
                            .w(px(48.))
                            .text_center()
                            .text_size(px(13.)),
                    )
                    .child(sec_btn(
                        t,
                        "tr-inc",
                        "+",
                        true,
                        l.theme.transparency >= 100,
                        cx,
                        |s, _| {
                            s.layout.theme.transparency = (s.layout.theme.transparency + 10).min(100);
                            s.save();
                            s.sync_edge();
                        },
                    )),
            );

        let personalization = card(t)
            .gap_3p5()
            .child(
                row()
                    .justify_between()
                    .child(
                        colx()
                            .gap_0p5()
                            .child(section_title(t, "Screen personalization"))
                            .child(meta(
                                t,
                                "Customize wallpaper, widget colors, and opacity on the Edge.",
                            )),
                    )
                    .child(sec_btn(
                        t,
                        "theme-reset",
                        "Reset to default",
                        true,
                        false,
                        cx,
                        |s, _| {
                            s.layout.theme = widgets::Theme::default();
                            s.layout.wallpaper.clear();
                            s.save();
                            s.sync_edge();
                        },
                    )),
            )
            .child(hairline(t))
            .child(
                colx()
                    .gap_1p5()
                    .child(field_label(t, "Wallpaper image"))
                    .child(
                        row()
                            .gap_2()
                            .child(self.field(
                                t,
                                "wallpaper".into(),
                                Edit::Wallpaper,
                                &l.wallpaper,
                                "Image shown behind widgets",
                                cx,
                            ))
                            .child(sec_btn(t, "wbrowse", "Browse…", false, false, cx, |s, _| {
                                s.browse(PickTarget::Wallpaper, "Choose a background image", false)
                            }))
                            .when(!l.wallpaper.is_empty(), |d| {
                                d.child(sec_btn(t, "wclear", "Clear", false, false, cx, |s, _| {
                                    s.layout.wallpaper.clear();
                                    s.save();
                                    s.sync_edge();
                                }))
                            }),
                    ),
            )
            .child(hairline(t))
            .child(theme_rows)
            .child(hairline(t))
            .child(transparency);

        colx()
            .gap_4()
            .child(display_card)
            .child(pages)
            .child(personalization)
    }

    fn set_theme(&mut self, field: usize, color: u32) {
        match field {
            0 => self.layout.theme.background = color,
            1 => self.layout.theme.widget = color,
            2 => self.layout.theme.accent = color,
            _ => self.layout.theme.text = color,
        }
    }

    fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let mut nav = colx().gap_0p5().px_3();
        let hover_bg = t.hover;
        let active_bg = t.active_tint;
        let primary = t.text_primary;
        let secondary = t.text_secondary;
        for (i, (name, icon)) in TABS.into_iter().enumerate() {
            let active = self.tab == i;
            nav = nav.child(
                div()
                    .id(("tab", i))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .h(px(34.))
                    .px_3()
                    .rounded(px(R_MD))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { primary } else { secondary })
                    .when(active, move |d| d.bg(active_bg))
                    .when(!active, move |d| d.hover(move |h| h.bg(hover_bg)))
                    .child(icon.el(16., if active { primary } else { t.text_muted }))
                    .child(name)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.finish_editing();
                        s.tab = i;
                        if i == 2 && !s.ha_discover_done && !s.ha_discovering {
                            s.discover_ha();
                        }
                        cx.notify();
                    })),
            );
        }

        let on = self.on == Some(true);

        let mut theme_tray = seg_tray(t).w_full();
        for (mode, label) in [(Mode::Dark, "Dark"), (Mode::Light, "Light")] {
            theme_tray = theme_tray.child(
                seg_pill(
                    t,
                    ("ui-theme", usize::from(!mode.is_dark())),
                    label,
                    self.cfg.ui_theme == mode,
                    cx,
                    move |s, _| {
                        if s.cfg.ui_theme != mode {
                            s.cfg.ui_theme = mode;
                            s.save();
                        }
                    },
                )
                .flex_1(),
            );
        }

        colx()
            .gap_0()
            .flex_none()
            .w(px(SIDEBAR_W))
            .h_full()
            .bg(t.surface_base)
            .child(
                row()
                    .gap_3()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .child(
                        img(self.icon.clone())
                            .size(px(38.)),
                    )
                    .child(
                        colx()
                            .gap_0()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child("Xeneon Edge"),
                            )
                            .child(muted(t, "Dashboard LCD")),
                    ),
            )
            .child(div().px_4().pb_1p5().child(kicker(t, "WORKSPACE")))
            .child(nav)
            .child(div().flex_1().min_h_0())
            .child(
                colx()
                    .gap_2p5()
                    .px_4()
                    .pb_3()
                    .child(kicker(t, "APPEARANCE"))
                    .child(theme_tray),
            )
            .child(div().px_4().child(hairline(t)))
            .child(
                row()
                    .gap_2()
                    .p_4()
                    .child(
                        sec_btn(t, "refresh", "Refresh", true, self.busy, cx, |s, _| {
                            s.do_action(Action::Read)
                        })
                        .flex_1(),
                    )
                    .child(
                        sec_btn(
                            t,
                            "power",
                            if on { "Standby" } else { "Wake" },
                            true,
                            self.busy,
                            cx,
                            move |s, _| s.do_action(Action::Power(!on)),
                        )
                        .flex_1(),
                    ),
            )
    }

    fn topbar(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let title = TABS[self.tab.min(TABS.len() - 1)].0;
        row()
            .flex_none()
            .h(px(TOPBAR_H))
            .justify_between()
            .pl_2()
            .pr_4()
            .bg(t.surface_base)
            .child(view_title(t, title))
            .child(
                row()
                    .gap_2p5()
                    .px_3()
                    .h(px(CONTROL_H))
                    .rounded_full()
                    .bg(t.surface_elevated)
                    .border_1()
                    .border_color(t.border_strong)
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_secondary)
                            .child("Widgets on Edge"),
                    )
                    .child(toggle_switch(t, "edge-toggle", l.show, false, cx, |s, _| {
                        s.layout.show = !s.layout.show;
                        s.save();
                        s.sync_edge();
                        s.msg = if s.layout.show {
                            "Widget display started".into()
                        } else {
                            "Widget display stopped".into()
                        };
                    })),
            )
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep GPUI focus attached whenever an input field is active, including after
        // reopening the window from the system tray.
        if self.editing.is_some() && !self.focus.is_focused(w) {
            w.focus(&self.focus, cx);
        }

        let t = self.tokens();
        let content = match self.tab {
            0 => self.widgets(&t, w, cx),
            1 => self.screen_setup(&t, cx),
            2 => self.home_assistant_tab(&t, cx),
            3 => self.picture(&t, cx),
            4 => self.picture(&t, cx),
            _ => self.profiles(&t, cx),
        };

        let sheet_inner = div().id("body").flex_1().min_h_0().p_5();
        let sheet_inner = if self.tab == 0 {
            sheet_inner.flex().flex_col().child(content)
        } else {
            sheet_inner.overflow_y_scroll().child(content)
        };

        let sheet = div()
            .flex_1()
            .min_h_0()
            .mr_2()
            .rounded(px(R_LG))
            .overflow_hidden()
            .bg(t.surface_recessed)
            .border_1()
            .border_color(t.border_subtle)
            .flex()
            .flex_col()
            .child(sheet_inner);

        let status_color = if self.on.is_none() && !self.busy {
            t.warning
        } else if self.msg.starts_with("Home Assistant: ") && !self.msg.contains("connected") {
            t.danger
        } else {
            t.text_muted
        };

        div()
            .id("root")
            .relative()
            .track_focus(&self.focus)
            .flex()
            .size_full()
            .bg(t.surface_base)
            .text_color(t.text_primary)
            .text_size(px(14.))
            .child(self.sidebar(&t, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.topbar(&t, cx))
                    .child(sheet)
                    .child(
                        row()
                            .flex_none()
                            .h(px(STATUSBAR_H))
                            .pl_2()
                            .pr_4()
                            .bg(t.surface_base)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(status_color)
                                    .child(self.msg.clone()),
                            ),
                    ),
            )
            .when(self.drag_page_moved, |d| {
                if let Some(from) = self.drag_page {
                    let pos = self.drag_page_cursor;
                    let target = self.drag_page_gap.and_then(|g| {
                        widgets::Layout::gap_to_target(from, g, self.layout.pages.len())
                    });
                    let label = match target {
                        Some(to) => format!("Page {} -> Page {}", from + 1, to + 1),
                        None => format!("Page {}", from + 1),
                    };
                    d.child(
                        div()
                            .absolute()
                            .left(pos.x + px(8.))
                            .top(pos.y + px(18.))
                            .flex()
                            .items_center()
                            .h(px(28.))
                            .px_3()
                            .rounded_full()
                            .bg(t.surface_elevated)
                            .border_1()
                            .border_color(t.border_strong)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(label),
                    )
                } else {
                    d
                }
            })
            .when(self.drag_ha_moved, |d| {
                if let Some((wid, from)) = self.drag_ha_tile
                    && let Some(w) = self.widget(wid)
                    && let Some(tile) = w.settings.ha_tiles.get(from)
                {
                    let pos = self.drag_ha_cursor;
                    let name = if !tile.label.trim().is_empty() {
                        tile.label.clone()
                    } else if let Some(e) = ha::entity(&tile.entity_id) {
                        e.tile_name().to_string()
                    } else {
                        tile.entity_id.clone()
                    };
                    let target = self.drag_ha_gap.and_then(|g| {
                        widgets::Layout::gap_to_target(from, g, w.settings.ha_tiles.len())
                    });
                    let label = match target {
                        Some(to) => format!("{name}  #{}", to + 1),
                        None => name,
                    };
                    d.child(
                        div()
                            .absolute()
                            .left(pos.x + px(10.))
                            .top(pos.y + px(16.))
                            .flex()
                            .items_center()
                            .h(px(28.))
                            .px_3()
                            .rounded_full()
                            .bg(t.surface_elevated)
                            .border_1()
                            .border_color(t.border_strong)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(label),
                    )
                } else {
                    d
                }
            })
            // Clicking outside any input field commits and clears editing state so carets never stick.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    if s.editing.is_some() {
                        let persisted = s.finish_editing();
                        if persisted {
                            s.save();
                            s.sync_edge();
                        }
                        w.refresh();
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.drag_page.is_some() && e.keystroke.key.eq_ignore_ascii_case("escape") {
                    cx.stop_propagation();
                    s.clear_page_drag();
                    w.refresh();
                    cx.notify();
                    return;
                }
                if s.drag_ha_tile.is_some() && e.keystroke.key.eq_ignore_ascii_case("escape") {
                    cx.stop_propagation();
                    s.clear_ha_drag();
                    w.refresh();
                    cx.notify();
                    return;
                }
                let Some(active_edit) = s.editing else {
                    return;
                };
                let k = &e.keystroke;
                if (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt {
                    match k.key.to_ascii_lowercase().as_str() {
                        "a" => {
                            cx.stop_propagation();
                            s.edit_all = true;
                            w.refresh();
                            cx.notify();
                            return;
                        }
                        "c" => {
                            cx.stop_propagation();
                            if let Some(val) = s.edit_value()
                                && !val.is_empty()
                                && (active_edit != Edit::HaToken || s.ha_show_token)
                            {
                                cx.write_to_clipboard(ClipboardItem::new_string(val));
                            }
                            return;
                        }
                        "x" => {
                            cx.stop_propagation();
                            if let Some(val) = s.edit_value()
                                && !val.is_empty()
                                && (active_edit != Edit::HaToken || s.ha_show_token)
                            {
                                cx.write_to_clipboard(ClipboardItem::new_string(val));
                            }
                            s.edit_clear();
                            w.refresh();
                            cx.notify();
                            return;
                        }
                        "v" => {
                            cx.stop_propagation();
                            s.request_paste(active_edit, false, cx);
                            return;
                        }
                        "backspace" => {
                            cx.stop_propagation();
                            s.edit_delete_word();
                            w.refresh();
                            cx.notify();
                            return;
                        }
                        "u" => {
                            cx.stop_propagation();
                            s.edit_clear();
                            w.refresh();
                            cx.notify();
                            return;
                        }
                        _ => return,
                    }
                }
                if k.modifiers.alt {
                    return;
                }
                match k.key.to_ascii_lowercase().as_str() {
                    "backspace" => {
                        cx.stop_propagation();
                        s.edit_backspace();
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "delete" => {
                        cx.stop_propagation();
                        s.edit_delete();
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "left" => {
                        cx.stop_propagation();
                        s.edit_move_cursor(-1, None);
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "right" => {
                        cx.stop_propagation();
                        s.edit_move_cursor(1, None);
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "home" => {
                        cx.stop_propagation();
                        s.edit_move_cursor(0, Some(false));
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "end" => {
                        cx.stop_propagation();
                        s.edit_move_cursor(0, Some(true));
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "tab" => {
                        let next = match active_edit {
                            Edit::HaUrl => Some(Edit::HaToken),
                            Edit::HaToken => Some(Edit::HaSearch),
                            Edit::HaSearch if s.tab == 2 => Some(Edit::HaUrl),
                            _ => None,
                        };
                        if let Some(next) = next {
                            cx.stop_propagation();
                            s.start_editing(next, false);
                            w.refresh();
                            cx.notify();
                            return;
                        }
                    }
                    "escape" | "enter" => {
                        cx.stop_propagation();
                        let persisted = s.finish_editing();
                        if persisted {
                            s.save();
                            s.sync_edge();
                        }
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    "space" => {
                        cx.stop_propagation();
                        s.edit_push(" ");
                        w.refresh();
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
                if let Some(t) = &k.key_char
                    && !t.is_empty()
                    && t.chars().all(|c| !c.is_control())
                {
                    cx.stop_propagation();
                    s.edit_push(t);
                    w.refresh();
                    cx.notify();
                } else if k.key.chars().count() == 1
                    && k.key.chars().all(|c| !c.is_control())
                {
                    cx.stop_propagation();
                    let ch = if k.modifiers.shift {
                        k.key.to_uppercase()
                    } else {
                        k.key.clone()
                    };
                    s.edit_push(&ch);
                    w.refresh();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some((wid, _from)) = s.drag_ha_tile {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.clear_ha_drag();
                        cx.notify();
                        return;
                    }
                    s.drag_ha_cursor = e.position;
                    let can_reorder = s.widget(wid).is_some_and(|w| w.settings.ha_tiles.len() > 1);
                    if !s.drag_ha_moved && can_reorder {
                        let dx = (e.position.x - s.drag_ha_origin.x).abs();
                        let dy = (e.position.y - s.drag_ha_origin.y).abs();
                        if dx >= px(6.) || dy >= px(6.) {
                            s.drag_ha_moved = true;
                        }
                    }
                    if s.drag_ha_moved {
                        s.drag_ha_gap = s.ha_tile_drop_gap(e.position);
                        cx.notify();
                    }
                    return;
                }
                if let Some(_from) = s.drag_page {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.clear_page_drag();
                        cx.notify();
                        return;
                    }
                    s.drag_page_cursor = e.position;
                    if !s.drag_page_moved && s.layout.pages.len() > 1 {
                        let dx = (e.position.x - s.drag_page_origin.x).abs();
                        let dy = (e.position.y - s.drag_page_origin.y).abs();
                        if dx >= px(6.) || dy >= px(6.) {
                            s.drag_page_moved = true;
                        }
                    }
                    if s.drag_page_moved {
                        s.drag_page_gap = s.page_drop_gap(e.position);
                        cx.notify();
                    }
                    return;
                }
                if s.placing.is_some() {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.placing = None;
                        s.place_target = None;
                        cx.notify();
                        return;
                    }
                    let target = s.place_slot(e.position);
                    if target != s.place_target {
                        s.place_target = target;
                        cx.notify();
                    }
                    return;
                }
                if s.moving.is_some() {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.moving = None;
                        s.move_target = None;
                        cx.notify();
                        return;
                    }
                    let target = s.preview_slot(e.position);
                    if target != s.move_target {
                        s.move_target = target;
                        cx.notify();
                    }
                    return;
                }
                if let Some(i) = s.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.drag = None;
                        cx.notify();
                        return;
                    }
                    let prev = s.thumb;
                    s.slide(i, e.position.x);
                    if s.thumb != prev {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    s.release(e.position.x, cx);
                    if let Some((wid, from)) = s.drag_ha_tile {
                        let moved = s.drag_ha_moved;
                        let gap = if moved {
                            s.ha_tile_drop_gap(e.position)
                        } else {
                            None
                        };
                        s.clear_ha_drag();
                        if moved {
                            s.drop_ha_tile(wid, from, gap);
                        }
                        cx.notify();
                    }
                    if let Some(from) = s.drag_page {
                        let moved = s.drag_page_moved;
                        let gap = if moved {
                            s.page_drop_gap(e.position)
                        } else {
                            None
                        };
                        s.clear_page_drag();
                        if moved {
                            s.drop_page(from, gap);
                        } else if from < s.layout.pages.len() {
                            s.wpage = from;
                            s.layout.active_page = from;
                            s.select(None);
                            s.save();
                            s.sync_edge();
                        }
                        cx.notify();
                    }
                    if s.placing.is_some() {
                        s.place_target = s.place_slot(e.position);
                        s.drop_new();
                        cx.notify();
                    }
                    if let Some(id) = s.moving {
                        s.move_target = s.preview_slot(e.position);
                        s.drop_widget();
                        s.select(Some(id));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    s.release(e.position.x, cx);
                    if s.drag_ha_tile.is_some() {
                        s.clear_ha_drag();
                        cx.notify();
                    }
                    if s.drag_page.is_some() {
                        s.clear_page_drag();
                        cx.notify();
                    }
                    if s.moving.is_some() {
                        s.moving = None;
                        s.move_target = None;
                        cx.notify();
                    }
                    if s.placing.is_some() {
                        s.placing = None;
                        s.place_target = None;
                        cx.notify();
                    }
                }),
            )
    }
}
