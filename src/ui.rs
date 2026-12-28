use super::*;
use widgets::{SENSORS, SIZES, Sensor};

const SIDEBAR: u32 = 0x131313;
const MAIN: u32 = 0x1f1f1f;
const CARD: u32 = 0x2b2b2b;
const HI: u32 = 0x3a3a3a;
const FIELD: u32 = 0x141414;
const LINE: u32 = 0x3d3d3d;
const YELLOW: u32 = 0xebe81a;
const TEXT: u32 = 0xffffff;
const MUTED: u32 = 0x9a9a9a;
const TABS: [&str; 5] = ["Widgets", "Screen Setup", "Display", "Color", "Profiles"];
const PALETTE: [u32; 10] = [
    0x000000, 0x1f1f1f, 0x2b2b2b, 0xffffff, 0xebe81a, 0x407dfe, 0x37b6ff, 0xff4d4d, 0x4dd07a,
    0x9147ff,
];

fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn colx() -> Div {
    div().flex().flex_col().gap_3()
}
fn card() -> Div {
    colx().bg(rgb(CARD)).rounded_lg().p_4()
}
fn label(t: impl Into<SharedString>) -> Div {
    div().text_color(rgb(MUTED)).text_sm().child(t.into())
}
fn heading(t: &'static str) -> Div {
    div().text_lg().font_weight(FontWeight::SEMIBOLD).child(t)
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
        .flex_none()
        .rounded(px(4.))
        .px_3()
        .py_1()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(active, |d| d.bg(rgb(YELLOW)).text_color(rgb(0x000000)))
        .when(!active, |d| d.bg(rgb(HI)).text_color(rgb(TEXT)))
        .hover(move |d| d.bg(rgb(if active { 0xfff45a } else { 0x4a4a4a })))
        .child(text.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w);
            cx.notify()
        }))
}
fn swatch(
    color: u32,
    selected: bool,
    id: impl Into<ElementId>,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.))
        .rounded(px(4.))
        .bg(rgb(color))
        .border_2()
        .border_color(rgb(if selected { YELLOW } else { LINE }))
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, _| {
            f(s);
            s.save();
            s.sync_edge();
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
        let color = [YELLOW, YELLOW, YELLOW, 0xff888c, 0x85df98, 0x78afff][i];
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
                        div().w_full().rounded_full().h(px(6.)).bg(rgb(LINE)).child(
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
        let color = self.tab == 3;
        let mut body = card().gap_4().child(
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
        colx().gap_4().child(list).child(
            card()
                .child(heading("Automation"))
                .child(label("Runs while Xeneon Edge is open."))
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

    fn field(
        &self,
        id: String,
        edit: Edit,
        value: &str,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.editing == Some(edit);
        let text = if active {
            format!("{value}│")
        } else if value.is_empty() {
            placeholder.to_string()
        } else {
            value.to_string()
        };
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .truncate()
            .px_3()
            .py_2()
            .rounded(px(4.))
            .bg(rgb(FIELD))
            .border_1()
            .border_color(rgb(if active { YELLOW } else { LINE }))
            .text_sm()
            .cursor_text()
            .text_color(if value.is_empty() && !active {
                rgb(MUTED)
            } else {
                rgb(TEXT)
            })
            .track_focus(&self.focus)
            .child(text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| {
                    s.editing = Some(edit);
                    w.focus(&s.focus, cx);
                    cx.notify();
                }),
            )
    }

    fn catalog(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let mut grid = colx().flex_1().min_h_0().gap_2().child(
            row()
                .flex_none()
                .justify_between()
                .child(heading("Create Widget"))
                .child(label("Drag a widget onto the preview to place it.")),
        );
        for group in widgets::CATALOG.chunks(5) {
            let mut line = row().gap_2().flex_1().min_h_0();
            for &kind in group {
                line = line.child(
                    div()
                        .id(format!("cat-{}", kind as usize))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .rounded(px(7.))
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(if self.placing == Some(kind) {
                            YELLOW
                        } else {
                            LINE
                        }))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(HI)).border_color(rgb(YELLOW)))
                        .child(icons::kind(kind).el(if compact { 19. } else { 24. }, rgb(YELLOW)))
                        .child(
                            div()
                                .text_size(px(if compact { 13. } else { 14. }))
                                .font_weight(FontWeight::MEDIUM)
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
            grid = grid.child(line);
        }
        grid
    }

    fn settings(&self, id: u64, kind: Kind, cx: &mut Context<Self>) -> Div {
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
            r = r.child(self.field(format!("path-{id}"), Edit::Path, &s.path, placeholder, cx));
            if let Some(target) = target {
                r = r.child(btn(
                    format!("browse-{id}"),
                    "Browse…",
                    false,
                    cx,
                    move |s, _| s.browse(target, "Choose a file", dir),
                ));
            }
            c.child(r)
        };
        match kind {
            Kind::ImageVideo => {
                c = c.child(label("Image"));
                c = path_input(
                    c,
                    "Choose an image or GIF",
                    Some(PickTarget::Image(id)),
                    false,
                    cx,
                );
                c = c.child(row().gap_2().child(label("Scaling")).flex_1().child(btn(
                    format!("fill-{id}"),
                    if s.fill { "Fill" } else { "Fit" },
                    s.fill,
                    cx,
                    move |s, _| {
                        if let Some(w) = s.layout.widget_mut(id) {
                            w.settings.fill = !w.settings.fill;
                        }
                        s.save();
                        s.sync_edge();
                    },
                )));
            }
            Kind::Gallery => {
                c = c.child(label("Folder"));
                c = path_input(
                    c,
                    "Choose a folder of images",
                    Some(PickTarget::Gallery(id)),
                    true,
                    cx,
                );
                let mut delay = row().gap_2().child(label("Slideshow delay").flex_1());
                delay = delay.child(btn(format!("ddec-{id}"), "−", false, cx, move |s, _| {
                    if let Some(w) = s.layout.widget_mut(id) {
                        w.settings.delay = w.settings.delay.saturating_sub(1).max(1);
                    }
                    s.save();
                    s.sync_edge();
                }));
                delay = delay.child(
                    div()
                        .w(px(64.))
                        .text_center()
                        .child(format!("{} s", s.delay)),
                );
                delay = delay.child(btn(format!("dinc-{id}"), "+", false, cx, move |s, _| {
                    if let Some(w) = s.layout.widget_mut(id) {
                        w.settings.delay = (w.settings.delay + 1).min(120);
                    }
                    s.save();
                    s.sync_edge();
                }));
                c = c.child(delay);
            }
            Kind::IFrame => {
                c = c.child(label("Web address"));
                c = path_input(c, "https://example.com", None, false, cx);
                c = c.child(label("Tap the widget to open the page in your browser."));
            }
            Kind::YouTube => {
                c = c.child(label("YouTube link"));
                c = path_input(c, "https://youtu.be/…", None, false, cx);
                c = c.child(label("Shows the video thumbnail. Tap to open it."));
            }
            Kind::TwitchChat => {
                c = c.child(label("Channel"));
                c = c.child(self.field(
                    format!("channel-{id}"),
                    Edit::Channel,
                    &s.channel,
                    "channel name",
                    cx,
                ));
                c = c.child(label("Reads public chat anonymously."));
            }
            Kind::LaunchApp => {
                c = c.child(label("Assigned apps"));
                if s.apps.is_empty() {
                    c = c.child(label("No apps added yet."));
                }
                for (i, app) in s.apps.iter().enumerate() {
                    let name = app.name.clone();
                    let key = name.clone();
                    c = c.child(
                        row()
                            .child(div().flex_1().min_w_0().truncate().text_sm().child(name))
                            .child(btn(
                                format!("rmapp-{id}-{i}"),
                                "Remove",
                                false,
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
                let assigned = c;
                c = colx().gap_2().child(self.field(
                    format!("apps-{id}"),
                    Edit::Apps,
                    &self.app_query,
                    "Search apps",
                    cx,
                ));
                let query = self.app_query.to_lowercase();
                let mut list = colx().gap_1();
                let mut count = 0;
                for app in feeds::apps() {
                    if !query.is_empty() && !app.name.to_lowercase().contains(&query) {
                        continue;
                    }
                    if s.apps.iter().any(|a| a.id == app.id) {
                        continue;
                    }
                    if count >= 40 {
                        break;
                    }
                    count += 1;
                    let app = app.clone();
                    list = list.child(
                        div()
                            .id(format!("pickapp-{id}-{}", app.id))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(HI)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(app.name.clone()),
                            )
                            .child(div().text_xs().text_color(rgb(YELLOW)).child("+"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(w) = s.layout.widget_mut(id) {
                                    w.settings.apps.push(app.clone());
                                }
                                s.save();
                                s.sync_edge();
                                cx.notify();
                            })),
                    );
                }
                c = c.child(if count > 0 {
                    list
                } else {
                    label("No matching apps")
                });
                return div()
                    .flex()
                    .gap_2()
                    .h_full()
                    .child(
                        div()
                            .id(("assigned", id))
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .child(card().min_h_full().child(assigned)),
                    )
                    .child(
                        div()
                            .id(("applist", id))
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .child(card().child(c)),
                    );
            }
            Kind::SensorChart => {
                c = c.child(label("Sensor"));
                c = c.child(self.sensor_picker(id, 0, s.sensors[0], cx));
            }
            Kind::TwoSensors => {
                c = c.child(label("Left sensor"));
                c = c.child(self.sensor_picker(id, 0, s.sensors[0], cx));
                c = c.child(label("Right sensor"));
                c = c.child(self.sensor_picker(id, 1, s.sensors[1], cx));
            }
            Kind::DigitalClock | Kind::FlipClock => {
                c = c.child(self.toggle_row(id, "24-hour clock", s.h24, |s| &mut s.h24, cx));
            }
            Kind::AnalogClock => {}
            _ => {}
        }
        if matches!(
            kind,
            Kind::DigitalClock | Kind::FlipClock | Kind::AnalogClock
        ) {
            let secs = s.seconds;
            c = c.child(row().justify_between().child("Show seconds").child(btn(
                format!("secs-{id}"),
                if secs { "On" } else { "Off" },
                secs,
                cx,
                move |s, _| {
                    if let Some(w) = s.layout.widget_mut(id) {
                        w.settings.seconds = !w.settings.seconds;
                    }
                    s.save();
                    s.sync_edge();
                },
            )));
        }
        if matches!(
            kind,
            Kind::Media | Kind::VolumeControl | Kind::VolumeFaders | Kind::Notifications
        ) {
            c = c.child(label(kind.info()));
        }
        c
    }

    fn toggle_row(
        &self,
        id: u64,
        name: &'static str,
        value: bool,
        field: fn(&mut widgets::Settings) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> Div {
        row().justify_between().child(name).child(btn(
            format!("tg-{id}-{name}"),
            if value { "On" } else { "Off" },
            value,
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

    fn sensor_picker(&self, id: u64, slot: usize, current: Sensor, cx: &mut Context<Self>) -> Div {
        let mut chips = div().flex().flex_wrap().gap_2();
        for sensor in SENSORS {
            chips = chips.child(btn(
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

    fn configure(&self, id: u64, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return div();
        };
        let (kind, size, slot) = (w.kind, w.size, w.slot);
        let mut sizes = row().gap_2();
        for s in SIZES {
            sizes = sizes.child(btn(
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
            ));
        }
        let header = row()
            .flex_none()
            .gap_2()
            .child(icons::kind(kind).el(22., rgb(YELLOW)))
            .child(div().flex_1().truncate().child(heading(kind.name())))
            .child(label(format!("Slot {}", slot + 1)))
            .child(sizes)
            .child(btn(
                ("delete", id),
                "Delete Widget",
                false,
                cx,
                move |s, _| {
                    s.layout.remove(id);
                    s.select(None);
                    s.save();
                    s.sync_edge();
                },
            ))
            .child(btn(("done", id), "Done", true, cx, |s, _| s.select(None)));
        let settings = self.settings(id, kind, cx);
        let settings = if kind == Kind::LaunchApp {
            settings
        } else {
            card().min_h_full().child(settings)
        };
        colx().flex_1().min_h_0().gap_2().child(header).child(
            div()
                .id(("settings", id))
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(settings),
        )
    }

    fn widgets(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let vw = f32::from(w.viewport_size().width);
        let vh = f32::from(w.viewport_size().height);
        let editing = self.sel.filter(|&id| self.widget(id).is_some());
        let available = vw - 260.;
        // Reserve space for the page toolbar, grid heading and three rows.
        let pw = available
            .min(((vh - 128.) * 0.405).min(470.) * render::EDGE.0 / render::EDGE.1)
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
        };
        // Page tabs
        let mut pages = row()
            .id("page-tabs")
            .min_w_0()
            .flex_1()
            .overflow_x_scroll()
            .gap_2();
        for i in 0..l.pages.len() {
            pages = pages.child(btn(
                ("wpage", i),
                format!("Page {}", i + 1),
                i == page,
                cx,
                move |s, _| {
                    s.wpage = i;
                    s.layout.active_page = i;
                    s.select(None);
                    s.save();
                    s.sync_edge();
                },
            ));
        }
        pages = pages.child(btn("addpage", "+ Add Page", false, cx, |s, _| {
            s.layout.pages.push(widgets::Page::default());
            s.wpage = s.layout.pages.len() - 1;
            s.layout.active_page = s.wpage;
            s.select(None);
            s.save();
            s.sync_edge();
        }));
        let header = row().flex_none().child(pages).when(l.pages.len() > 1, |d| {
            d.child(btn(
                "remove-page",
                format!("Remove Page {}", page + 1),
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

        // Screen preview with edit overlays. The canvas records the preview bounds
        // so drags can be translated into grid slots.
        let preview = self.preview.clone();
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(pw))
            .h(px(ph))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(0x000000))
            .child(render::screen(l, page, &c))
            .child(
                // Anchored explicitly so its bounds match the preview above it.
                canvas(move |b, _, _| preview.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );
        if let Some(p) = l.pages.get(page) {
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
                        .when(selected, |d| d.border_2().border_color(rgb(YELLOW)))
                        .when(dragging, |d| d.bg(rgba(0xebe81a1a)))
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
            // While dragging, highlight every slot the widget can move to.
            if let Some(id) = self.moving
                && let Some(w) = p.widgets.iter().find(|w| w.id == id)
            {
                let mut anchors: Vec<usize> = (0..widgets::SLOTS)
                    .map(|slot| widgets::Page::clamp_slot(slot, w.size))
                    .filter(|a| p.fits(*a, w.size, Some(id)))
                    .collect();
                anchors.sort_unstable();
                anchors.dedup();
                for anchor in anchors {
                    let (x, y, fw, fh) = render::rect(anchor, w.size, l.portrait);
                    let target = self.move_target == Some(anchor);
                    screen = screen.child(
                        div()
                            .absolute()
                            .left(relative(x))
                            .top(relative(y))
                            .w(relative(fw))
                            .h(relative(fh))
                            .when(target, |d| {
                                d.border_2().border_color(rgb(YELLOW)).bg(rgba(0xebe81a33))
                            })
                            .when(!target, |d| {
                                d.border_1()
                                    .border_color(rgba(0xebe81a88))
                                    .bg(rgba(0xebe81a14))
                            }),
                    );
                }
            }
            // While dragging a new widget from the catalog, highlight every
            // anchor it can land on, then mark what the target slot would
            // replace (drawn on top so the label stays readable).
            if let Some(kind) = self.placing {
                let size = kind.default_size();
                let mut anchors: Vec<usize> = (0..widgets::SLOTS)
                    .map(|slot| widgets::Page::clamp_slot(slot, size))
                    .collect();
                anchors.sort_unstable();
                anchors.dedup();
                for anchor in anchors {
                    let (x, y, fw, fh) = render::rect(anchor, size, l.portrait);
                    let target = self.place_target == Some(anchor);
                    screen = screen.child(
                        div()
                            .absolute()
                            .left(relative(x))
                            .top(relative(y))
                            .w(relative(fw))
                            .h(relative(fh))
                            .when(target, |d| {
                                d.border_2().border_color(rgb(YELLOW)).bg(rgba(0xebe81a26))
                            })
                            .when(!target, |d| {
                                d.border_1()
                                    .border_color(rgba(0xebe81a88))
                                    .bg(rgba(0xebe81a14))
                            }),
                    );
                }
                if let Some(target) = self.place_target
                    && let Some(want) = widgets::cells(target, size)
                {
                    for widget in &p.widgets {
                        let covered = widgets::cells(widget.slot, widget.size)
                            .unwrap_or_default()
                            .iter()
                            .any(|c| want.contains(c));
                        if !covered {
                            continue;
                        }
                        let (x, y, fw, fh) = render::rect(widget.slot, widget.size, l.portrait);
                        screen = screen.child(
                            div()
                                .absolute()
                                .left(relative(x))
                                .top(relative(y))
                                .w(relative(fw))
                                .h(relative(fh))
                                .border_2()
                                .border_color(rgb(0xff6b5b))
                                .bg(rgba(0x2a1412d9))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.))
                                        .bg(rgb(0xff6b5b))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0x1f1f1f))
                                        .child("Replace"),
                                ),
                        );
                    }
                }
            }
        }

        let hint = if self.moving.is_some() {
            "Drop on a highlighted slot to move."
        } else if self.placing.is_some() {
            "Drop on the preview to place it. Occupied slots are replaced."
        } else {
            "Drag a widget onto the preview, or click one to configure it."
        };
        let preview = colx()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .bg(rgb(FIELD))
                    .rounded_lg()
                    .child(screen),
            )
            .child(row().flex_none().justify_between().child(label(hint)).when(
                available > 540.,
                |d| {
                    d.child(label(if l.portrait {
                        "720 × 2560 · Portrait"
                    } else {
                        "2560 × 720 · Landscape"
                    }))
                },
            ));
        preview.child(if let Some(id) = editing {
            self.configure(id, cx)
        } else {
            self.catalog(vh < 710., cx)
        })
    }

    fn screen_setup(&self, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let mut mode = row().gap_2();
        for p in [false, true] {
            mode = mode.child(btn(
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
        let show = card()
            .child(
                row()
                    .justify_between()
                    .child(
                        colx()
                            .gap_1()
                            .child(heading("Show widgets on the Edge"))
                            .child(label(if l.show {
                                "The widget screen is running on the Xeneon Edge."
                            } else {
                                "Render your pages fullscreen on the Xeneon Edge."
                            })),
                    )
                    .child(btn(
                        "show",
                        if l.show { "On" } else { "Off" },
                        l.show,
                        cx,
                        |s, _| {
                            s.layout.show = !s.layout.show;
                            s.save();
                            s.sync_edge();
                            s.msg = if s.layout.show {
                                "Widget display started".into()
                            } else {
                                "Widget display stopped".into()
                            };
                        },
                    )),
            )
            .child(label(
                "Tip: point the desktop wallpaper on the Edge to black for the cleanest look.",
            ));

        let mut pages = colx().gap_2().child(heading("Pages"));
        for (i, pg) in l.pages.iter().enumerate() {
            pages = pages.child(
                row()
                    .justify_between()
                    .child(format!("Page {}", i + 1))
                    .child(label(format!("{} widget(s)", pg.widgets.len()))),
            );
        }
        pages =
            pages.child(
                row()
                    .gap_2()
                    .child(btn("addpage2", "+ Add Page", false, cx, |s, _| {
                        s.layout.pages.push(widgets::Page::default());
                        s.save();
                        s.sync_edge();
                    })),
            );

        let mut theme_rows = colx().gap_2();
        for (name, field, current) in [
            ("Device background", 0usize, l.theme.background),
            ("Widget background", 1, l.theme.widget),
            ("Widget accent", 2, l.theme.accent),
            ("Widget text", 3, l.theme.text),
        ] {
            let mut sw = row().gap_2();
            for color in PALETTE {
                sw = sw.child(swatch(
                    color,
                    current == color,
                    format!("sw-{field}-{color:06x}"),
                    cx,
                    move |s| s.set_theme(field, color),
                ));
            }
            theme_rows = theme_rows.child(row().child(div().w(px(150.)).child(name)).child(sw));
        }
        let transparency = row().gap_2().child(label("Widget transparency").flex_1());
        let transparency = transparency
            .child(btn("tr-dec", "−", false, cx, |s, _| {
                s.layout.theme.transparency = s.layout.theme.transparency.saturating_sub(10)
            }))
            .child(
                div()
                    .w(px(56.))
                    .text_center()
                    .child(format!("{}%", l.theme.transparency)),
            )
            .child(btn("tr-inc", "+", false, cx, |s, _| {
                s.layout.theme.transparency = (s.layout.theme.transparency + 10).min(100)
            }));
        let personalization = card()
            .child(heading("Screens Personalization"))
            .child(label("Device background"))
            .child(
                row()
                    .gap_2()
                    .child(self.field(
                        "wallpaper".into(),
                        Edit::Wallpaper,
                        &l.wallpaper,
                        "Image shown behind the widgets",
                        cx,
                    ))
                    .child(btn("wbrowse", "Browse…", false, cx, |s, _| {
                        s.browse(PickTarget::Wallpaper, "Choose a background image", false)
                    }))
                    .child(btn("wclear", "Clear", false, cx, |s, _| {
                        s.layout.wallpaper.clear();
                        s.save();
                        s.sync_edge();
                    })),
            )
            .child(theme_rows)
            .child(transparency)
            .child(
                row()
                    .justify_between()
                    .child(label("Restore the iCUE look"))
                    .child(btn("theme-reset", "Reset to Default", false, cx, |s, _| {
                        s.layout.theme = widgets::Theme::default();
                        s.layout.wallpaper.clear();
                        s.save();
                        s.sync_edge();
                    })),
            );

        colx()
            .gap_4()
            .child(
                card()
                    .child(heading("Display mode"))
                    .child(label(
                        "Match how the Edge is rotated in your desktop settings.",
                    ))
                    .child(mode),
            )
            .child(show)
            .child(card().child(pages))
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

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut nav = colx().gap_1();
        for (i, name) in TABS.into_iter().enumerate() {
            let active = self.tab == i;
            nav = nav.child(
                div()
                    .id(("tab", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .cursor_pointer()
                    .border_l_2()
                    .border_color(rgb(if active { YELLOW } else { SIDEBAR }))
                    .when(active, |d| d.bg(rgb(MAIN)).text_color(rgb(TEXT)))
                    .when(!active, |d| {
                        d.text_color(rgb(0xc8c8c8)).hover(|d| d.bg(rgb(0x1a1a1a)))
                    })
                    .text_sm()
                    .child(name)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.tab = i;
                        s.editing = None;
                        cx.notify();
                    })),
            );
        }
        let on = self.on == Some(true);
        colx()
            .gap_0()
            .flex_none()
            .w(px(220.))
            .h_full()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(0x0a0a0a))
            .child(
                row()
                    .gap_3()
                    .px_4()
                    .py_5()
                    .child(img(self.icon.clone()).size(px(34.)))
                    .child(
                        colx()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .child("XENEON EDGE"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child("Dashboard LCD"),
                            ),
                    ),
            )
            .child(nav)
            .child(div().flex_1().min_h_0())
            .child(
                colx()
                    .gap_2()
                    .p_4()
                    .child(
                        row()
                            .gap_2()
                            .child(div().size(px(9.)).rounded_full().bg(rgb(if on {
                                0x4dd07a
                            } else if self.on == Some(false) {
                                0xffaf85
                            } else {
                                MUTED
                            })))
                            .child(label(match self.on {
                                Some(true) => "Display on",
                                Some(false) => "Standby",
                                None => "Unknown",
                            })),
                    )
                    .child(
                        row()
                            .gap_2()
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
                    ),
            )
    }

    fn topbar(&self, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        row()
            .flex_none()
            .h(px(56.))
            .justify_between()
            .px_5()
            .bg(rgb(SIDEBAR))
            .border_b_1()
            .border_color(rgb(0x0a0a0a))
            .child(heading(TABS[self.tab.min(TABS.len() - 1)]))
            .child(row().gap_2().child(btn(
                "edge-toggle",
                if l.show {
                    "Widgets on Edge: On"
                } else {
                    "Widgets on Edge: Off"
                },
                l.show,
                cx,
                |s, _| {
                    s.layout.show = !s.layout.show;
                    s.save();
                    s.sync_edge();
                    s.msg = if s.layout.show {
                        "Widget display started".into()
                    } else {
                        "Widget display stopped".into()
                    };
                },
            )))
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.tab {
            0 => self.widgets(w, cx),
            1 => self.screen_setup(cx),
            2 => self.picture(cx),
            3 => self.picture(cx),
            _ => self.profiles(cx),
        };
        let body = div().id("body").flex_1().min_h_0().p_5();
        let body = if self.tab == 0 {
            body.flex().flex_col().child(content)
        } else {
            body.overflow_y_scroll().child(content)
        };
        div()
            .id("root")
            .flex()
            .size_full()
            .bg(rgb(MAIN))
            .text_color(rgb(TEXT))
            .text_sm()
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.topbar(cx))
                    .child(body)
                    .child(
                        row()
                            .flex_none()
                            .h(px(32.))
                            .justify_between()
                            .px_5()
                            .bg(rgb(SIDEBAR))
                            .child(label(self.msg.clone()).text_color(rgb(
                                if self.on.is_none() && !self.busy {
                                    0xffaf85
                                } else {
                                    MUTED
                                },
                            )))
                            .child(label(if self.tray.is_some() {
                                "DDC/CI  ·  Tray active"
                            } else {
                                "DDC/CI"
                            })),
                    ),
            )
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                if s.editing.is_none() {
                    return;
                }
                let k = &e.keystroke;
                if k.modifiers.control || k.modifiers.platform || k.modifiers.alt {
                    return;
                }
                match k.key.as_str() {
                    "backspace" => {
                        s.edit_backspace();
                        cx.notify();
                        return;
                    }
                    "escape" | "enter" => {
                        s.editing = None;
                        s.edit_pending = false;
                        s.edit_at = None;
                        s.save();
                        s.sync_edge();
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
                if let Some(t) = &k.key_char
                    && !t.is_empty()
                    && t.chars().all(|c| !c.is_control())
                {
                    s.edit_push(t);
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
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
                        cx.notify()
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    s.release(e.position.x, cx);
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
