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
fn glyph_tile(kind: Kind, big: bool) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(rgb(SIDEBAR))
        .size(px(if big { 46. } else { 38. }))
        .child(icons::kind(kind).el(if big { 26. } else { 20. }, rgb(YELLOW)))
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

    /// Height of one Create Widget entry.
    const CATALOG_ROW: f32 = 68.;
    /// Gap between Create Widget entries.
    const CATALOG_GAP: f32 = 8.;

    /// Entries that fit in a measured list height.
    fn catalog_per_page(list_h: f32) -> usize {
        let pitch = Self::CATALOG_ROW + Self::CATALOG_GAP;
        let rows = ((list_h + Self::CATALOG_GAP) / pitch).floor() as usize;
        rows.clamp(1, widgets::CATALOG.len())
    }

    fn catalog(&self, capacity: usize, cx: &mut Context<Self>) -> Div {
        let total = widgets::CATALOG.len();
        let capacity = capacity.max(1);
        // Balance the pages: spread the widgets evenly over the pages the
        // capacity needs, so the last page is not a sparse leftover and every
        // page fills the list box the same way.
        let pages = total.div_ceil(capacity);
        let per_page = total.div_ceil(pages);
        let page = self.cat_page.min(pages.saturating_sub(1));
        let count = per_page.min(total - page * per_page);
        // On a full page, spread the leftover pixels between rows so the list
        // fills its box evenly instead of leaving a gap above the pager.
        let mut rows = if count == per_page && count > 1 {
            div().h_full().flex().flex_col().justify_between()
        } else {
            div().flex().flex_col().gap_2()
        };
        for kind in widgets::CATALOG
            .iter()
            .skip(page * per_page)
            .take(per_page)
            .copied()
        {
            rows = rows.child(
                div()
                    .id(format!("cat-{}", kind as usize))
                    .h(px(Self::CATALOG_ROW))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(HI)))
                    .child(glyph_tile(kind, false))
                    .child(
                        colx()
                            .gap_0p5()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(kind.name()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .truncate()
                                    .child(kind.info()),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.select(None);
                        s.adding = Some(kind);
                        cx.notify();
                    })),
            );
        }
        // The rows live in a fixed-height box: it takes whatever space the card
        // has left, clips anything extra, and reports its height so the next
        // frame shows exactly as many rows as fit.
        let cat_h = self.cat_h.clone();
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            // Measuring canvas first so it sits behind the rows and never
            // intercepts their clicks.
            .child(
                canvas(
                    move |b, _, _| cat_h.set(f32::from(b.size.height)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(rows);
        let mut body = colx()
            .gap_2()
            .h_full()
            .min_h_0()
            .child(heading("Create Widget"))
            .child(label(
                "Choose a widget type, then place it on the Edge screen.",
            ))
            .child(list);
        if pages > 1 {
            body = body.child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(btn("cat-prev", "‹ Prev", false, cx, move |s, _| {
                        s.cat_page = s.cat_page.saturating_sub(1);
                    }))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{}–{} of {}  ·  Page {} of {}",
                        page * per_page + 1,
                        ((page + 1) * per_page).min(total),
                        total,
                        page + 1,
                        pages
                    )))
                    .child(btn("cat-next", "Next ›", false, cx, move |s, _| {
                        s.cat_page = (s.cat_page + 1).min(pages - 1);
                    })),
            );
        }
        card().h_full().min_h_0().child(body)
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
                c = c.child(label("Apps"));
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
                c = c.child(self.field(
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
                if count > 0 {
                    c = c.child(
                        div()
                            .id(format!("applist-{id}"))
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .child(list),
                    );
                }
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

    fn configure(&self, id: u64, per_page: usize, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.widget(id) else {
            return self.catalog(per_page, cx);
        };
        let (kind, size, slot) = (w.kind, w.size, w.slot);
        let mut body = colx().gap_4().child(
            row()
                .justify_between()
                .child(
                    row()
                        .gap_3()
                        .child(glyph_tile(kind, true))
                        .child(heading(kind.name())),
                )
                .child(btn(("done", id), "Done", false, cx, |s, _| s.select(None))),
        );
        body = body.child(self.settings(id, kind, cx));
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
        body = body
            .child(colx().gap_1().child(label("Size")).child(sizes))
            .child(
                row()
                    .justify_between()
                    .child(label(format!("Anchor slot {}", slot + 1)))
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
                    )),
            );
        card().child(body)
    }

    fn adding_panel(&self, kind: Kind, cx: &mut Context<Self>) -> Div {
        let page = self.layout.pages.get(self.wpage);
        let fits = page.is_some_and(|p| p.fits_for(kind));
        let body = colx()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap_3()
                            .child(glyph_tile(kind, true))
                            .child(heading(kind.name())),
                    )
                    .child(btn("cancel-add", "Cancel", false, cx, |s, _| {
                        s.adding = None
                    })),
            )
            .child(label(kind.info()))
            .child(label(format!(
                "Default size: {}. {}",
                kind.default_size().name(),
                if fits {
                    "Click a highlighted slot on the screen to place it."
                } else {
                    "There is no free spot for this size. Resize or remove a widget, or add a page."
                }
            )));
        card().child(body)
    }

    fn side(&self, per_page: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let catalog = self.adding.is_none() && self.sel.is_none();
        let inner = if let Some(kind) = self.adding {
            self.adding_panel(kind, cx)
        } else if let Some(id) = self.sel {
            self.configure(id, per_page, cx)
        } else {
            self.catalog(per_page, cx)
        };
        div()
            .id("side")
            .flex_none()
            .w(px(400.))
            .h_full()
            .min_h_0()
            .when(!catalog, |d| d.overflow_y_scroll())
            .child(inner)
    }

    fn widgets(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = &self.layout;
        let vw = f32::from(w.viewport_size().width);
        let pw = (vw - 220. - 400. - 120.).clamp(240., 1200.);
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
        let mut pages = row().gap_2();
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
        let header = row().justify_between().child(pages).child(label(format!(
            "{} × {} · {} · {} page{}",
            render::EDGE.0 as u32,
            render::EDGE.1 as u32,
            if l.portrait { "Portrait" } else { "Landscape" },
            l.pages.len(),
            if l.pages.len() == 1 { "" } else { "s" }
        )));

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
        if let Some(kind) = self.adding {
            for slot in 0..widgets::SLOTS {
                let fits = l
                    .pages
                    .get(page)
                    .is_some_and(|p| p.fits(slot, kind.default_size(), None));
                if !fits {
                    continue;
                }
                let (x, y, fw, fh) = render::rect(slot, kind.default_size(), l.portrait);
                screen = screen.child(
                    div()
                        .id(("addslot", slot))
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .w(relative(fw))
                        .h(relative(fh))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgba(0xebe81a26))
                        .border_2()
                        .border_color(rgb(YELLOW))
                        .cursor_pointer()
                        .text_2xl()
                        .text_color(rgb(YELLOW))
                        .child("+")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(kind) = s.adding
                                && let Some(id) = s.layout.add(page, slot, kind)
                            {
                                s.sel = Some(id);
                                s.adding = None;
                                s.save();
                                s.sync_edge();
                            }
                            cx.notify();
                        })),
                );
            }
        } else if let Some(p) = l.pages.get(page) {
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
                                s.select(Some(wid));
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
        }

        let mut left = colx().gap_3().child(header).child(screen);
        {
            let mut remove = row().gap_2();
            for (i, pg) in l.pages.iter().enumerate() {
                remove = remove.child(btn(
                    ("delpage", i),
                    format!("Remove Page {} ({})", i + 1, pg.widgets.len()),
                    false,
                    cx,
                    move |s, _| {
                        if s.layout.pages.len() <= 1 {
                            s.msg = "Keep at least one page".into();
                        } else {
                            s.layout.pages.remove(i);
                            let last = s.layout.pages.len() - 1;
                            s.wpage = s.wpage.min(last);
                            s.layout.active_page = s.layout.active_page.min(last);
                            s.select(None);
                            s.save();
                            s.sync_edge();
                        }
                    },
                ));
            }
            left = left.child(remove);
        }
        left = left.child(if self.moving.is_some() {
            label("Drop the widget on a highlighted slot to move it.")
        } else if l.show {
            label("Click a widget to configure it, or drag it to another slot.")
        } else {
            row()
                .justify_between()
                .child(label("The widget screen is off."))
                .child(btn("show-on", "Show on Edge", true, cx, |s, _| {
                    s.layout.show = true;
                    s.save();
                    s.sync_edge();
                    s.msg = "Widget display started".into();
                }))
        });

        // The Create Widget list sizes itself from its measured height on the
        // following frame; until then estimate from the window height.
        let measured = self.cat_h.get();
        let est = (f32::from(w.viewport_size().height) - 232.).max(Self::CATALOG_ROW);
        let per_page = Self::catalog_per_page(if measured > 0. { measured } else { est });
        div()
            .flex()
            .gap_5()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id("widgets-left")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(left),
            )
            .child(self.side(per_page, cx))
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
        // Widgets manages its own scrolling columns so the Create Widget list
        // always fits the window; other tabs scroll as one page.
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
                    if s.moving.is_some() {
                        s.move_target = s.preview_slot(e.position);
                        s.drop_widget();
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
                }),
            )
    }
}
