use super::*;
const MINT: u32 = 0x71efd1;
const MUTED: u32 = 0x9caab9;
const BG: u32 = 0x0c1016;
const TILE: u32 = 0x161d26;
const COLORS: [u32; 4] = [MINT, 0xafa1ff, 0x76bcff, 0xffb676];
const METRICS: [&str; 4] = ["CPU load", "Memory", "GPU load", "GPU temp"];
fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn col() -> Div {
    div().flex().flex_col().gap_3()
}
fn card() -> Div {
    col()
        .bg(rgb(TILE))
        .rounded_xl()
        .p_5()
        .border_1()
        .border_color(rgb(0x28313d))
}
fn label(t: impl Into<SharedString>) -> Div {
    div().text_color(rgb(MUTED)).text_sm().child(t.into())
}
fn heading(t: &'static str) -> Div {
    div().text_xl().font_weight(FontWeight::SEMIBOLD).child(t)
}
fn btn(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .py_2()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(rgb(if active { MINT } else { 0x25303d }))
        .text_color(rgb(if active { BG } else { 0xe0e8f2 }))
        .hover(move |d| d.bg(rgb(if active { 0xa1ffe7 } else { 0x354456 })))
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w);
            cx.notify()
        }))
}
impl Panel {
    fn slider(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let v = self.draft[i];
        let ratio = if self.drag == Some(i) {
            self.thumb
        } else {
            v as f32 / MAX[i] as f32
        };
        let color = [MINT, MINT, MINT, 0xff888c, 0x85df98, 0x78afff][i];
        let track = self.tracks[i].clone();
        row()
            .child(div().w(px(91.)).child(
                [
                    "Brightness",
                    "Contrast",
                    "Sharpness",
                    "Red",
                    "Green",
                    "Blue",
                ][i],
            ))
            .child(btn(("dec", i), "−", false, cx, move |s, _| {
                s.set_value(i, s.draft[i].saturating_sub(1))
            }))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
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
                            .bg(rgb(0x334051))
                            .child(
                                div()
                                    .rounded_full()
                                    .bg(rgb(color))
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
                            .bg(rgb(color)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            if s.busy && !s.reading {
                                return;
                            }
                            s.drag = Some(i);
                            s.slide(i, e.position.x);
                            cx.notify()
                        }),
                    ),
            )
            .child(btn(("inc", i), "+", false, cx, move |s, _| {
                s.set_value(i, (s.draft[i] + 1).min(MAX[i]))
            }))
            .child(
                div()
                    .w(px(36.))
                    .text_right()
                    .text_color(rgb(color))
                    .child(v.to_string()),
            )
    }
    fn picture(&self, cx: &mut Context<Self>) -> Div {
        if self.on != Some(true) {
            return card()
                .child(heading(if self.on == Some(false) {
                    if self.busy {
                        "Putting display in standby…"
                    } else {
                        "Display in standby"
                    }
                } else if self.busy {
                    "Reading display…"
                } else {
                    "Display unavailable"
                }))
                .child(label("Use Wake or Refresh to reconnect."));
        }
        let color = self.page == 1;
        let mut body = card().gap_5().child(
            row()
                .justify_between()
                .child(heading(if color {
                    "Color preset"
                } else {
                    "Picture settings"
                }))
                .child(btn("factory-reset", "Factory reset", false, cx, |s, _| {
                    s.do_action(Action::Reset)
                })),
        );
        if color {
            let mut chips = row().flex_wrap().gap_2();
            for (v, n) in PRESETS {
                chips = chips.child(btn(
                    ("preset", v as usize),
                    n,
                    self.draft[6] == v,
                    cx,
                    move |s, _| {
                        if s.draft[6] != v {
                            let mut p = s.draft;
                            p[6] = v;
                            s.do_action(Action::Apply(p))
                        }
                    },
                ));
            }
            body = body.child(chips);
        }
        if !color || self.draft[6] == 11 {
            for i in if color { 3..6 } else { 0..3 } {
                body = body.child(self.slider(i, cx));
            }
        } else {
            body = body.child(label("Choose Custom to edit individual RGB channels."));
        }
        body
    }
    fn profiles(&self, cx: &mut Context<Self>) -> Div {
        let mut list = card().child(heading("Picture profiles")).child(label(
            "Save your current slider values or apply a saved profile directly.",
        ));
        for (i, name) in NAMES.into_iter().enumerate() {
            let p = self.cfg.profiles[i];
            list = list.child(
                row()
                    .child(div().w(px(90.)).child(name))
                    .child(
                        label(
                            p.map(|v| format!("{}% brightness   /   {} contrast", v[0], v[1]))
                                .unwrap_or("Empty".into()),
                        )
                        .flex_1(),
                    )
                    .child(btn(
                        ("save", i),
                        if p.is_some() { "Overwrite" } else { "Save" },
                        false,
                        cx,
                        move |s, _| {
                            if s.on == Some(true) {
                                s.cfg.profiles[i] = Some(s.draft);
                                s.persist()
                            } else {
                                s.msg = "Wake the display first".into()
                            }
                        },
                    ))
                    .child(btn(("load", i), "Apply", p.is_some(), cx, move |s, _| {
                        s.do_action(Action::Profile(i))
                    })),
            );
        }
        col().child(list).child(
            card()
                .child(heading("Automation"))
                .child(label("Runs while Xeneon Edge is open or minimized."))
                .child(
                    row()
                        .justify_between()
                        .child("Standby on lock, wake on unlock")
                        .child(btn(
                            "lock",
                            if self.cfg.lock { "On" } else { "Off" },
                            self.cfg.lock,
                            cx,
                            |s, _| {
                                s.cfg.lock = !s.cfg.lock;
                                s.persist()
                            },
                        )),
                )
                .child(
                    row()
                        .justify_between()
                        .child("Day at 07:00  /  Night at 21:00")
                        .child(btn(
                            "schedule",
                            if self.cfg.schedule { "On" } else { "Off" },
                            self.cfg.schedule,
                            cx,
                            |s, _| {
                                if s.cfg.schedule || s.cfg.profiles[..2].iter().all(Option::is_some)
                                {
                                    s.cfg.schedule = !s.cfg.schedule;
                                    s.last_slot = None;
                                    s.persist()
                                } else {
                                    s.msg = "Save both Day and Night first".into()
                                }
                            },
                        )),
                ),
        )
    }
    fn dash(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let wide = w.viewport_size().width > px(1400.);
        let mut cards = row().w_full();
        let mut options = row();
        for i in 0..4 {
            options = options.child(btn(
                ("metric", i),
                METRICS[i],
                !self.cfg.hidden[i],
                cx,
                move |s, _| {
                    s.cfg.hidden[i] = !s.cfg.hidden[i];
                    s.persist()
                },
            ));
            if self.cfg.hidden[i] {
                continue;
            }
            let mut graph = row()
                .items_end()
                .h(px(if wide { 130. } else { 65. }))
                .gap(px(2.));
            for j in 0..40 {
                let val = self.history[i].get(j).copied().unwrap_or(0.);
                graph = graph.child(
                    div()
                        .flex_1()
                        .rounded_sm()
                        .bg(rgb(COLORS[i]))
                        .h(relative((val / 100.).clamp(0.025, 1.))),
                );
            }
            cards = cards.child(
                card()
                    .flex_1()
                    .child(label(METRICS[i]))
                    .child(
                        div()
                            .text_size(px(if wide { 68. } else { 32. }))
                            .text_color(rgb(COLORS[i]))
                            .child(
                                self.live.values[i]
                                    .map(|v| format!("{v:.0}{}", if i == 3 { "°C" } else { "%" }))
                                    .unwrap_or("—".into()),
                            ),
                    )
                    .child(graph),
            );
        }
        let mut media = row().bg(rgb(TILE)).rounded_xl().p_5().child(
            col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(self.live.title.clone()))
                .child(label(self.live.artist.clone()).truncate()),
        );
        if !self.live.player.is_empty() {
            for (title, method) in [
                ("Previous", "Previous"),
                ("Play / Pause", "PlayPause"),
                ("Next", "Next"),
            ] {
                media = media.child(btn(title, title, false, cx, move |s, _| {
                    live::media(s.live.player.clone(), method)
                }));
            }
        }
        col()
            .gap_5()
            .child(
                row()
                    .justify_between()
                    .child(heading("System monitor"))
                    .child(div().text_2xl().child(self.live.clock.clone()))
                    .child(btn(
                        "full",
                        if w.is_fullscreen() {
                            "Exit fullscreen"
                        } else {
                            "Fullscreen"
                        },
                        false,
                        cx,
                        |_, w| w.toggle_fullscreen(),
                    )),
            )
            .child(cards)
            .child(media)
            .child(options)
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.show {
            w.activate_window();
            self.show = false;
        }
        let mut nav = row().gap_2();
        for (i, name) in ["Display", "Color", "Profiles", "Dashboard"]
            .into_iter()
            .enumerate()
        {
            nav = nav.child(btn(("tab", i), name, self.page == i, cx, move |s, _| {
                s.page = i
            }));
        }
        let on = self.on == Some(true);
        let header = row()
            .justify_between()
            .child(
                row()
                    .child(img(self.icon.clone()).size(px(38.)))
                    .child(heading("XENEON EDGE")),
            )
            .child(nav)
            .child(
                row()
                    .child(btn("refresh", "Refresh", false, cx, |s, _| {
                        s.do_action(Action::Read)
                    }))
                    .child(btn(
                        "power",
                        if on { "Standby" } else { "Wake" },
                        false,
                        cx,
                        move |s, _| s.do_action(Action::Power(!on)),
                    )),
            );
        if self.dashboard || (self.page == 3 && w.is_fullscreen()) {
            return col()
                .size_full()
                .bg(rgb(BG))
                .text_color(rgb(0xf4f7fb))
                .text_base()
                .p_6()
                .justify_center()
                .child(self.dash(w, cx))
                .into_any_element();
        }
        let content = match self.page {
            2 => self.profiles(cx),
            3 => self.dash(w, cx),
            0 if self.on == Some(true) => {
                let mut quick = row().child(heading("Quick profiles").flex_1());
                for (i, name) in NAMES.into_iter().enumerate() {
                    let p = self.cfg.profiles[i];
                    quick = quick.child(btn(
                        ("quick", i),
                        if p.is_some() {
                            name.to_string()
                        } else {
                            format!("+ {name}")
                        },
                        p.is_some() && p == self.saved,
                        cx,
                        move |s, _| {
                            if p.is_some() {
                                s.do_action(Action::Profile(i))
                            } else {
                                s.page = 2
                            }
                        },
                    ));
                }
                col().gap_5().child(self.picture(cx)).child(card().child(quick).child(label("Create profiles in Profiles. Selecting a saved profile applies it immediately.")))
            }
            _ => self.picture(cx),
        };
        col()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(0xf4f7fb))
            .text_base()
            .p_6()
            .gap_5()
            .child(header)
            .child(
                div()
                    .id("body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
            .child(
                row()
                    .justify_between()
                    .child(label(self.msg.clone()).text_color(rgb(
                        if self.on.is_none() && !self.busy {
                            0xffaf85
                        } else {
                            MINT
                        },
                    )))
                    .child(label(if self.tray.is_some() {
                        "DDC/CI   /   Tray active"
                    } else {
                        "DDC/CI"
                    })),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(i) = s.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.drag = None;
                        cx.notify();
                        return;
                    }
                    let prev = s.thumb;
                    s.slide(i, e.position.x);
                    if s.thumb != prev {
                        cx.notify()
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.release(e.position.x, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.release(e.position.x, cx)),
            )
            .into_any_element()
    }
}
