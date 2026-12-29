//! Widget rendering shared by the editor preview and the Edge display surface.
use crate::{
    ai_usage, feeds, ha,
    icons::{self, Icon},
    live::Live,
    widgets::{
        COLS, DECK_DEFAULT_COLOR, DeckAction, DeckKey, Kind, Layout, MediaControl, ROWS, Sensor,
        Size, Theme, Widget,
    },
};
use chrono::{DateTime, Local, Timelike};
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

/// Physical canvas of the XENEON EDGE in landscape.
pub const EDGE: (f32, f32) = (2560., 720.);
/// Gap around each widget, in Edge pixels (iCUE insets widgets ~10 px from the grid).
pub const GAP: f32 = 10.;

pub struct Ctx<'a> {
    pub live: &'a Live,
    pub theme: Theme,
    /// Rendered pixels per Edge pixel.
    pub scale: f32,
    /// Whether controls inside widgets respond to clicks (false in the editor preview).
    pub interactive: bool,
    pub now: DateTime<Local>,
    /// Shared state for optimistic updates, when the live Edge screen renders.
    pub state: Option<crate::State>,
    /// Shared Edge layout so Stream Deck page keys can switch pages directly.
    pub layout: Option<Arc<Mutex<Layout>>>,
}
impl Ctx<'_> {
    fn px(&self, v: f32) -> Pixels {
        px(v * self.scale)
    }
    fn font(&self, v: f32) -> Pixels {
        if self.interactive {
            self.px(v)
        } else {
            px((v * self.scale).round().max(10.))
        }
    }
    fn fg(&self) -> Rgba {
        rgb(self.theme.text)
    }
    fn dim(&self) -> Rgba {
        rgba((self.theme.text << 8) | 0x99)
    }
    fn accent(&self) -> Rgba {
        rgb(self.theme.accent)
    }
    fn faint(&self) -> Rgba {
        rgba((self.theme.text << 8) | 0x1c)
    }
}

/// Fractional rectangle (x, y, w, h) for a widget footprint.
pub fn rect(slot: usize, size: Size, portrait: bool) -> (f32, f32, f32, f32) {
    let col = (slot / ROWS) as f32;
    let row = (slot % ROWS) as f32;
    let (w, h) = size.cells();
    if portrait {
        (
            row / ROWS as f32,
            col / COLS as f32,
            h as f32 / ROWS as f32,
            w as f32 / COLS as f32,
        )
    } else {
        (
            col / COLS as f32,
            row / ROWS as f32,
            w as f32 / COLS as f32,
            h as f32 / ROWS as f32,
        )
    }
}
pub fn screen_size(portrait: bool) -> (f32, f32) {
    if portrait { (EDGE.1, EDGE.0) } else { EDGE }
}
/// Absolutely positioned slot container with iCUE's inset.
pub fn place(slot: usize, size: Size, portrait: bool, scale: f32, inset: f32) -> Div {
    let (x, y, w, h) = rect(slot, size, portrait);
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .w(relative(w))
        .h(relative(h))
        .p(px(inset * scale))
}

fn fmt_time(c: &Ctx, h24: bool, seconds: bool) -> (String, &'static str) {
    let n = c.now;
    let (h, suffix) = if h24 {
        (n.hour(), "")
    } else {
        let (pm, h) = n.hour12();
        (h, if pm { "PM" } else { "AM" })
    };
    let mut t = if h24 {
        format!("{:02}:{:02}", h, n.minute())
    } else {
        format!("{}:{:02}", h, n.minute())
    };
    if seconds {
        t += &format!(":{:02}", n.second());
    }
    (t, suffix)
}

fn button(c: &Ctx, id: String, icon: Icon, size: f32, f: impl Fn() + 'static) -> AnyElement {
    let el = div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .size(c.px(size))
        .rounded_full()
        .bg(c.faint())
        .child(icon.el(size * 0.5, c.fg()));
    if c.interactive {
        el.cursor_pointer()
            .hover(|d| d.bg(rgba(0xffffff33)))
            .on_click(move |_, window, _| {
                f();
                // Redraw now rather than waiting for the next poll tick, so a tap
                // is reflected in the same frame.
                window.refresh();
            })
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

fn title(c: &Ctx, t: impl Into<SharedString>) -> Div {
    div()
        .text_size(c.font(22.))
        .text_color(c.dim())
        .font_weight(FontWeight::MEDIUM)
        .truncate()
        .child(t.into())
}

fn empty(c: &Ctx, kind: Kind, hint: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(c.px(10.))
        .child(icons::kind(kind).el(64. * c.scale, c.accent()))
        .child(
            div()
                .text_size(c.font(26.))
                .text_color(c.fg())
                .child(kind.name()),
        )
        .child(div().text_size(c.font(20.)).text_color(c.dim()).child(hint))
}

fn image(path: PathBuf, fill: bool) -> Img {
    img(path).size_full().object_fit(if fill {
        ObjectFit::Cover
    } else {
        ObjectFit::Contain
    })
}

/// Render one widget's face at the given tile size (Edge pixels).
pub fn widget(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let t = &c.theme;
    let alpha = ((100 - t.transparency.min(100) as u32) * 255 / 100).min(255);
    let radius = if w.kind.full_bleed() { 0. } else { 18. };
    let frame = div()
        .size_full()
        .rounded(c.px(radius))
        .overflow_hidden()
        .bg(rgba((t.widget << 8) | alpha))
        .text_color(c.fg());
    let pad = c.px(24.);
    let s = &w.settings;
    let body: AnyElement = match w.kind {
        Kind::DigitalClock => {
            let (time, suffix) = fmt_time(c, s.h24, s.seconds);
            let chars = time.len() as f32 + if suffix.is_empty() { 0. } else { 1.5 };
            let big = (tile.1 * 0.42).min(tile.0 / (chars * 0.62));
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(c.px(8.))
                        .child(
                            div()
                                .text_size(c.font(big))
                                .font_weight(FontWeight::BOLD)
                                .line_height(relative(1.))
                                .child(time),
                        )
                        .child(
                            div()
                                .text_size(c.font(big * 0.3))
                                .text_color(c.accent())
                                .child(suffix),
                        ),
                )
                .child(
                    div()
                        .mt(c.px(big * 0.12))
                        .text_size(c.font((big * 0.2).max(20.)))
                        .text_color(c.dim())
                        .child(c.now.format("%A, %B %-d").to_string()),
                )
                .into_any_element()
        }
        Kind::FlipClock => {
            let (time, _) = fmt_time(c, s.h24, s.seconds);
            let digits = time.chars().filter(|ch| ch.is_ascii_digit()).count() as f32;
            let colons = time.len() as f32 - digits;
            let cell = (tile.1 * 0.55).min(tile.0 * 0.9 / (digits * 0.72 + colons * 0.3));
            let mut row = div().flex().items_center().gap(c.px(cell * 0.06));
            for ch in time.chars() {
                row = row.child(if ch == ':' {
                    div()
                        .text_size(c.font(cell * 0.6))
                        .text_color(c.accent())
                        .child(":")
                } else {
                    div()
                        .relative()
                        .w(c.px(cell * 0.66))
                        .h(c.px(cell))
                        .rounded(c.px(cell * 0.1))
                        .bg(c.faint())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(c.font(cell * 0.78))
                        .font_weight(FontWeight::BOLD)
                        .child(ch.to_string())
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(relative(0.5))
                                .h(c.px(3.))
                                .bg(rgba((t.widget << 8) | 0xff)),
                        )
                });
            }
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(c.px(12.))
                .child(row)
                .child(
                    div()
                        .text_size(c.font((cell * 0.16).max(18.)))
                        .text_color(c.dim())
                        .child(c.now.format("%a %-d %b").to_string().to_uppercase()),
                )
                .into_any_element()
        }
        Kind::AnalogClock => {
            let now = c.now;
            let (accent, fg, dim) = (c.accent(), c.fg(), c.dim());
            let sec = s.seconds;
            div()
                .size_full()
                .p(pad)
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, win, _| {
                            let r = b.size.width.min(b.size.height) / 2.;
                            let ctr = b.center();
                            let unit = r / 100.;
                            let at = |deg: f32, len: f32| {
                                let a = (deg - 90.).to_radians();
                                point(ctr.x + r * len * a.cos(), ctr.y + r * len * a.sin())
                            };
                            for i in 0..60 {
                                let major = i % 5 == 0;
                                let mut p =
                                    PathBuilder::stroke(unit * if major { 3.5 } else { 1.2 });
                                p.move_to(at(i as f32 * 6., if major { 0.84 } else { 0.9 }));
                                p.line_to(at(i as f32 * 6., 0.97));
                                if let Ok(p) = p.build() {
                                    win.paint_path(p, if major { fg } else { dim });
                                }
                            }
                            let hand =
                                |deg: f32, len: f32, width: f32, color: Rgba, win: &mut Window| {
                                    let mut p = PathBuilder::stroke(unit * width);
                                    p.move_to(at(deg + 180., 0.12));
                                    p.line_to(at(deg, len));
                                    if let Ok(p) = p.build() {
                                        win.paint_path(p, color);
                                    }
                                };
                            let m = now.minute() as f32 + now.second() as f32 / 60.;
                            let h = (now.hour() % 12) as f32 + m / 60.;
                            hand(h * 30., 0.5, 7., fg, win);
                            hand(m * 6., 0.75, 4.5, fg, win);
                            if sec {
                                hand(now.second() as f32 * 6., 0.85, 1.8, accent, win);
                            }
                            let mut dot = PathBuilder::fill();
                            let d = unit * 5.;
                            dot.move_to(point(ctr.x + d, ctr.y));
                            dot.arc_to(point(d, d), px(0.), false, true, point(ctr.x - d, ctr.y));
                            dot.arc_to(point(d, d), px(0.), false, true, point(ctr.x + d, ctr.y));
                            if let Ok(p) = dot.build() {
                                win.paint_path(p, accent);
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        }
        Kind::SensorChart => {
            let sensor = s.sensors[0];
            let hist = c.live.history[sensor.index()].clone();
            let max = hist.iter().copied().fold(sensor.max(), f32::max);
            let accent = c.accent();
            div()
                .size_full()
                .p(pad)
                .flex()
                .flex_col()
                .gap(c.px(6.))
                .child(title(c, sensor.name()))
                .child(value(c, sensor, (tile.1 * 0.22).clamp(36., 110.)))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, win, _| {
                            if hist.len() < 2 {
                                return;
                            }
                            let n = crate::live::HISTORY as f32 - 1.;
                            let pts: Vec<_> = hist
                                .iter()
                                .enumerate()
                                .map(|(i, v)| {
                                    let off = (crate::live::HISTORY - hist.len()) as f32;
                                    point(
                                        b.origin.x + b.size.width * ((i as f32 + off) / n),
                                        b.origin.y + b.size.height * (1. - (v / max).clamp(0., 1.)),
                                    )
                                })
                                .collect();
                            let mut area = PathBuilder::fill();
                            area.move_to(point(pts[0].x, b.bottom()));
                            for p in &pts {
                                area.line_to(*p);
                            }
                            area.line_to(point(pts[pts.len() - 1].x, b.bottom()));
                            area.close();
                            if let Ok(p) = area.build() {
                                win.paint_path(p, Rgba { a: 0.22, ..accent });
                            }
                            let mut line = PathBuilder::stroke(px(2.));
                            line.move_to(pts[0]);
                            for p in &pts[1..] {
                                line.line_to(*p);
                            }
                            if let Ok(p) = line.build() {
                                win.paint_path(p, accent);
                            }
                        },
                    )
                    .flex_1()
                    .w_full(),
                )
                .into_any_element()
        }
        Kind::TwoSensors => {
            let mut row = div().size_full().p(pad).flex().gap(pad);
            for (i, sensor) in s.sensors.into_iter().enumerate() {
                let v = c.live.value(sensor);
                let ratio = v.map(|v| (v / sensor.max()).clamp(0., 1.)).unwrap_or(0.);
                let color = if i == 0 { c.accent() } else { rgb(0x37b6ff) };
                let track = c.faint();
                let ring = (tile.1 - 48.).min(tile.0 / 2. - 48.).max(40.);
                row = row.child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .relative()
                                .size(c.px(ring))
                                .child(
                                    canvas(
                                        |_, _, _| (),
                                        move |b, _, win, _| {
                                            gauge(b, 1., track, win);
                                            if ratio > 0.002 {
                                                gauge(b, ratio, color, win);
                                            }
                                        },
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .size_full()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .text_size(c.font(ring * 0.22))
                                                .font_weight(FontWeight::BOLD)
                                                .child(
                                                    v.map(|v| format!("{v:.0}"))
                                                        .unwrap_or("—".into()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(c.font(ring * 0.09))
                                                .text_color(c.dim())
                                                .child(format!(
                                                    "{} {}",
                                                    sensor.name(),
                                                    sensor.unit()
                                                )),
                                        ),
                                ),
                        ),
                );
            }
            row.into_any_element()
        }
        Kind::Media => media(w, c, tile),
        Kind::VolumeControl => volume(w, c, tile),
        Kind::VolumeFaders => vfaders(w, c, tile),
        Kind::StreamDeck => stream_deck(w, c, tile),
        Kind::HomeAssistant => home_assistant(w, c, tile),
        Kind::Standby => standby(w, c, tile),
        Kind::AiUsage => ai_usage_widget(w, c, tile),
        Kind::LaunchApp => {
            if s.apps.is_empty() {
                empty(c, w.kind, "Add apps in the widget settings").into_any_element()
            } else {
                let icon = (tile.1 * 0.36).clamp(48., 128.);
                let mut grid = div()
                    .size_full()
                    .p(pad)
                    .flex()
                    .flex_wrap()
                    .content_center()
                    .justify_center()
                    .gap(c.px(18.));
                for (i, app) in s.apps.iter().enumerate() {
                    let id = app.id.clone();
                    let face = div()
                        .id(SharedString::from(format!("app-{}-{i}", w.id)))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(c.px(8.))
                        .w(c.px(icon * 1.5))
                        .p(c.px(8.))
                        .rounded(c.px(14.))
                        .child(match app.icon.as_deref().and_then(feeds::icon) {
                            Some(p) => img(p).size(c.px(icon)).into_any_element(),
                            None => div()
                                .size(c.px(icon))
                                .rounded(c.px(icon * 0.2))
                                .bg(c.faint())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(c.font(icon * 0.5))
                                .child(app.name.chars().next().unwrap_or('?').to_string())
                                .into_any_element(),
                        })
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .truncate()
                                .text_size(c.font(20.))
                                .child(app.name.clone()),
                        );
                    grid = grid.child(if c.interactive {
                        face.cursor_pointer()
                            .hover(|d| d.bg(rgba(0xffffff1a)))
                            .on_click(move |_, _, _| feeds::launch(&id))
                            .into_any_element()
                    } else {
                        face.into_any_element()
                    });
                }
                grid.into_any_element()
            }
        }
        Kind::ImageVideo => {
            if s.path.is_empty() {
                empty(c, w.kind, "Choose an image in Select Content").into_any_element()
            } else {
                image(PathBuf::from(&s.path), s.fill).into_any_element()
            }
        }
        Kind::Gallery => {
            let files = feeds::gallery(&s.path);
            if files.is_empty() {
                empty(c, w.kind, "Choose a folder of images").into_any_element()
            } else {
                let i = (c.now.timestamp() as u64 / s.delay.max(1) as u64) as usize % files.len();
                image(files[i].clone(), s.fill).into_any_element()
            }
        }
        Kind::IFrame | Kind::YouTube => web(w, c),
        Kind::TwitchChat => {
            let (lines, status) = feeds::chat(&s.channel);
            let size = 22.;
            let fit = ((tile.1 - 90.) / (size * 1.45)).max(1.) as usize;
            let mut list = div()
                .flex_1()
                .flex()
                .flex_col()
                .justify_end()
                .gap(c.px(4.))
                .overflow_hidden();
            for l in lines.iter().skip(lines.len().saturating_sub(fit)) {
                list = list.child(
                    div()
                        .text_size(c.font(size))
                        .line_height(relative(1.35))
                        .child(
                            div()
                                .flex()
                                .gap(c.px(8.))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(l.color))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format!("{}:", l.name)),
                                )
                                .child(div().min_w_0().child(l.text.clone())),
                        ),
                );
            }
            div()
                .size_full()
                .p(pad)
                .flex()
                .flex_col()
                .gap(c.px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(c.px(10.))
                        .child(div().size(c.px(12.)).rounded_full().bg(rgb(0x9147ff)))
                        .child(title(c, status)),
                )
                .child(list)
                .into_any_element()
        }
        Kind::Notifications => {
            let notes = feeds::notifications();
            let fit = ((tile.1 - 80.) / 96.).max(1.) as usize;
            let mut list = div().flex().flex_col().gap(c.px(12.));
            if notes.is_empty() {
                list = list.child(
                    div()
                        .text_size(c.font(22.))
                        .text_color(c.dim())
                        .child("No notifications yet"),
                );
            }
            for n in notes.iter().take(fit) {
                list = list.child(
                    div()
                        .p(c.px(14.))
                        .rounded(c.px(12.))
                        .bg(c.faint())
                        .flex()
                        .flex_col()
                        .gap(c.px(4.))
                        .child(
                            div()
                                .text_size(c.font(17.))
                                .text_color(c.accent())
                                .truncate()
                                .child(n.app.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_size(c.font(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(n.summary.clone()),
                        )
                        .child(
                            div()
                                .text_size(c.font(19.))
                                .text_color(c.dim())
                                .truncate()
                                .child(n.body.clone()),
                        ),
                );
            }
            div()
                .size_full()
                .p(pad)
                .flex()
                .flex_col()
                .gap(c.px(12.))
                .child(title(c, "Notifications"))
                .child(list)
                .into_any_element()
        }
    };
    frame.child(body).into_any_element()
}

fn value(c: &Ctx, sensor: Sensor, size: f32) -> Div {
    div()
        .flex()
        .items_end()
        .gap(c.px(6.))
        .child(
            div()
                .text_size(c.font(size))
                .font_weight(FontWeight::BOLD)
                .line_height(relative(1.))
                .child(
                    c.live
                        .value(sensor)
                        .map(|v| format!("{v:.0}"))
                        .unwrap_or("—".into()),
                ),
        )
        .child(
            div()
                .text_size(c.font(size * 0.38))
                .text_color(c.accent())
                .child(sensor.unit()),
        )
}

/// 270° gauge arc starting at the bottom-left.
fn gauge(b: Bounds<Pixels>, ratio: f32, color: Rgba, win: &mut Window) {
    let r = b.size.width.min(b.size.height) / 2. * 0.88;
    let width = r * 0.14;
    let ctr = b.center();
    let at = |deg: f32| {
        let a = deg.to_radians();
        point(ctr.x + r * a.cos(), ctr.y + r * a.sin())
    };
    let sweep = 270. * ratio;
    let mut p = PathBuilder::stroke(width);
    p.move_to(at(135.));
    // Split long sweeps so each arc segment stays unambiguous.
    let mid = 135. + sweep / 2.;
    p.arc_to(point(r, r), px(0.), false, true, at(mid));
    p.arc_to(point(r, r), px(0.), false, true, at(135. + sweep));
    if let Ok(p) = p.build() {
        win.paint_path(p, color);
    }
}

fn media(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let m = &c.live.media;
    let has_media = !m.player.is_empty();
    let tall = tile.1 > tile.0 * 0.6;
    // Every text block sets an explicit compact line height, so the whole
    // stack can be measured up front: the artwork takes whatever height is
    // left and the transport controls always stay inside the tile.
    let pad = 24.;
    let gap = 28.;
    let info_gap = 10.;
    let bar_h = 6.;
    let line = 1.18;
    let (f_title, f_artist, f_time) = (34., 24., 18.);
    let ctl = if tall {
        (tile.1 * 0.16).clamp(44., 76.)
    } else {
        (tile.1 * 0.2).clamp(52., 96.)
    };
    let info_h =
        f_title * line + f_artist * line + bar_h + f_time * line + ctl + info_gap * 4.;
    let art_size = if tall {
        let room = tile.1 - 2. * pad - gap - info_h;
        room.min(tile.0 - 2. * pad).clamp(48., (tile.1 * 0.55).max(48.))
    } else {
        (tile.1 - 2. * pad).min(tile.0 - 2. * pad - gap)
    };
    let art = div()
        .flex_none()
        .size(c.px(art_size))
        .rounded(c.px(14.))
        .overflow_hidden()
        .bg(c.faint())
        .flex()
        .items_center()
        .justify_center()
        .text_size(c.font(art_size * 0.35))
        .text_color(c.dim())
        .child(match m.art.clone() {
            Some(p) => image(p, true).into_any_element(),
            None => Icon::Music.el(art_size * 0.35, c.dim()).into_any_element(),
        });
    let progress = if m.length > 0. {
        (m.position / m.length).clamp(0., 1.)
    } else {
        0.
    };
    let mmss = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
    let (p1, p2, p3) = (m.player.clone(), m.player.clone(), m.player.clone());
    let now_title = if has_media {
        m.title.clone()
    } else {
        "No active media".to_string()
    };
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .gap(c.px(info_gap))
        .child(
            div()
                .text_size(c.font(f_title))
                .line_height(relative(line))
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(now_title),
        )
        .child(
            div()
                .text_size(c.font(f_artist))
                .line_height(relative(line))
                .text_color(c.dim())
                .truncate()
                .child(if m.album.is_empty() {
                    m.artist.clone()
                } else {
                    format!("{} — {}", m.artist, m.album)
                }),
        )
        .child(
            div()
                .w_full()
                .h(c.px(bar_h))
                .rounded_full()
                .bg(c.faint())
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(c.accent())
                        .w(relative(progress)),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(c.font(f_time))
                .line_height(relative(line))
                .text_color(c.dim())
                .child(mmss(m.position))
                .child(mmss(m.length)),
        )
        .child(
            div()
                .flex_none()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(c.px(24.))
                .child(button(
                    c,
                    format!("prev-{}", w.id),
                    Icon::Prev,
                    ctl * 0.8,
                    move || crate::live::media(p1.clone(), "Previous"),
                ))
                .child(button(
                    c,
                    format!("play-{}", w.id),
                    if m.playing { Icon::Pause } else { Icon::Play },
                    ctl,
                    {
                        let state = c.state.clone();
                        move || {
                            if let Some(state) = &state {
                                crate::toggle_play_optimistic(state, &p2);
                            }
                            crate::live::media(p2.clone(), "PlayPause");
                        }
                    },
                ))
                .child(button(
                    c,
                    format!("next-{}", w.id),
                    Icon::Next,
                    ctl * 0.8,
                    move || crate::live::media(p3.clone(), "Next"),
                )),
        );
    let body = div()
        .size_full()
        .p(c.px(pad))
        .flex()
        .gap(c.px(gap));
    if tall {
        body.flex_col()
            .items_center()
            .child(art)
            .child(info)
            .into_any_element()
    } else {
        body.items_center()
            .child(art)
            .child(info)
            .into_any_element()
    }
}

fn volume(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let l = c.live;
    let rows = ((tile.1 - 90.) / 78.).max(1.) as usize;
    let mut list = div()
        .flex()
        .flex_col()
        .gap(c.px(14.))
        .child(title(c, "Volume Control"));
    let entries = std::iter::once((None, "Output".to_string(), String::new(), l.volume, l.muted))
        .chain(l.apps.iter().map(|a| {
            (
                Some(a.index),
                a.name.clone(),
                a.icon.clone(),
                a.volume,
                a.muted,
            )
        }))
        .take(rows);
    for (n, (app, name, icon, vol, muted)) in entries.enumerate() {
        let mut bar = div().flex_1().flex().gap(c.px(4.)).h(c.px(28.));
        for seg in 0..10u32 {
            let lit = !muted && vol >= seg * 10 + 5;
            let el = div()
                .id(SharedString::from(format!("vol-{}-{n}-{seg}", w.id)))
                .flex_1()
                .h_full()
                .rounded(c.px(4.))
                .bg(if lit { c.accent() } else { c.faint() });
            bar = bar.child(if c.interactive {
                let state = c.state.clone();
                el.cursor_pointer()
                    .on_click(move |_, window, _| {
                        let percent = (seg + 1) * 10;
                        if let Some(state) = &state {
                            crate::set_volume_optimistic(state, app, percent);
                        }
                        crate::live::set_volume(app, percent);
                        window.refresh();
                    })
                    .into_any_element()
            } else {
                el.into_any_element()
            });
        }
        let icon_el = match feeds::icon(&icon) {
            Some(p) => img(p).size(c.px(36.)).into_any_element(),
            None => (if app.is_none() {
                Icon::Volume
            } else {
                Icon::Music
            })
            .el(30., if muted { c.dim() } else { c.fg() })
            .into_any_element(),
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(c.px(14.))
                .child(icon_el)
                .child(
                    div()
                        .w(c.px(170.))
                        .truncate()
                        .text_size(c.font(22.))
                        .child(name),
                )
                .child(bar)
                .child(
                    div()
                        .w(c.px(64.))
                        .text_right()
                        .text_size(c.font(20.))
                        .text_color(c.dim())
                        .child(if muted {
                            "Muted".into()
                        } else {
                            format!("{vol}%")
                        }),
                )
                .child(button(
                    c,
                    format!("mute-{}-{n}", w.id),
                    if muted {
                        Icon::VolumeMute
                    } else {
                        Icon::Volume
                    },
                    44.,
                    {
                        let state = c.state.clone();
                        move || {
                            if let Some(state) = &state {
                                crate::toggle_mute_optimistic(state, app);
                            }
                            crate::live::toggle_mute(app);
                        }
                    },
                )),
        );
    }
    div()
        .size_full()
        .p(c.px(24.))
        .child(list)
        .into_any_element()
}

/// Highest volume a fader reaches, in percent.
pub const FADER_MAX: f32 = 100.;

/// Volume percentage at pointer height `y` on a vertical fader whose travel
/// spans `height` from `top` (top is 100%, bottom is 0%).
pub fn fader_percent(top: f32, height: f32, y: f32) -> u32 {
    let fraction = ((top + height - y) / height.max(1.)).clamp(0., 1.);
    (fraction * FADER_MAX).round() as u32
}

/// Reference fader geometry measured from Viper Mixer: the fader lane is 351 px
/// tall with a groove occupying most of it, a 47 x 21 px ribbed cap that stays
/// inside the groove, and 13 LED dots down the left. The groove is centred in
/// the lane so the artwork has even padding above and below at every level.
const FADER_REF: f32 = 351.;
const FADER_GROOVE_FRACTION: f32 = 0.78;
const FADER_CAP_H: f32 = 47.;
const FADER_CAP_W: f32 = 21.;
const FADER_DOTS: usize = 13;

/// Viper Mixer palette: dark chrome, flat sections, thin dividers and amber
/// level accents.
const V_BG: u32 = 0x0f0f10;
const V_HEAD_TOP: u32 = 0x2c2c2f;
const V_HEAD_BOT: u32 = 0x252527;
const V_FADER: u32 = 0x29292b;
const V_LINE: u32 = 0x1b1b1d;
const V_TEXT: u32 = 0xdedee0;
const V_TEXT2: u32 = 0xa9a9ae;
const V_DIM: u32 = 0x707076;
const V_AMBER: u32 = 0xf5a524;
const V_RED: u32 = 0xe04848;

/// Vertical scale of the fader artwork for a lane `height`. It scales with the
/// lane so the editor preview and the Edge show the same proportions.
fn fader_scale(height: f32) -> f32 {
    (height / FADER_REF).clamp(0.04, 4.0)
}

/// Groove geometry for a fader lane: (top offset, groove height, cap height),
/// all in pixels. The groove is centred in the lane and the cap travels inside
/// it, so the artwork leaves equal padding above and below.
fn fader_geometry(height: f32) -> (f32, f32, f32) {
    let k = fader_scale(height);
    let cap_h = FADER_CAP_H * k;
    let groove_h = (height * FADER_GROOVE_FRACTION).clamp(cap_h + 8. * k, height);
    let groove_top = (height - groove_h) / 2.;
    (groove_top, groove_h, cap_h)
}

/// Distance from the lane top to the cap's centre at maximum volume.
fn fader_top_offset(height: f32) -> f32 {
    let (groove_top, _, cap_h) = fader_geometry(height);
    groove_top + cap_h / 2.
}

/// Distance the cap centre travels from zero to maximum volume.
fn fader_travel(height: f32) -> f32 {
    let (_, groove_h, cap_h) = fader_geometry(height);
    (groove_h - cap_h).max(1.)
}

/// Apply a pointer position on a fader track to its channel's volume.
fn fader_apply(
    bounds: Bounds<Pixels>,
    y: Pixels,
    state: &crate::State,
    app: Option<u32>,
    window: &mut Window,
) {
    let height = f32::from(bounds.size.height);
    let top = f32::from(bounds.origin.y) + fader_top_offset(height);
    let percent = fader_percent(top, fader_travel(height), f32::from(y));
    let unchanged = state.lock().ok().is_some_and(|s| match app {
        None => s.live.volume == percent,
        Some(index) => s
            .live
            .apps
            .iter()
            .find(|a| a.index == index)
            .is_some_and(|a| a.volume == percent),
    });
    if unchanged {
        return;
    }
    crate::set_volume_optimistic(state, app, percent);
    crate::live::set_volume(app, percent);
    window.refresh();
}

/// Slide a fader by a scroll or vertical pan delta. A drag across the fader's
/// full height covers its full range.
fn fader_scroll(
    state: &crate::State,
    app: Option<u32>,
    delta: ScrollDelta,
    height: f32,
    window: &mut Window,
) {
    let dy = match delta {
        ScrollDelta::Pixels(p) => f32::from(p.y),
        ScrollDelta::Lines(p) => p.y * 30.,
    };
    if dy == 0. || !dy.is_finite() {
        return;
    }
    // Finger up (negative y) raises the volume.
    let step = -dy / fader_travel(height).max(40.) * FADER_MAX;
    let current = {
        let Ok(s) = state.lock() else { return };
        match app {
            None => s.live.volume,
            Some(index) => match s.live.apps.iter().find(|a| a.index == index) {
                Some(a) => a.volume,
                None => return,
            },
        }
    };
    let next = (current as f32 + step).round().clamp(0., FADER_MAX) as u32;
    if next == current {
        return;
    }
    crate::set_volume_optimistic(state, app, next);
    crate::live::set_volume(app, next);
    window.refresh();
}

/// Paint a filled disc centred at (cx, cy) with radius r (all in window px).
fn disc(cx: f32, cy: f32, r: f32, color: Rgba, win: &mut Window) {
    if r <= 0.2 {
        return;
    }
    let b = Bounds::new(point(px(cx - r), px(cy - r)), size(px(r * 2.), px(r * 2.)));
    win.paint_quad(fill(b, color).corner_radii(px(r)));
}

fn paint_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba, win: &mut Window) {
    if w <= 0. || h <= 0. {
        return;
    }
    win.paint_quad(fill(
        Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
        color,
    ));
}

/// Pixel-aligned vertical strip widths (in physical pixels) for a fader groove
/// and its layered level fill. Keeping every layer on the same odd/even parity
/// as the snapped centre coordinate prevents sub-pixel rounding from shifting
/// brightness or thickness between neighbouring fader columns.
fn fader_strip_metrics(k: f32, sf: f32) -> (i32, i32, i32, i32, i32) {
    let inner_px = (5. * k * sf).round().max(2.) as i32;
    let border_px = (1. * k * sf).round().max(1.) as i32;
    let groove_px = inner_px + 2 * border_px;
    let same_parity = |target: f32, max_below: i32| -> i32 {
        let mut w = target.round() as i32;
        if (w & 1) != (inner_px & 1) {
            w = if target >= w as f32 { w + 1 } else { w - 1 };
        }
        w.min(max_below - 2).max(0)
    };
    let mid_px = same_parity(inner_px as f32 * 0.66, inner_px);
    let core_px = if mid_px > 0 {
        same_parity(inner_px as f32 * 0.30, mid_px)
    } else {
        0
    };
    (groove_px, border_px, inner_px, mid_px, core_px)
}

/// Snap a centre coordinate so widths matching `parity_px` land on exact
/// physical pixel boundaries.
fn snap_center(x: f32, parity_px: i32, sf: f32) -> f32 {
    if parity_px & 1 == 0 {
        (x * sf).round() / sf
    } else {
        ((x * sf).floor() + 0.5) / sf
    }
}

/// Paint one channel fader in the style of Viper Mixer: a column of amber LED
/// dots on the left, a dark recessed groove with a glossy amber fill, a ribbed
/// metallic cap, and a split guide line on the right.
fn paint_fader(b: Bounds<Pixels>, fraction: f32, muted: bool, win: &mut Window) {
    let h = f32::from(b.size.height);
    if h <= 1. {
        return;
    }
    let k = fader_scale(h);
    let sf = win.scale_factor().max(1.);
    let ox = f32::from(b.origin.x);
    let oy = f32::from(b.origin.y);
    let (groove_px, border_px, inner_px, mid_px, core_px) = fader_strip_metrics(k, sf);
    let cx = snap_center(ox + f32::from(b.size.width) / 2., inner_px, sf);

    let (groove_top_offset, groove_h, cap_h) = fader_geometry(h);
    let groove_top = oy + groove_top_offset;
    let groove_bottom = groove_top + groove_h;
    let mut cap_px = (FADER_CAP_W * k * sf).round().max(4.) as i32;
    if (cap_px & 1) != (inner_px & 1) {
        cap_px += 1;
    }
    let cap_w = cap_px as f32 / sf;
    // The cap stays inside the groove, flush with its top at full volume.
    let cap_cy = groove_top + cap_h / 2. + fader_travel(h) * (1. - fraction.clamp(0., 1.));
    let cap_top = cap_cy - cap_h / 2.;

    // 1. Guide line right of the groove, broken a little past halfway down.
    let gw = (2. * k * sf).round().max(1.) / sf;
    let gx = ((cx + 25.5 * k - gw / 2.) * sf).round() / sf;
    let gtop = groove_top;
    let gbot = groove_bottom;
    let gap_c = groove_top + 0.548 * groove_h;
    let gap_h = 6. * k;
    let guide = rgba(0x47474bff);
    paint_rect(
        gx,
        gtop,
        gw,
        (gap_c - gap_h / 2. - gtop).max(0.),
        guide,
        win,
    );
    paint_rect(
        gx,
        gap_c + gap_h / 2.,
        gw,
        (gbot - (gap_c + gap_h / 2.)).max(0.),
        guide,
        win,
    );

    // 2. LED dot column left of the groove, from the cap's maximum position to
    // near the groove's foot; a dot lights once the cap reaches it.
    let led_x = cx - 27. * k;
    let first = groove_top + cap_h / 2.;
    let last = groove_bottom - cap_h / 2.;
    for i in 0..FADER_DOTS {
        let t = i as f32 / (FADER_DOTS - 1) as f32;
        let dy = first + (last - first) * t;
        if !muted && dy + 0.5 * k >= cap_cy {
            disc(led_x, dy, 6.4 * k, rgba(0xff9a3c1c), win);
            disc(led_x, dy, 4.4 * k, rgba(0xff9a3c33), win);
            disc(led_x, dy, 2.6 * k, rgb(0xff9a3c), win);
        } else {
            disc(led_x, dy, 2.5 * k, rgba(0x47474bff), win);
        }
    }
    // Small black zero marker at the groove's foot, like Viper's.
    disc(led_x, groove_bottom - 2.5 * k, 1.8 * k, rgb(0x0a0a0b), win);

    // 3. Recessed groove: light outline ring around a dark interior.
    let border_w = border_px as f32 / sf;
    let groove_w = groove_px as f32 / sf;
    let groove = Bounds::new(
        point(px(cx - groove_w / 2.), px(groove_top)),
        size(px(groove_w), px(groove_h)),
    );
    win.paint_quad(fill(groove, rgba(0x47474aff)).corner_radii(px(groove_w / 2.)));
    let inner_w = inner_px as f32 / sf;
    let inner = Bounds::new(
        point(px(cx - inner_w / 2.), px(groove_top + border_w)),
        size(px(inner_w), px((groove_h - 2. * border_w).max(0.))),
    );
    win.paint_quad(fill(inner, rgb(0x141415)).corner_radii(px(inner_w / 2.)));

    // 4. Glossy amber level fill from the cap down to the groove's foot.
    let fill_top = cap_cy;
    let fill_h = groove_bottom - 2. * border_w - fill_top;
    if fill_h > 0.5 {
        let (edge, mid, core) = if muted {
            (0x3c3c40ff, 0x5a5a60ff, 0x8a8a90ff)
        } else {
            (0x8a4a12ff, 0xc2661aff, 0xffc27aff)
        };
        let layers = if mid_px == 0 {
            [(inner_px, mid), (0, 0), (0, 0)]
        } else {
            [(inner_px, edge), (mid_px, mid), (core_px, core)]
        };
        for (w_px, color) in layers {
            if w_px <= 0 {
                continue;
            }
            let lw = w_px as f32 / sf;
            let lb = Bounds::new(
                point(px(cx - lw / 2.), px(fill_top)),
                size(px(lw), px(fill_h)),
            );
            win.paint_quad(fill(lb, rgba(color)).corner_radii(px(lw / 2.)));
        }
    }

    // 5. Ribbed metallic cap with a bright index rib, on a dark base and shadow.
    let cap = Bounds::new(
        point(px(cx - cap_w / 2.), px(cap_top)),
        size(px(cap_w), px(cap_h)),
    );
    win.paint_drop_shadows(
        cap,
        Corners::all(px(1.5 * k)),
        &[
            BoxShadow::new(px(0.), px(2. * k), rgba(0x000000cc).into()).blur_radius(px(6. * k)),
            BoxShadow::new(px(0.), px(0.), rgba(0x00000080).into()).blur_radius(px(3. * k)),
        ],
    );
    let ribbed_h = cap_h * 42. / FADER_CAP_H;
    // Dark base below the ribs.
    win.paint_quad(
        fill(
            Bounds::new(
                point(px(cx - cap_w / 2.), px(cap_top + ribbed_h)),
                size(px(cap_w), px(cap_h - ribbed_h)),
            ),
            rgb(0x101011),
        )
        .corner_radii(px(1.2 * k)),
    );
    // Ribs: light metallic ridges separated by dark grooves; the white rib is
    // the index line around the middle of the cap.
    const RIBS: [(f32, u32); 15] = [
        (6.0, 0x8e8e8e),
        (2.0, 0x1c1c1c),
        (2.0, 0x5f5f5f),
        (2.0, 0x222222),
        (2.0, 0x7d7d7d),
        (2.0, 0x2a2a2a),
        (3.0, 0xdedede),
        (2.0, 0x2a2a2a),
        (2.0, 0x646464),
        (2.0, 0x141414),
        (3.0, 0x787878),
        (2.0, 0x2a2a2a),
        (3.0, 0x868686),
        (3.0, 0x3a3a3a),
        (3.0, 0x8e8e8e),
    ];
    let sum: f32 = RIBS.iter().map(|(h, _)| h).sum();
    let mut y = cap_top;
    let x0 = cx - cap_w / 2.;
    for (bh, grey) in RIBS {
        let bh = bh / sum * ribbed_h;
        let v = (grey & 0xff) as f32 / 255.;
        paint_rect(
            x0,
            y,
            cap_w,
            bh,
            Rgba {
                r: v,
                g: v,
                b: v,
                a: 1.,
            },
            win,
        );
        y += bh;
    }
    // Top highlight edge and subtle side shading.
    paint_rect(x0, cap_top, cap_w, 1.0 * k, rgba(0xffffff40), win);
    paint_rect(
        x0,
        cap_top + 1.0 * k,
        1.2 * k,
        ribbed_h - 1.0 * k,
        rgba(0x00000033),
        win,
    );
    paint_rect(
        x0 + cap_w - 1.2 * k,
        cap_top + 1.0 * k,
        1.2 * k,
        ribbed_h - 1.0 * k,
        rgba(0x00000033),
        win,
    );
}

/// A mixer channel: the system output or one app's audio stream.
struct Channel {
    app: Option<u32>,
    name: String,
    icon: String,
    volume: u32,
    muted: bool,
    /// Placeholder column that pads the bank to the slot count.
    empty: bool,
}

/// Round power-style button for a channel, after Viper Mixer's channel power
/// button: a matte raised disc that turns solid red when active (muted).
fn power_button(
    c: &Ctx,
    id: String,
    icon: Icon,
    size: f32,
    active: bool,
    enabled: bool,
    f: impl Fn() + 'static,
) -> AnyElement {
    let unit = |v: f32| c.px(v);
    let bg = if active {
        linear_gradient(
            180.,
            linear_color_stop(rgb(0xd63a3a), 0.),
            linear_color_stop(rgb(0xb52828), 1.),
        )
    } else {
        linear_gradient(
            180.,
            linear_color_stop(rgb(0x414145), 0.),
            linear_color_stop(rgb(0x28282c), 1.),
        )
    };
    let icon_color = if active { rgb(0xffffff) } else { rgb(0xcfcfd3) };
    let el = div()
        .id(SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(unit(size))
        .rounded_full()
        .bg(bg)
        .shadow(vec![
            BoxShadow::new(px(0.), unit(size * 0.04), rgba(0x00000080).into())
                .blur_radius(unit(size * 0.08)),
        ])
        .child(icon.el(size * c.scale * 0.44, icon_color));
    if c.interactive && enabled {
        let hover_bg = if active {
            linear_gradient(
                180.,
                linear_color_stop(rgb(0xe04848), 0.),
                linear_color_stop(rgb(0xc23030), 1.),
            )
        } else {
            linear_gradient(
                180.,
                linear_color_stop(rgb(0x4c4c52), 0.),
                linear_color_stop(rgb(0x323237), 1.),
            )
        };
        el.cursor_pointer()
            .hover(move |d| d.bg(hover_bg))
            .on_click(move |_, window, _| {
                f();
                window.refresh();
            })
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

/// Rounded toolbar button for the mixer's transport bar: a neutral dark chip
/// with no border or active colour tint.
fn toolbar_button(
    c: &Ctx,
    id: String,
    icon: Icon,
    w: f32,
    h: f32,
    f: impl Fn() + 'static,
) -> AnyElement {
    let bg = linear_gradient(
        180.,
        linear_color_stop(rgb(0x313134), 0.),
        linear_color_stop(rgb(0x202023), 1.),
    );
    let el = div()
        .id(SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .w(c.px(w))
        .h(c.px(h))
        .rounded(c.px(8.))
        .bg(bg)
        .child(icon.el(h * c.scale * 0.42, rgb(0xd2d2d6)));
    if c.interactive {
        el.cursor_pointer()
            .hover(|d| {
                d.bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(0x3b3b40), 0.),
                    linear_color_stop(rgb(0x29292d), 1.),
                ))
            })
            .on_click(move |_, window, _| {
                f();
                window.refresh();
            })
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

/// Text colour for the mixer's neutral chrome.
fn vtext(hex: u32) -> Rgba {
    rgb(hex)
}

const MARQUEE_PAUSE_SECS: f32 = 1.8;

/// Horizontal scroll offset for a continuous marquee loop. Holds at 0 for
/// `MARQUEE_PAUSE_SECS` so the beginning of a track name is readable before
/// scrolling smoothly to the repeated copy.
fn marquee_offset(elapsed: f32, text_w: f32, view_w: f32, gap: f32, speed: f32) -> f32 {
    if text_w <= view_w + 1.0 || speed <= 0.0 {
        return 0.0;
    }
    let cycle_dist = text_w + gap;
    let period = MARQUEE_PAUSE_SECS + cycle_dist / speed;
    let t = elapsed.max(0.0) % period;
    if t < MARQUEE_PAUSE_SECS {
        0.0
    } else {
        (t - MARQUEE_PAUSE_SECS) * speed
    }
}

/// Elapsed seconds since `text` was first shown for `key`, resetting whenever
/// the text changes so new tracks always begin readable at offset 0.
fn marquee_elapsed(key: (u64, u8), text: &str) -> f32 {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
        time::Instant,
    };
    type MarqueeEpochs = HashMap<(u64, u8), (String, Instant)>;
    static EPOCHS: OnceLock<Mutex<MarqueeEpochs>> = OnceLock::new();
    let map = EPOCHS.get_or_init(Default::default);
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    match guard.get_mut(&key) {
        Some((prev, started)) if prev == text => {
            now.saturating_duration_since(*started).as_secs_f32()
        }
        _ => {
            guard.insert(key, (text.to_string(), now));
            0.0
        }
    }
}

/// Single-line text that shrinks to its natural width up to `max_width` and
/// smoothly marquee-scrolls inside a clipped viewport whenever it overflows.
struct MarqueeText {
    key: (u64, u8),
    text: SharedString,
    font_size: Pixels,
    weight: FontWeight,
    color: Rgba,
    fade_bg: Rgba,
    max_width: Pixels,
    scale: f32,
    animate: bool,
}

impl Element for MarqueeText {
    type RequestLayoutState = (ShapedLine, Pixels);
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut font = window.text_style().font();
        font.weight = self.weight;
        let line = window.text_system().shape_line(
            self.text.clone(),
            self.font_size,
            &[TextRun {
                len: self.text.len(),
                font,
                color: self.color.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        let line_height = self.font_size * 1.25;
        let width = line.width.min(self.max_width);
        let style = Style {
            size: size(width.into(), line_height.into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), (line, line_height))
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (line, line_height) = request_layout;
        let text_w = f32::from(line.width);
        let view_w = f32::from(bounds.size.width);
        let overflow = text_w > view_w + 1.0;
        let gap = (48.0 * self.scale).max(24.0);
        let speed = (42.0 * self.scale).max(20.0);
        let offset = if overflow && self.animate {
            marquee_offset(
                marquee_elapsed(self.key, self.text.as_ref()),
                text_w,
                view_w,
                gap,
                speed,
            )
        } else {
            0.0
        };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let _ = line.paint(
                point(bounds.origin.x - px(offset), bounds.origin.y),
                *line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if overflow && offset > 0.0 {
                let _ = line.paint(
                    point(
                        bounds.origin.x - px(offset) + px(text_w + gap),
                        bounds.origin.y,
                    ),
                    *line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if overflow {
                let fade_w = (14.0 * self.scale).min(view_w * 0.25);
                let clear = Rgba {
                    a: 0.0,
                    ..self.fade_bg
                };
                let right = Bounds::new(
                    point(bounds.right() - px(fade_w), bounds.origin.y),
                    size(px(fade_w), bounds.size.height),
                );
                window.paint_quad(fill(
                    right,
                    linear_gradient(
                        90.,
                        linear_color_stop(clear, 0.),
                        linear_color_stop(self.fade_bg, 1.),
                    ),
                ));
                if offset > 0.5 {
                    let left = Bounds::new(
                        bounds.origin,
                        size(px(fade_w), bounds.size.height),
                    );
                    window.paint_quad(fill(
                        left,
                        linear_gradient(
                            90.,
                            linear_color_stop(self.fade_bg, 0.),
                            linear_color_stop(clear, 1.),
                        ),
                    ));
                }
            }
        });
        if overflow && self.animate {
            window.request_animation_frame();
        }
    }
}

fn marquee(
    c: &Ctx,
    key: (u64, u8),
    text: String,
    font_size: f32,
    weight: FontWeight,
    color: Rgba,
    max_width: f32,
) -> MarqueeText {
    let clean: String = text
        .chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect();
    MarqueeText {
        key,
        text: SharedString::from(clean),
        font_size: c.font(font_size),
        weight,
        color,
        fade_bg: rgb(V_BG),
        max_width: c.px(max_width),
        scale: c.scale,
        animate: c.interactive,
    }
}

/// Interactive vertical fader track for one channel. Tapping sets the level at
/// the touch point; dragging with a mouse follows the pointer.
fn fader_lane(w: &Widget, c: &Ctx, ch: &Channel, n: usize, fraction: f32) -> AnyElement {
    let muted = ch.muted;
    let app = ch.app;
    let dragging = Rc::new(Cell::new(false));
    if !c.interactive || ch.empty {
        return div()
            .relative()
            .flex_1()
            .h_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, win, _| {
                        paint_fader(b, fraction, muted, win);
                    },
                )
                .size_full(),
            )
            .into_any_element();
    }
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let prepaint_bounds = bounds.clone();
    let state_down = c.state.clone();
    let bounds_down = bounds.clone();
    let dragging_down = dragging.clone();
    let state_move = c.state.clone();
    let dragging_move = dragging.clone();
    let dragging_up = dragging;
    let state_scroll = c.state.clone();
    let bounds_scroll = bounds.clone();
    let state_touch = c.state.clone();
    div()
        .id(SharedString::from(format!("vfader-{}-{n}", w.id)))
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .cursor_pointer()
        .child(
            canvas(
                move |b, _, _| {
                    prepaint_bounds.set(b);
                },
                move |b, _, win, _| {
                    paint_fader(b, fraction, muted, win);
                    win.on_mouse_event(move |e: &MouseMoveEvent, phase, win, _cx| {
                        if phase == DispatchPhase::Bubble
                            && dragging_move.get()
                            && e.dragging()
                            && let Some(state) = &state_move
                        {
                            fader_apply(b, e.position.y, state, app, win);
                        }
                    });
                    win.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                        if phase == DispatchPhase::Bubble && dragging_up.get() {
                            dragging_up.set(false);
                        }
                    });
                    // Touch: claim the contact as a drag and follow the finger's
                    // absolute position. GPUI would otherwise turn it into a
                    // flingable scroll gesture, whose momentum keeps moving the
                    // fader after the finger lifts.
                    win.on_mouse_event(move |e: &TouchDragEvent, phase, win, _cx| {
                        if phase != DispatchPhase::Bubble || !b.contains(&e.start_position) {
                            return;
                        }
                        let Some(state) = &state_touch else { return };
                        match e.phase {
                            TouchPhase::Started => {
                                win.prevent_default();
                                crate::touch::claim_drag();
                                fader_apply(b, e.position.y, state, app, win);
                            }
                            TouchPhase::Moved | TouchPhase::Ended => {
                                fader_apply(b, e.position.y, state, app, win);
                            }
                            TouchPhase::Cancelled => {}
                        }
                    });
                },
            )
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, win, _cx| {
            dragging_down.set(true);
            if let Some(state) = &state_down {
                fader_apply(bounds_down.get(), e.position.y, state, app, win);
            }
        })
        // Wheel input, and a fallback for touch pans that were not claimed as
        // a drag above. Fling momentum after the finger lifts is ignored so the
        // fader stays where it was released.
        .on_scroll(move |e: &ScrollEvent, window, _cx| {
            if e.source == ScrollSource::Touch && !crate::touch::touch_down() {
                return;
            }
            if let Some(state) = &state_scroll {
                fader_scroll(
                    state,
                    app,
                    e.delta,
                    f32::from(bounds_scroll.get().size.height),
                    window,
                );
            }
        })
        .into_any_element()
}

/// Channel strip laid out like a Viper Mixer channel: gradient header with the
/// name, a round mute button and a small-caps label, a black dB readout band,
/// the fader area and a black bottom label band.
fn channel_strip(
    w: &Widget,
    c: &Ctx,
    ch: &Channel,
    n: usize,
    compact: bool,
    tight: bool,
) -> AnyElement {
    let name_text = if ch.empty {
        "Unassigned".to_string()
    } else if ch.name.is_empty() {
        "App".to_string()
    } else {
        ch.name.clone()
    };
    let f_name = if tight {
        14.
    } else if compact {
        16.
    } else {
        21.
    };
    let f_sub = 12.;
    let f_label = if tight { 10. } else { 11. };
    let f_db = if tight {
        16.
    } else if compact {
        20.
    } else {
        27.
    };
    let f_unit = if tight { 11. } else { 13. };
    let icon_sz = if tight {
        14.
    } else if compact {
        16.
    } else {
        20.
    };
    let btn = if tight {
        28.
    } else if compact {
        36.
    } else {
        48.
    };
    let dot = if tight {
        6.
    } else if compact {
        7.
    } else {
        9.
    };
    let dot_color = if ch.empty {
        rgb(0x3a3a3e)
    } else if ch.muted {
        rgb(0x47474b)
    } else {
        rgb(V_AMBER)
    };
    let name_color = if ch.muted || ch.empty {
        vtext(V_DIM)
    } else {
        vtext(V_TEXT)
    };
    let icon_el: AnyElement = if ch.empty {
        Icon::Music
            .el(icon_sz * c.scale, vtext(0x4a4a4f))
            .into_any_element()
    } else {
        match ch.app {
            None => (if ch.muted {
                Icon::VolumeMute
            } else {
                Icon::Volume
            })
            .el(
                icon_sz * c.scale,
                if ch.muted {
                    vtext(V_DIM)
                } else {
                    vtext(V_TEXT2)
                },
            )
            .into_any_element(),
            Some(_) => match feeds::icon(&ch.icon) {
                Some(p) => img(p).size(c.px(icon_sz)).into_any_element(),
                None => Icon::Music
                    .el(
                        icon_sz * c.scale,
                        if ch.muted {
                            vtext(V_DIM)
                        } else {
                            vtext(V_TEXT2)
                        },
                    )
                    .into_any_element(),
            },
        }
    };
    let subtitle_text = if ch.empty {
        "No app"
    } else if ch.app.is_none() {
        "System output"
    } else {
        "Application audio"
    };
    let fraction = (ch.volume.min(FADER_MAX as u32) as f32 / FADER_MAX).clamp(0., 1.);
    let state_mute = c.state.clone();
    let app = ch.app;
    let mute_btn = power_button(
        c,
        format!("vfmute-{}-{n}", w.id),
        if ch.empty {
            Icon::Music
        } else if ch.muted {
            Icon::VolumeMute
        } else {
            Icon::Volume
        },
        btn,
        ch.muted && !ch.empty,
        !ch.empty,
        move || {
            if let Some(state) = &state_mute {
                crate::toggle_mute_optimistic(state, app);
            }
            crate::live::toggle_mute(app);
        },
    );
    let title_row = div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(c.px(if compact { 5. } else { 7. }))
        .child(
            div()
                .flex_none()
                .size(c.px(dot))
                .rounded_full()
                .bg(dot_color),
        )
        .child(icon_el)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(c.font(f_name))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(name_color)
                .child(name_text),
        );
    // Gaps are explicit rather than uniform: the subtitle sits tight under the
    // name, while the mute button and its label get room so the button's
    // shadow never touches either line of text.
    let sub_gap = if compact { 1. } else { 2. };
    let btn_gap = if tight {
        4.
    } else if compact {
        7.
    } else {
        11.
    };
    let label_gap = if tight {
        3.
    } else if compact {
        6.
    } else {
        9.
    };
    let mut header = div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .pt(c.px(if tight {
            3.
        } else if compact {
            8.
        } else {
            12.
        }))
        .pb(c.px(if tight {
            3.
        } else if compact {
            6.
        } else {
            10.
        }))
        .px(c.px(if compact { 6. } else { 12. }))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(V_HEAD_TOP), 0.),
            linear_color_stop(rgb(V_HEAD_BOT), 1.),
        ))
        .child(title_row);
    if !tight {
        header = header.child(
            div()
                .mt(c.px(sub_gap))
                .w_full()
                .truncate()
                .text_center()
                .text_size(c.font(f_sub))
                .text_color(vtext(V_DIM))
                .child(subtitle_text),
        );
    }
    header = header.child(
        div()
            .mt(c.px(if tight { 2. } else { btn_gap }))
            .mb(c.px(label_gap))
            .child(mute_btn),
    );
    if !tight {
        header = header.child(
            div()
                .text_size(c.font(f_label))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if ch.muted && !ch.empty {
                    vtext(V_RED)
                } else {
                    vtext(V_DIM)
                })
                .child(if ch.empty {
                    "NO APP"
                } else if ch.muted {
                    "MUTED"
                } else {
                    "MUTE"
                }),
        );
    }
    let db_text = if ch.empty {
        "—".to_string()
    } else if ch.muted || ch.volume == 0 {
        "-∞".to_string()
    } else {
        let db = 20. * (ch.volume.min(FADER_MAX as u32) as f32 / 100.).log10();
        format!("{db:.1}")
    };
    let band = div()
        .flex_none()
        .w_full()
        .h(c.px(if tight {
            22.
        } else if compact {
            30.
        } else {
            42.
        }))
        .flex()
        .items_center()
        .justify_center()
        .gap(c.px(4.))
        .bg(rgb(V_BG))
        .border_t_1()
        .border_b_1()
        .border_color(rgb(V_LINE))
        .child(
            div()
                .line_height(relative(1.))
                .text_size(c.font(f_db))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if ch.muted {
                    vtext(V_DIM)
                } else {
                    vtext(0xd6d6d8)
                })
                .child(db_text),
        )
        .child(
            div()
                .text_size(c.font(f_unit))
                .text_color(vtext(V_DIM))
                .child("dB"),
        );
    let fader = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .bg(rgb(V_FADER))
        .child(fader_lane(w, c, ch, n, fraction));
    let foot = div()
        .flex_none()
        .w_full()
        .h(c.px(if tight {
            18.
        } else if compact {
            26.
        } else {
            36.
        }))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(V_BG))
        .border_t_1()
        .border_color(rgb(V_LINE))
        .child(
            div()
                .text_size(c.font(if compact { 11. } else { 13. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(vtext(V_DIM))
                .child(if ch.empty {
                    "SLOT"
                } else if ch.app.is_none() {
                    "OUTPUT"
                } else {
                    "APP"
                }),
        );
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(header)
        .child(band)
        .child(fader)
        .child(foot)
        .into_any_element()
}

/// Volume mixer laid out like Viper Mixer: a dark toolbar with the title, a
/// status pill and the now-playing transport, above flat channel columns with
/// dividers, gradient headers, dB bands and the Viper-style faders.
fn vfaders(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let l = c.live;
    let compact = tile.1 < 480.;
    let tight = tile.1 < 380.;
    let bar_h = if tight {
        36.
    } else if compact {
        50.
    } else {
        (tile.1 * 0.108).clamp(60., 80.)
    };
    let f_title = if tight {
        16.
    } else if compact {
        20.
    } else {
        28.
    };
    let f_track = if tight {
        13.
    } else if compact {
        15.
    } else {
        23.
    };
    let f_artist = if tight {
        10.
    } else if compact {
        11.
    } else {
        15.
    };
    let art_sz = if tight {
        24.
    } else if compact {
        30.
    } else {
        50.
    };
    let bh = if tight {
        24.
    } else if compact {
        30.
    } else {
        44.
    };
    let m = &l.music;
    let (p1, p2, p3) = (m.player.clone(), m.player.clone(), m.player.clone());
    let has_media = !m.player.is_empty();
    let now_artist = if !has_media {
        String::new()
    } else if m.album.is_empty() {
        m.artist.clone()
    } else {
        format!("{} — {}", m.artist, m.album)
    };
    let state_play = c.state.clone();
    let play_btn = toolbar_button(
        c,
        format!("vfplay-{}", w.id),
        if has_media && m.playing {
            Icon::Pause
        } else {
            Icon::Play
        },
        bh + if tight { 8. } else { 14. },
        bh,
        move || {
            if let Some(state) = &state_play {
                crate::toggle_play_optimistic(state, &p2);
            }
            crate::live::media(p2.clone(), "PlayPause");
        },
    );
    let prev_btn = toolbar_button(
        c,
        format!("vfprev-{}", w.id),
        Icon::Prev,
        bh + if tight { 2. } else { 4. },
        bh,
        move || crate::live::media(p1.clone(), "Previous"),
    );
    let next_btn = toolbar_button(
        c,
        format!("vfnext-{}", w.id),
        Icon::Next,
        bh + if tight { 2. } else { 4. },
        bh,
        move || crate::live::media(p3.clone(), "Next"),
    );
    let art = match m.art.clone() {
        Some(p) => div()
            .flex_none()
            .size(c.px(art_sz))
            .rounded(c.px(6.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(0x3a3a3e))
            .child(image(p, true))
            .into_any_element(),
        None => div()
            .flex_none()
            .size(c.px(art_sz))
            .rounded(c.px(6.))
            .bg(rgb(0x1e1e21))
            .border_1()
            .border_color(rgb(0x3a3a3e))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::Music.el(art_sz * c.scale * 0.42, vtext(V_DIM)))
            .into_any_element(),
    };
    let left_w = if tight {
        125.
    } else if compact {
        160.
    } else {
        220.
    };
    let btns_w = bh * 3. + if tight { 26. } else { 44. };
    let avail = (tile.0 - left_w - art_sz - btns_w - 80.).max(60.);
    let max_text_w = avail.min(if tight {
        160.
    } else if compact {
        240.
    } else {
        360.
    });
    let mut track = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(c.px(if compact { 8. } else { 10. }))
        .child(art);
    if has_media {
        let mut info = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_start()
            .gap(c.px(2.))
            .child(marquee(
                c,
                (w.id, 0),
                m.title.clone(),
                f_track,
                FontWeight::SEMIBOLD,
                vtext(V_TEXT),
                max_text_w,
            ));
        if !now_artist.is_empty() && !tight {
            info = info.child(marquee(
                c,
                (w.id, 1),
                now_artist,
                f_artist,
                FontWeight::NORMAL,
                vtext(0x8a8a90),
                max_text_w,
            ));
        }
        track = track.child(info);
    }
    let playback = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(c.px(if compact {
            8.
        } else if has_media {
            14.
        } else {
            10.
        }))
        .child(track)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(c.px(if compact { 5. } else { 8. }))
                .child(prev_btn)
                .child(play_btn)
                .child(next_btn),
        );
    let bar = div()
        .flex_none()
        .w_full()
        .h(c.px(bar_h))
        .px(c.px(if compact { 14. } else { 22. }))
        .flex()
        .items_center()
        .gap(c.px(if compact { 8. } else { 12. }))
        .bg(rgb(V_BG))
        .border_b_1()
        .border_color(rgb(V_LINE))
        .child(Icon::Faders.el(f_title * c.scale * 0.9, rgb(V_AMBER)))
        .child(
            div()
                .text_size(c.font(f_title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(vtext(V_TEXT))
                .child("Volume Mixer"),
        )
        .child(div().flex_1())
        .child(playback);

    let mut channels: Vec<Channel> = vec![Channel {
        app: None,
        name: "Output".into(),
        icon: String::new(),
        volume: l.volume,
        muted: l.muted,
        empty: false,
    }];
    for a in &l.apps {
        channels.push(Channel {
            app: Some(a.index),
            name: a.name.clone(),
            icon: a.icon.clone(),
            volume: a.volume,
            muted: a.muted,
            empty: false,
        });
    }
    let min_col = if compact { 150. } else { 190. };
    let fit = ((tile.0 / min_col).floor() as usize).max(1);
    let shown = channels.len().min(fit);
    let extra = channels.len() - shown;
    let extra_w = if extra > 0 { 120. } else { 0. };
    // A Viper Mixer bank keeps a fixed number of evenly sized slots (about
    // 340 px each at full size). Pad with empty "Unassigned" columns so a
    // couple of channels do not stretch across the whole Edge.
    let target_col = if compact { 200. } else { 340. };
    let slots = if extra > 0 {
        shown
    } else {
        ((tile.0 / target_col).round() as usize).max(shown).max(1)
    };
    for _ in shown..slots {
        channels.push(Channel {
            app: None,
            name: String::new(),
            icon: String::new(),
            volume: 0,
            muted: true,
            empty: true,
        });
    }
    // When channels overflow, only `shown` fit beside the "+N more" column.
    let visible = if extra > 0 { shown } else { slots };
    // Channels share the full width evenly, as in Viper Mixer's strip of channels.
    let mut bank = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_stretch()
        .bg(rgb(V_BG));
    let mut columns = div().flex_1().min_w_0().h_full().flex().items_stretch();
    for (n, ch) in channels.iter().take(visible).enumerate() {
        if n > 0 {
            columns = columns.child(div().flex_none().w(c.px(1.)).h_full().bg(rgb(V_LINE)));
        }
        columns = columns.child(channel_strip(w, c, ch, n, compact, tight));
    }
    bank = bank.child(columns);
    if extra > 0 {
        bank = bank.child(
            div()
                .flex_none()
                .w(c.px(extra_w))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(rgb(V_FADER))
                .border_l_1()
                .border_color(rgb(V_LINE))
                .gap(c.px(2.))
                .child(
                    div()
                        .text_size(c.font(if compact { 18. } else { 24. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(vtext(V_TEXT2))
                        .child(format!("+{extra}")),
                )
                .child(
                    div()
                        .text_size(c.font(if compact { 12. } else { 14. }))
                        .text_color(vtext(V_DIM))
                        .child("more"),
                ),
        );
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(V_BG))
        .child(bar)
        .child(bank)
        .into_any_element()
}

fn web(w: &Widget, c: &Ctx) -> AnyElement {
    let s = &w.settings;
    if s.path.is_empty() {
        return empty(
            c,
            w.kind,
            if w.kind == Kind::YouTube {
                "Paste a YouTube link in the widget settings"
            } else {
                "Enter a web address in the widget settings"
            },
        )
        .into_any_element();
    }
    let thumb = (w.kind == Kind::YouTube)
        .then(|| feeds::youtube_id(&s.path))
        .flatten()
        .and_then(|id| {
            feeds::remote_image(&format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"))
        });
    let url = s.path.clone();
    let face = div()
        .id(SharedString::from(format!("web-{}", w.id)))
        .relative()
        .size_full()
        .child(match thumb {
            Some(p) => image(p, true).into_any_element(),
            None => div().size_full().bg(c.faint()).into_any_element(),
        })
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(c.px(12.))
                .child(
                    div()
                        .size(c.px(88.))
                        .rounded_full()
                        .bg(if w.kind == Kind::YouTube {
                            rgb(0xff0033)
                        } else {
                            c.accent()
                        })
                        .text_color(rgb(if w.kind == Kind::YouTube {
                            0xffffff
                        } else {
                            0x000000
                        }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            (if w.kind == Kind::YouTube {
                                Icon::Play
                            } else {
                                Icon::External
                            })
                            .el(
                                40.,
                                if w.kind == Kind::YouTube {
                                    rgb(0xffffff)
                                } else {
                                    rgb(0x000000)
                                },
                            ),
                        ),
                )
                .child(
                    div()
                        .max_w(relative(0.9))
                        .px(c.px(12.))
                        .py(c.px(4.))
                        .rounded(c.px(8.))
                        .bg(rgba(0x000000aa))
                        .text_size(c.font(22.))
                        .truncate()
                        .child(s.path.clone()),
                ),
        );
    if c.interactive {
        face.cursor_pointer()
            .on_click(move |_, _, _| feeds::open_url(&url))
            .into_any_element()
    } else {
        face.into_any_element()
    }
}

/// Scale each RGB channel of a 24-bit hex colour by `factor`.
fn shade(hex: u32, factor: f32) -> Rgba {
    let ch = |shift: u32| -> f32 {
        ((((hex >> shift) & 0xff) as f32) * factor).clamp(0., 255.) / 255.
    };
    Rgba {
        r: ch(16),
        g: ch(8),
        b: ch(0),
        a: 1.,
    }
}

/// Blend a 24-bit hex colour toward a dark base surface (`base`) by `alpha` (0..=1).
fn tint_surface(base: u32, accent: u32, alpha: f32) -> Rgba {
    let ch = |shift: u32| -> f32 {
        let b = ((base >> shift) & 0xff) as f32;
        let a = ((accent >> shift) & 0xff) as f32;
        (b + (a - b) * alpha).clamp(0., 255.) / 255.
    };
    Rgba {
        r: ch(16),
        g: ch(8),
        b: ch(0),
        a: 1.,
    }
}

/// Choose a contrasting foreground colour (white or dark) for a 24-bit background.
fn contrast_fg(hex: u32) -> Rgba {
    let r = ((hex >> 16) & 0xff) as f32;
    let g = ((hex >> 8) & 0xff) as f32;
    let b = (hex & 0xff) as f32;
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    if luma > 165. {
        rgb(0x111114)
    } else {
        rgb(0xffffff)
    }
}

/// Square squircle layout metrics for the Stream Deck grid inside `tile`.
fn deck_layout(tile: (f32, f32), cols: usize, rows: usize) -> (f32, f32, f32, f32, f32, f32) {
    let cols_f = cols.max(1) as f32;
    let rows_f = rows.max(1) as f32;
    let min_side = tile.0.min(tile.1).max(1.);
    let pad = (min_side * 0.045).clamp(10., 26.);
    let avail_w = (tile.0 - pad * 2.).max(1.);
    let avail_h = (tile.1 - pad * 2.).max(1.);
    let gap = (min_side * 0.032)
        .clamp(8., 20.)
        .min(avail_w / (cols_f * 4.))
        .min(avail_h / (rows_f * 4.));
    let cell_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols_f).max(1.);
    let cell_h = ((avail_h - gap * (rows.saturating_sub(1) as f32)) / rows_f).max(1.);
    let key_dim = cell_w.min(cell_h);
    let socket_pad = (key_dim * 0.03).clamp(2.5, 6.);
    let socket_r = key_dim * 0.24;
    let cap_r = (socket_r - socket_pad).max(key_dim * 0.18);
    (pad, gap, key_dim, socket_pad, socket_r, cap_r)
}

/// Elgato Stream Deck style button grid: matte-black recessed deck plate with
/// glossy squircle LCD keycaps inside dark sockets.
fn stream_deck(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let (cols, rows) = w.settings.deck_dims();
    let (pad, gap, key_dim, socket_pad, socket_r, cap_r) = deck_layout(tile, cols, rows);
    let icon_sz = (key_dim * 0.38).clamp(20., 76.);
    let label_sz = (key_dim * 0.13).clamp(11., 22.);
    let badge_sz = (key_dim * 0.095).clamp(9., 16.);

    let active_page = c
        .layout
        .as_ref()
        .and_then(|l| l.lock().ok().map(|g| g.active_page));

    let mut deck = div()
        .size_full()
        .p(c.px(pad))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(c.px(gap))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x141417), 0.),
            linear_color_stop(rgb(0x0b0b0d), 1.),
        ));

    for r in 0..rows {
        let mut row_el = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap(c.px(gap));
        for col in 0..cols {
            let idx = r * cols + col;
            let key: DeckKey = w.settings.deck_slot(idx);
            let is_empty = key.action.is_empty();

            // Resolve dynamic appearance from live audio/media/HA/page state.
            let mut base_color = if key.color == 0 {
                DECK_DEFAULT_COLOR
            } else {
                key.color
            };
            let mut status_badge: Option<(String, bool)> = None;
            let mut default_label = String::new();
            let mut custom_app_icon: Option<PathBuf> = None;
            let mut built_in_icon: Option<Icon> = None;
            let mut dynamic_svg: Option<Arc<[u8]>> = None;

            match &key.action {
                DeckAction::None => {}
                DeckAction::LaunchApp { id, app_icon } => {
                    custom_app_icon = app_icon.as_deref().and_then(feeds::icon);
                    built_in_icon = Some(Icon::Grid);
                    default_label = id
                        .strip_suffix(".desktop")
                        .unwrap_or(id)
                        .rsplit('.')
                        .next()
                        .unwrap_or(id)
                        .to_string();
                }
                DeckAction::Command { command } => {
                    built_in_icon = Some(Icon::Terminal);
                    default_label = command
                        .split_whitespace()
                        .next()
                        .unwrap_or("Command")
                        .to_string();
                }
                DeckAction::Url { url } => {
                    built_in_icon = Some(Icon::External);
                    default_label = url
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .split('/')
                        .next()
                        .unwrap_or("Link")
                        .to_string();
                }
                DeckAction::Media { control } => {
                    let playing = if !c.live.music.player.is_empty() {
                        c.live.music.playing
                    } else {
                        c.live.media.playing
                    };
                    match control {
                        MediaControl::PlayPause => {
                            built_in_icon = Some(if playing { Icon::Pause } else { Icon::Play });
                            default_label = if playing { "Pause" } else { "Play" }.into();
                        }
                        MediaControl::Prev => {
                            built_in_icon = Some(Icon::Prev);
                            default_label = "Prev".into();
                        }
                        MediaControl::Next => {
                            built_in_icon = Some(Icon::Next);
                            default_label = "Next".into();
                        }
                        MediaControl::MuteOutput => {
                            let muted = c.live.muted;
                            built_in_icon = Some(if muted {
                                Icon::VolumeMute
                            } else {
                                Icon::Volume
                            });
                            default_label = if muted { "Muted" } else { "Mute" }.into();
                            if muted {
                                base_color = 0xc93535;
                                status_badge = Some(("MUTED".into(), true));
                            }
                        }
                        MediaControl::VolumeUp => {
                            built_in_icon = Some(Icon::Volume);
                            default_label = "Vol +".into();
                            status_badge = Some((format!("{}%", c.live.volume), false));
                        }
                        MediaControl::VolumeDown => {
                            built_in_icon = Some(Icon::Volume);
                            default_label = "Vol −".into();
                            status_badge = Some((format!("{}%", c.live.volume), false));
                        }
                    }
                }
                DeckAction::SwitchPage { page } => {
                    built_in_icon = Some(Icon::Layers);
                    default_label = format!("Page {}", page + 1);
                    if active_page == Some(*page) {
                        status_badge = Some(("ACTIVE".into(), true));
                    }
                }
                DeckAction::HomeAssistant { entity_id, .. } => {
                    built_in_icon = Some(Icon::HomeAssistant);
                    let ent = ha::entity(entity_id);
                    if let Some(mdi) = ent.as_ref().and_then(ha::HaEntity::mdi_icon_name) {
                        dynamic_svg = ha::mdi_svg(mdi);
                    }
                    if let Some(ent) = ent {
                        default_label = ent.tile_name().to_string();
                        let accent = if key.color == 0 || key.color == DECK_DEFAULT_COLOR {
                            ent.accent_color()
                        } else {
                            key.color
                        };
                        if ent.is_toggleable() {
                            if ent.is_on() {
                                base_color = accent;
                                status_badge = Some((ent.display_state(), true));
                            } else {
                                base_color = 0x1a1b1f;
                                status_badge = Some((ent.display_state(), false));
                            }
                        } else {
                            if key.color == 0 || key.color == DECK_DEFAULT_COLOR {
                                base_color = tint_rgb(0x18191e, accent, 0.42);
                            }
                            status_badge = Some((ent.display_state(), ent.is_on()));
                        }
                    } else {
                        default_label = entity_id.clone();
                    }
                }
            }

            let label_text = if !key.label.trim().is_empty() {
                key.label.clone()
            } else {
                default_label
            };
            let custom_img = key
                .icon
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from)
                .filter(|p| p.exists());

            let fg = if custom_img.is_some() {
                rgb(0xffffff)
            } else if is_empty {
                rgb(0x3a3a42)
            } else {
                contrast_fg(base_color)
            };

            let mut cap = div()
                .id(SharedString::from(format!("deck-{}-{idx}", w.id)))
                .relative()
                .size_full()
                .rounded(c.px(cap_r))
                .overflow_hidden()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(if is_empty {
                    linear_gradient(
                        180.,
                        linear_color_stop(rgb(0x16161a), 0.),
                        linear_color_stop(rgb(0x111114), 1.),
                    )
                } else {
                    linear_gradient(
                        180.,
                        linear_color_stop(shade(base_color, 1.12), 0.),
                        linear_color_stop(shade(base_color, 0.78), 1.),
                    )
                })
                .shadow(vec![
                    BoxShadow::new(px(0.), c.px(3.), rgba(0x000000aa).into())
                        .blur_radius(c.px(6.)),
                ]);

            if let Some(path) = custom_img {
                cap = cap.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(image(path, true)),
                );
                if !label_text.is_empty() {
                    cap = cap.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(relative(0.45))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgba(0x00000000), 0.),
                                linear_color_stop(rgba(0x000000cc), 1.),
                            )),
                    );
                }
            } else if !is_empty {
                let visual = if let Some(p) = custom_app_icon {
                    img(p).size(c.px(icon_sz)).into_any_element()
                } else if let Some(bytes) = dynamic_svg {
                    svg()
                        .data(&bytes)
                        .size(px(icon_sz * c.scale))
                        .text_color(fg)
                        .into_any_element()
                } else if let Some(ic) = built_in_icon {
                    ic.el(icon_sz * c.scale, fg).into_any_element()
                } else {
                    div().into_any_element()
                };
                cap = cap.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .pt(c.px(if status_badge.is_some() { 10. } else { 4. }))
                        .child(visual),
                );
            }

            // Subtle curved-glass LCD sheen on top of assigned keys.
            if !is_empty {
                cap = cap.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top_0()
                        .h(relative(0.36))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0xffffff22), 0.),
                            linear_color_stop(rgba(0xffffff00), 1.),
                        )),
                );
            }

            if let Some((badge, lit)) = status_badge {
                cap = cap.child(
                    div()
                        .absolute()
                        .top(c.px((cap_r * 0.32).max(6.)))
                        .right(c.px((cap_r * 0.42).max(8.)))
                        .px(c.px(6.))
                        .py(c.px(2.))
                        .rounded(c.px(6.))
                        .bg(if lit {
                            rgba(0x00000066)
                        } else {
                            rgba(0x00000044)
                        })
                        .text_size(c.font(badge_sz))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if lit { rgb(0xffffff) } else { rgb(0xb0b0b8) })
                        .child(badge),
                );
            }

            if !label_text.is_empty() && !is_empty {
                cap = cap.child(
                    div()
                        .relative()
                        .w_full()
                        .px(c.px((cap_r * 0.42).max(8.)))
                        .pb(c.px((key_dim * 0.06).max(6.)))
                        .pt(c.px(2.))
                        .text_center()
                        .truncate()
                        .text_size(c.font(label_sz))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(label_text),
                );
            }

            let cap_el = if c.interactive && !is_empty {
                let action = key.action.clone();
                let state = c.state.clone();
                let layout = c.layout.clone();
                cap.cursor_pointer()
                    .hover(|d| d.opacity(0.92))
                    .on_click(move |_, window, _| {
                        run_deck_action(&action, &state, &layout);
                        window.refresh();
                    })
                    .into_any_element()
            } else {
                cap.into_any_element()
            };

            // Recessed Elgato socket around each LCD keycap (exact 1:1 squircle).
            let socket = div()
                .flex_none()
                .size(c.px(key_dim))
                .p(c.px(socket_pad))
                .rounded(c.px(socket_r))
                .bg(rgb(0x050506))
                .border_1()
                .border_color(rgb(0x222227))
                .child(cap_el);
            row_el = row_el.child(socket);
        }
        deck = deck.child(row_el);
    }

    deck.into_any_element()
}

fn tint_rgb(base: u32, accent: u32, alpha: f32) -> u32 {
    let ch = |shift: u32| -> u32 {
        let b = ((base >> shift) & 0xff) as f32;
        let a = ((accent >> shift) & 0xff) as f32;
        (b + (a - b) * alpha).clamp(0., 255.).round() as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn run_deck_action(
    action: &DeckAction,
    state: &Option<crate::State>,
    layout: &Option<Arc<Mutex<Layout>>>,
) {
    match action {
        DeckAction::None => {}
        DeckAction::LaunchApp { id, .. } => {
            if !id.is_empty() {
                feeds::launch(id);
            }
        }
        DeckAction::Command { command } => {
            if !command.trim().is_empty() {
                crate::live::spawn("sh", &["-c", command]);
            }
        }
        DeckAction::Url { url } => {
            if !url.trim().is_empty() {
                feeds::open_url(url);
            }
        }
        DeckAction::Media { control } => match control {
            MediaControl::PlayPause | MediaControl::Next | MediaControl::Prev => {
                let player = state
                    .as_ref()
                    .and_then(|s| s.lock().ok())
                    .map(|s| {
                        if !s.live.music.player.is_empty() {
                            s.live.music.player.clone()
                        } else {
                            s.live.media.player.clone()
                        }
                    })
                    .unwrap_or_default();
                if !player.is_empty() {
                    match control {
                        MediaControl::PlayPause => {
                            if let Some(s) = state {
                                crate::toggle_play_optimistic(s, &player);
                            }
                            crate::live::media(player, "PlayPause");
                        }
                        MediaControl::Next => crate::live::media(player, "Next"),
                        MediaControl::Prev => crate::live::media(player, "Previous"),
                        _ => {}
                    }
                }
            }
            MediaControl::MuteOutput => {
                if let Some(s) = state {
                    crate::toggle_mute_optimistic(s, None);
                }
                crate::live::toggle_mute(None);
            }
            MediaControl::VolumeUp | MediaControl::VolumeDown => {
                let cur = state
                    .as_ref()
                    .and_then(|s| s.lock().ok().map(|g| g.live.volume))
                    .unwrap_or(50);
                let next = if matches!(control, MediaControl::VolumeUp) {
                    (cur + 5).min(100)
                } else {
                    cur.saturating_sub(5)
                };
                if let Some(s) = state {
                    crate::set_volume_optimistic(s, None, next);
                }
                crate::live::set_volume(None, next);
            }
        },
        DeckAction::SwitchPage { page } => {
            if let Some(l) = layout {
                crate::switch_page(l, *page);
            }
        }
        DeckAction::HomeAssistant { entity_id, service } => {
            ha::trigger(entity_id, service);
        }
    }
}

/// Compute grid column count and uniform single-button height for Home Assistant
/// tiles so buttons stay large, readable, and touch-friendly on the 2560x720 Edge
/// (matching HA's default Tile Card grid) instead of packing tiny text into 6 cramped columns.
fn ha_grid_layout(tile_w: f32, tile_h: f32, n: usize, pad: f32, gap: f32, header_h: f32) -> (usize, f32) {
    let inner_w = (tile_w - pad * 2.).max(160.);
    let cols = if inner_w < 520. {
        1
    } else if inner_w < 1120. {
        2
    } else if inner_w < 1820. {
        3
    } else {
        4
    };
    let rows = n.div_ceil(cols).max(1);
    let avail_h = (tile_h - pad * 2. - header_h - gap).max(68.);
    let max_per_row = (avail_h - gap * (rows.saturating_sub(1) as f32)) / rows as f32;
    let btn_h = max_per_row.clamp(72., 138.);
    (cols, btn_h)
}

/// Home Assistant live entity grid: spacious single-height Tile Card buttons in
/// a uniform grid, styled after Home Assistant's default dark theme.
fn home_assistant(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let status = ha::status();
    let tiles = &w.settings.ha_tiles;
    if tiles.is_empty() {
        let hint = match status {
            ha::HaStatus::Unconfigured => "Connect Home Assistant in the Home Assistant tab",
            ha::HaStatus::Error(_) => "Check your Home Assistant connection, then add entities",
            _ => "Add Home Assistant entities in the widget settings",
        };
        return empty(c, w.kind, hint).into_any_element();
    }

    let pad = (tile.0.min(tile.1) * 0.045).clamp(16., 28.);
    let gap = 16.;
    let header_h = 38.;
    let (cols, btn_h) = ha_grid_layout(tile.0, tile.1, tiles.len(), pad, gap, header_h);
    let tight = btn_h < 94.;
    let badge_sz = (btn_h * 0.54).clamp(40., 68.);
    let icon_sz = (badge_sz * 0.50).clamp(20., 34.);
    let name_sz = if tight { 20. } else { 25. };
    let state_sz = if tight { 16. } else { 19. };

    let header = div()
        .flex_none()
        .w_full()
        .h(c.px(header_h))
        .flex()
        .items_center()
        .gap(c.px(10.))
        .child(Icon::HomeAssistant.el(22. * c.scale, rgb(0x38bdf8)))
        .child(title(c, "Home Assistant"));

    let mut grid = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(c.px(gap));

    for chunk in tiles.chunks(cols) {
        let mut row_el = div()
            .flex_none()
            .w_full()
            .h(c.px(btn_h))
            .grid()
            .grid_cols(cols as u16)
            .gap(c.px(gap));
        for (i, t) in chunk.iter().enumerate() {
            let ent = ha::entity(&t.entity_id);
            let accent = if t.color != 0 {
                t.color
            } else if let Some(e) = &ent {
                e.accent_color()
            } else {
                ha::DEFAULT_ACTIVE_COLOR
            };
            let is_colored = ent.as_ref().is_some_and(|e| e.is_colored(t.color));
            let interactive = ent.as_ref().is_some_and(ha::HaEntity::is_interactive);
            let display_name = if !t.label.trim().is_empty() {
                t.label.clone()
            } else if let Some(e) = &ent {
                e.tile_name().to_string()
            } else {
                t.entity_id.clone()
            };
            let display_state = ent
                .as_ref()
                .map(ha::HaEntity::display_state)
                .unwrap_or_else(|| "Unavailable".into());

            // Neutral HA Tile Card surface; state color lives on the circular icon badge.
            let card_bg = rgb(0x1e1f23);
            let card_hover = rgb(0x282930);
            let card_border = if is_colored {
                rgba(0xffffff1a)
            } else {
                rgba(0xffffff11)
            };
            let badge_bg = if is_colored {
                tint_surface(0x1e1f23, accent, 0.24)
            } else {
                rgba(0xffffff14)
            };
            let icon_fg = if is_colored {
                rgb(accent)
            } else {
                rgb(0xa0a1ac)
            };

            let card_el = div()
                .id(SharedString::from(format!("ha-{}-{}-{i}", w.id, t.entity_id)))
                .size_full()
                .min_w_0()
                .px(c.px(if tight { 16. } else { 22. }))
                .rounded(c.px(18.))
                .bg(card_bg)
                .border_1()
                .border_color(card_border)
                .flex()
                .items_center()
                .gap(c.px(if tight { 14. } else { 18. }))
                .child(
                    div()
                        .flex_none()
                        .size(c.px(badge_sz))
                        .rounded_full()
                        .bg(badge_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::ha_entity(
                            ent.as_ref(),
                            icon_sz * c.scale,
                            icon_fg,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(c.px(3.))
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(c.font(name_sz))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf4f4f7))
                                .child(display_name),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(c.font(state_sz))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(rgb(0x9e9fa9))
                                .child(display_state),
                        ),
                );

            let tile_el = if c.interactive && interactive {
                let entity_id = t.entity_id.clone();
                card_el
                    .cursor_pointer()
                    .hover(move |d| d.bg(card_hover))
                    .on_click(move |_, window, _| {
                        ha::trigger(&entity_id, "");
                        window.refresh();
                    })
                    .into_any_element()
            } else {
                card_el.into_any_element()
            };
            row_el = row_el.child(tile_el);
        }
        grid = grid.child(row_el);
    }

    div()
        .size_full()
        .p(c.px(pad))
        .flex()
        .flex_col()
        .gap(c.px(gap))
        .child(header)
        .child(grid)
        .into_any_element()
}

struct AiProviderCard<'a> {
    title: &'static str,
    subtitle: String,
    pools: Vec<&'a ai_usage::UsageGroup>,
    reset_credits: Option<u32>,
}

/// Effective used percentage (`0.0..=100.0`) after accounting for disabled
/// windows and windows whose reset timestamp has already passed.
fn ai_effective_used(win: &ai_usage::UsageWindow, now_ts: i64) -> f32 {
    if win.disabled || win.resets_at.is_some_and(|at| at <= now_ts) {
        0.0
    } else {
        win.used_pct.clamp(0.0, 100.0)
    }
}

/// Bar fill fraction (`0.0..=1.0`) matching Patchwork's `MIN_FILL = 2%` sliver
/// so non-zero usage always remains visible.
fn ai_fill_fraction(win: &ai_usage::UsageWindow, now_ts: i64) -> f32 {
    let used = ai_effective_used(win, now_ts);
    if used > 0.0 {
        (used.max(2.0) / 100.0).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Semantic bar color matching Patchwork's thresholds (`>= 90%` danger,
/// `>= 70%` warning, `< 70%` healthy).
fn ai_bar_color(win: &ai_usage::UsageWindow, now_ts: i64) -> Rgba {
    if win.disabled {
        return rgba(0xffffff22);
    }
    let used = ai_effective_used(win, now_ts);
    if used >= 90.0 {
        rgb(0xe04848)
    } else if used >= 70.0 {
        rgb(0xf5b800)
    } else {
        rgb(0x34d399)
    }
}

fn ai_pct_color(win: &ai_usage::UsageWindow, now_ts: i64) -> Rgba {
    if win.disabled {
        return rgb(0x8e909c);
    }
    let used = ai_effective_used(win, now_ts);
    if used >= 90.0 {
        rgb(0xf87171)
    } else if used >= 70.0 {
        rgb(0xf5b800)
    } else {
        rgb(0xf4f4f7)
    }
}

fn ai_pct_label(win: &ai_usage::UsageWindow, now_ts: i64, with_used_suffix: bool) -> String {
    if win.disabled {
        "Paused".to_string()
    } else {
        let pct = ai_effective_used(win, now_ts).round().clamp(0., 100.) as u32;
        if with_used_suffix {
            format!("{pct}% used")
        } else {
            format!("{pct}%")
        }
    }
}

fn ai_flex_weighted(weight: f32) -> Div {
    let mut d = div().min_w_0().min_h_0();
    let s = d.style();
    s.flex_grow = Some(weight);
    s.flex_shrink = Some(1.0);
    s.flex_basis = Some(px(0.).into());
    d
}

fn ai_usage_preview(
    w: &Widget,
    c: &Ctx,
    tile: (f32, f32),
    cards: &[AiProviderCard<'_>],
    reset_credits: Option<u32>,
    now_ts: i64,
) -> AnyElement {
    let real_w = tile.0 * c.scale;
    let real_h = tile.1 * c.scale;
    let tiny = real_h < 70.;
    let pad = if tiny { 4. } else { 6. };
    let gap = if tiny { 3. } else { 4. };
    let show_widget_header = real_h >= 54.;
    let stacked = cards.len() > 1 && real_w < 240. && real_h > 110.;

    let card_rows = if stacked { cards.len() } else { 1 };
    let header_h = if show_widget_header { 13. } else { 0. };
    let avail_h = (real_h - 2. * pad - header_h - if show_widget_header { gap } else { 0. }).max(24.);
    let real_card_h = (avail_h - gap * (card_rows.saturating_sub(1) as f32)) / card_rows as f32;
    let tall_preview = real_card_h >= 96.;
    let compact_preview = real_card_h < 52.;

    let total_weight: f32 = cards.iter().map(|card| card.pools.len().max(1) as f32).sum();

    let mut root = div()
        .id(SharedString::from(format!("ai-usage-prev-{}", w.id)))
        .size_full()
        .overflow_hidden()
        .p(px(pad))
        .flex()
        .flex_col()
        .gap(px(gap));

    if show_widget_header {
        let mut hdr = div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .min_w_0()
                    .child(Icon::AiUsage.el(9., c.accent()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(9.))
                            .line_height(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.fg())
                            .child("AI Usage"),
                    ),
            );
        if real_w >= 190.
            && let Some(count) = reset_credits
        {
            hdr = hdr.child(
                div()
                    .flex_none()
                    .text_size(px(8.))
                    .line_height(px(10.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if count > 0 {
                        rgb(0x4ade80)
                    } else {
                        rgb(0x9e9fa9)
                    })
                    .child(match count {
                        0 => "0 resets".to_string(),
                        1 => "1 reset".to_string(),
                        n => format!("{n} resets"),
                    }),
            );
        }
        root = root.child(hdr);
    }

    let mut body = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .gap(px(gap));
    body = if stacked {
        body.flex_col()
    } else {
        body.flex_row()
    };

    for card in cards {
        let weight = card.pools.len().max(1) as f32;
        let card_w_est = if stacked {
            real_w - 2. * pad
        } else {
            (real_w - 2. * pad - gap * (cards.len().saturating_sub(1) as f32))
                * (weight / total_weight.max(1.))
        };
        let pool_w_est = card_w_est / card.pools.len().max(1) as f32;

        let mut card_el = if stacked {
            div().flex_1().min_h_0().w_full()
        } else {
            ai_flex_weighted(weight).h_full()
        };
        card_el = card_el
            .overflow_hidden()
            .px(px(if tall_preview { 8. } else { 6. }))
            .py(px(if tall_preview { 7. } else { 4. }))
            .rounded(px(6.))
            .bg(rgb(0x1b1c20))
            .border_1()
            .border_color(rgba(0xffffff12))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(if tall_preview { 5. } else { 2. }));

        if !compact_preview {
            let mut card_hdr = div()
                .flex_none()
                .w_full()
                .flex()
                .items_baseline()
                .justify_between()
                .gap(px(4.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(if tall_preview { 10. } else { 8.5 }))
                        .line_height(px(if tall_preview { 12. } else { 10. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xf4f4f7))
                        .child(card.title),
                );
            if !card.subtitle.is_empty() && card_w_est >= 85. {
                card_hdr = card_hdr.child(
                    div()
                        .flex_none()
                        .truncate()
                        .text_size(px(if tall_preview { 8.5 } else { 7.5 }))
                        .line_height(px(if tall_preview { 10. } else { 9. }))
                        .text_color(rgb(0x8e909c))
                        .child(card.subtitle.clone()),
                );
            }
            card_el = card_el.child(card_hdr);
        }

        let prev_pool_gap = if tall_preview { 8. } else { 6. };
        let mut pools_inner = div()
            .w_full()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(prev_pool_gap));

        for (pi, pool) in card.pools.iter().enumerate() {
            if pi > 0 {
                pools_inner = pools_inner.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .bg(rgba(0xffffff12)),
                );
            }

            let mut pcol = ai_flex_weighted(1.0)
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(if tall_preview { 5. } else { 2.5 }));

            if tall_preview {
                pcol = pcol.child(
                    div()
                        .flex_none()
                        .w_full()
                        .truncate()
                        .text_size(px(9.))
                        .line_height(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xd4d4dc))
                        .child(pool.name.clone()),
                );
                for win in &pool.windows {
                    let fill_frac = ai_fill_fraction(win, now_ts);
                    let active_reset = win.resets_at.filter(|&at| at > now_ts);
                    let cd = if win.disabled {
                        "Limit hit".to_string()
                    } else {
                        ai_usage::fmt_countdown(active_reset, now_ts)
                    };
                    pcol = pcol.child(
                        div()
                            .flex_none()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.5))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .gap(px(4.))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(8.))
                                                    .line_height(px(10.))
                                                    .text_color(rgb(0xbcbdc6))
                                                    .child(win.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(9.))
                                                    .line_height(px(10.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ai_pct_color(win, now_ts))
                                                    .child(ai_pct_label(
                                                        win,
                                                        now_ts,
                                                        pool_w_est >= 115.,
                                                    )),
                                            ),
                                    )
                                    .when(pool_w_est >= 115. && !cd.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_size(px(7.5))
                                                .line_height(px(10.))
                                                .text_color(rgb(0x8e909c))
                                                .child(cd),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(3.5))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(rgba(0xffffff14))
                                    .when(fill_frac > 0.005, |d| {
                                        d.child(
                                            div()
                                                .h_full()
                                                .w(relative(fill_frac))
                                                .rounded_full()
                                                .bg(ai_bar_color(win, now_ts)),
                                        )
                                    }),
                            ),
                    );
                }
            } else {
                // Compact single-row preview (2x1, 3x1, 1x1, catalog): show pool name + bars cleanly.
                let short_pool = if pool_w_est < 72. {
                    match pool.name.as_str() {
                        "Claude / GPT" => "Claude",
                        other => other,
                    }
                } else {
                    pool.name.as_str()
                };
                for (wi, win) in pool.windows.iter().enumerate() {
                    let fill_frac = ai_fill_fraction(win, now_ts);
                    let left_label = if wi == 0 {
                        short_pool.to_string()
                    } else if pool_w_est < 85. {
                        "Wk".to_string()
                    } else {
                        win.label.clone()
                    };
                    let pct_lbl = if win.disabled && pool_w_est < 85. {
                        "Paused".to_string()
                    } else {
                        ai_pct_label(win, now_ts, false)
                    };
                    pcol = pcol.child(
                        div()
                            .flex_none()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(7.5))
                                            .line_height(px(9.))
                                            .font_weight(if wi == 0 {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if wi == 0 {
                                                rgb(0xd4d4dc)
                                            } else {
                                                rgb(0x9e9fa9)
                                            })
                                            .child(left_label),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(7.5))
                                            .line_height(px(9.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ai_pct_color(win, now_ts))
                                            .child(pct_lbl),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(2.5))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(rgba(0xffffff14))
                                    .when(fill_frac > 0.005, |d| {
                                        d.child(
                                            div()
                                                .h_full()
                                                .w(relative(fill_frac))
                                                .rounded_full()
                                                .bg(ai_bar_color(win, now_ts)),
                                        )
                                    }),
                            ),
                    );
                }
            }

            pools_inner = pools_inner.child(pcol);
        }

        let pools_row = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .child(pools_inner);

        card_el = card_el.child(pools_row);
        body = body.child(card_el);
    }

    root.child(body).into_any_element()
}

fn ai_usage_widget(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let snap = ai_usage::snapshot();
    let s = &w.settings;

    let agy_pools: Vec<&ai_usage::UsageGroup> = if s.ai_show_antigravity {
        snap.groups
            .iter()
            .filter(|g| g.provider == ai_usage::ProviderKind::Antigravity)
            .collect()
    } else {
        Vec::new()
    };
    let codex_pools: Vec<&ai_usage::UsageGroup> = if s.ai_show_codex {
        snap.groups
            .iter()
            .filter(|g| g.provider == ai_usage::ProviderKind::Codex)
            .collect()
    } else {
        Vec::new()
    };

    let reset_credits = if s.ai_show_codex {
        snap.total_reset_credits()
    } else {
        None
    };

    let mut cards: Vec<AiProviderCard<'_>> = Vec::new();
    if !agy_pools.is_empty() {
        let subtitle = agy_pools
            .iter()
            .find_map(|g| g.plan.clone())
            .unwrap_or_default();
        cards.push(AiProviderCard {
            title: "Antigravity",
            subtitle,
            pools: agy_pools,
            reset_credits: None,
        });
    }
    if !codex_pools.is_empty() {
        let subtitle = codex_pools
            .iter()
            .find_map(|g| g.plan.clone())
            .unwrap_or_default();
        cards.push(AiProviderCard {
            title: "ChatGPT",
            subtitle,
            pools: codex_pools,
            reset_credits,
        });
    }

    let now_ts = c.now.timestamp();
    if (!c.interactive || c.scale < 0.55) && !cards.is_empty() {
        return ai_usage_preview(w, c, tile, &cards, reset_credits, now_ts);
    }

    let pad = if tile.1 < 420. { 14. } else { 24. };
    let gap = if tile.1 < 420. { 10. } else { 16. };
    let header_sz = if tile.1 < 420. { 19. } else { 24. };

    let mut header = div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(c.px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(c.px(9.))
                .min_w_0()
                .child(Icon::AiUsage.el(header_sz * 0.95 * c.scale, c.accent()))
                .child(
                    div()
                        .truncate()
                        .text_size(c.font(header_sz))
                        .line_height(c.font(header_sz * 1.15))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.fg())
                        .child("AI Usage"),
                )
                .when(snap.loading && !cards.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(c.font(header_sz * 0.72))
                            .line_height(c.font(header_sz * 0.9))
                            .text_color(c.dim())
                            .child("Refreshing…"),
                    )
                }),
        );

    if let Some(count) = reset_credits {
        let fg = if count > 0 {
            rgb(0x4ade80)
        } else {
            rgb(0x9e9fa9)
        };
        let label = if tile.0 < 950. {
            match count {
                0 => "0 resets".to_string(),
                1 => "1 reset".to_string(),
                n => format!("{n} resets"),
            }
        } else {
            match count {
                0 => "Usage resets: none".to_string(),
                1 => "Usage resets: 1 available".to_string(),
                n => format!("Usage resets: {n} available"),
            }
        };
        let reset_hdr_sz = if tile.1 < 420. { 14.5 } else { 18. };
        header = header.child(
            div()
                .flex_none()
                .text_size(c.font(reset_hdr_sz))
                .line_height(c.font(reset_hdr_sz * 1.15))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(label),
        );
    }

    let body: AnyElement = if !s.ai_show_antigravity && !s.ai_show_codex {
        empty(c, Kind::AiUsage, "Enable Antigravity or Codex in widget settings")
            .into_any_element()
    } else if cards.is_empty() {
        let hint = if snap.loading || snap.updated_at.is_none() {
            "Reading Antigravity & Codex usage…"
        } else if !snap.agy_found && !snap.codex_found {
            "Install and sign in to agy or codex CLI"
        } else {
            "Tap to retry fetching usage"
        };
        empty(c, Kind::AiUsage, hint).into_any_element()
    } else {
        // Stack cards vertically on 1x2 tall columns; otherwise arrange side-by-side
        // weighted by pool count (2:1 for Antigravity : ChatGPT) so every pool column
        // gets identical width and alignment.
        let stacked = cards.len() > 1 && tile.0 < 950. && tile.1 > 460.;
        let rows_n = if stacked { cards.len() } else { 1 };
        let total_weight: f32 = cards.iter().map(|card| card.pools.len().max(1) as f32).sum();
        let avail_w = tile.0 - 2. * pad - if stacked {
            0.
        } else {
            gap * (cards.len().saturating_sub(1) as f32)
        };
        let card_h =
            (tile.1 - 2. * pad - header_sz * 1.2 - gap - gap * (rows_n.saturating_sub(1) as f32))
                / rows_n as f32;

        let mut container = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .gap(c.px(gap));
        container = if stacked {
            container.flex_col()
        } else {
            container.flex_row()
        };

        for card in &cards {
            let weight = card.pools.len().max(1) as f32;
            let card_w = if stacked {
                avail_w
            } else {
                avail_w * (weight / total_weight.max(1.))
            };
            let pool_count = card.pools.len().max(1);
            let pool_w = card_w / pool_count as f32;

            let compact_card = pool_w < 320. || card_h < 220.;
            let tall_card = pool_w >= 460. && card_h >= 380.;
            let spacious_card = pool_w >= 460. && card_h >= 240.;
            let show_local_clock = pool_w >= 340. && card_h >= 190.;
            let show_footer = card_h >= 230.;

            let card_pad_x = if compact_card {
                14.
            } else if tall_card {
                28.
            } else {
                18.
            };
            let card_pad_y = if compact_card {
                10.
            } else if tall_card {
                24.
            } else {
                13.
            };
            let card_title_sz = if compact_card {
                16.
            } else if tall_card {
                28.
            } else if spacious_card {
                20.
            } else {
                18.
            };
            let tag_sz = if compact_card {
                12.5
            } else if tall_card {
                18.
            } else {
                14.
            };
            let pool_title_sz = if compact_card {
                13.5
            } else if tall_card {
                21.
            } else if spacious_card {
                15.5
            } else {
                14.5
            };
            let win_sz = if compact_card {
                13.5
            } else if tall_card {
                21.
            } else if spacious_card {
                16.5
            } else {
                15.
            };
            let pct_sz = if compact_card {
                15.
            } else if tall_card {
                32.
            } else if spacious_card {
                20.
            } else {
                17.
            };
            let reset_sz = if compact_card {
                12.5
            } else if tall_card {
                19.
            } else if spacious_card {
                15.
            } else {
                13.5
            };
            let bar_h = if compact_card {
                5.5
            } else if tall_card {
                12.
            } else if spacious_card {
                8.
            } else {
                6.5
            };

            let mut card_el = if stacked {
                div().flex_1().min_h_0().w_full()
            } else {
                ai_flex_weighted(weight).h_full()
            };
            card_el = card_el
                .overflow_hidden()
                .px(c.px(card_pad_x))
                .py(c.px(card_pad_y))
                .rounded(c.px(16.))
                .bg(rgb(0x1b1c20))
                .border_1()
                .border_color(rgba(0xffffff12))
                .flex()
                .flex_col()
                .justify_between()
                .gap(c.px(if compact_card {
                    6.
                } else if tall_card {
                    18.
                } else {
                    8.
                }))
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(c.px(8.))
                        .child(
                            div()
                                .truncate()
                                .text_size(c.font(card_title_sz))
                                .line_height(c.font(card_title_sz * 1.15))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf4f4f7))
                                .child(card.title),
                        )
                        .when(!card.subtitle.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .truncate()
                                    .text_size(c.font(tag_sz))
                                    .line_height(c.font(tag_sz * 1.15))
                                    .text_color(rgb(0x8e909c))
                                    .child(card.subtitle.clone()),
                            )
                        }),
                );

            let pool_gap = card_pad_x;
            let mut pools_inner = div()
                .w_full()
                .flex()
                .flex_row()
                .items_stretch()
                .gap(c.px(pool_gap));

            for (pi, pool) in card.pools.iter().enumerate() {
                if pi > 0 {
                    pools_inner = pools_inner.child(
                        div()
                            .flex_none()
                            .w(px(1.))
                            .bg(rgba(0xffffff12)),
                    );
                }

                let mut pool_col = ai_flex_weighted(1.0)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(c.px(if compact_card {
                        6.
                    } else if tall_card {
                        26.
                    } else {
                        9.
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .truncate()
                            .text_size(c.font(pool_title_sz))
                            .line_height(c.font(pool_title_sz * 1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xd4d4dc))
                            .child(pool.name.clone()),
                    );

                let show_used_word = pool_w >= 300.;
                for win in &pool.windows {
                    let fill_frac = ai_fill_fraction(win, now_ts);
                    let active_reset = win.resets_at.filter(|&at| at > now_ts);
                    let countdown = ai_usage::fmt_countdown(active_reset, now_ts);
                    let reset_text = if win.disabled {
                        "Weekly limit hit".to_string()
                    } else if countdown.is_empty() {
                        String::new()
                    } else if show_local_clock {
                        let local = ai_usage::fmt_reset_local(active_reset, c.now);
                        if local.is_empty() {
                            format!("Resets in {countdown}")
                        } else {
                            format!("{countdown} · {local}")
                        }
                    } else {
                        countdown
                    };

                    pool_col = pool_col.child(
                        div()
                            .flex_none()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(c.px(if compact_card {
                                4.
                            } else if tall_card {
                                10.
                            } else {
                                5.
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .w_full()
                                    .flex()
                                    .items_baseline()
                                    .justify_between()
                                    .gap(c.px(8.))
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_baseline()
                                            .gap(c.px(if tall_card { 12. } else { 7. }))
                                            .child(
                                                div()
                                                    .text_size(c.font(win_sz))
                                                    .line_height(c.font(pct_sz * 1.15))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(0xbcbdc6))
                                                    .child(win.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(c.font(pct_sz))
                                                    .line_height(c.font(pct_sz * 1.15))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ai_pct_color(win, now_ts))
                                                    .child(ai_pct_label(
                                                        win,
                                                        now_ts,
                                                        show_used_word,
                                                    )),
                                            ),
                                    )
                                    .when(!reset_text.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_size(c.font(reset_sz))
                                                .line_height(c.font(pct_sz * 1.15))
                                                .text_color(rgb(0x9e9fa9))
                                                .child(reset_text),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w_full()
                                    .h(c.px(bar_h))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(rgba(0xffffff14))
                                    .when(fill_frac > 0.005, |d| {
                                        d.child(
                                            div()
                                                .h_full()
                                                .w(relative(fill_frac))
                                                .rounded_full()
                                                .bg(ai_bar_color(win, now_ts)),
                                        )
                                    }),
                            ),
                    );
                }

                pools_inner = pools_inner.child(pool_col);
            }

            let pools_row = div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .child(pools_inner);

            card_el = card_el.child(pools_row);

            if show_footer {
                let narrow_footer = card_w < 320.;
                let (foot_text, foot_color) = if let Some(rc) = card.reset_credits {
                    let label = if narrow_footer {
                        match rc {
                            0 => "Resets · None".to_string(),
                            n => format!("Resets · {n} ready"),
                        }
                    } else {
                        match rc {
                            0 => "Usage resets · None available".to_string(),
                            1 => "Usage resets · 1 available".to_string(),
                            n => format!("Usage resets · {n} available"),
                        }
                    };
                    (label, if rc > 0 { rgb(0x4ade80) } else { rgb(0x8e909c) })
                } else {
                    let soonest = card
                        .pools
                        .iter()
                        .flat_map(|g| g.windows.iter())
                        .filter(|w| !w.disabled)
                        .filter_map(|w| w.resets_at.filter(|&at| at > now_ts))
                        .min();
                    let cd = ai_usage::fmt_countdown(soonest, now_ts);
                    let loc = ai_usage::fmt_reset_local(soonest, c.now);
                    let label = if narrow_footer {
                        if !cd.is_empty() {
                            format!("Next · {cd}")
                        } else {
                            "Active".to_string()
                        }
                    } else if !cd.is_empty() && !loc.is_empty() {
                        format!("Next reset · {cd} ({loc})")
                    } else if !cd.is_empty() {
                        format!("Next reset · {cd}")
                    } else {
                        "Active quota window".to_string()
                    };
                    (label, rgb(0x8e909c))
                };
                let foot_sz = if tall_card { 18. } else { reset_sz };
                card_el = card_el.child(
                    div()
                        .flex_none()
                        .pt(c.px(if tall_card { 14. } else { 7. }))
                        .border_t_1()
                        .border_color(rgba(0xffffff0f))
                        .truncate()
                        .text_size(c.font(foot_sz))
                        .line_height(c.font(foot_sz * 1.2))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(foot_color)
                        .child(foot_text),
                );
            }

            container = container.child(card_el);
        }
        container.into_any_element()
    };

    let root = div()
        .id(SharedString::from(format!("ai-usage-{}", w.id)))
        .size_full()
        .p(c.px(pad))
        .flex()
        .flex_col()
        .gap(c.px(gap))
        .child(header)
        .child(body);

    if c.interactive {
        root.cursor_pointer()
            .on_click(|_, window, _| {
                ai_usage::refresh_now();
                window.refresh();
            })
            .into_any_element()
    } else {
        root.into_any_element()
    }
}

fn standby(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let min_dim = tile.0.min(tile.1);
    let badge = (min_dim * 0.36).clamp(72., 156.);
    let icon_sz = badge * 0.48;
    let title_sz = (min_dim * 0.085).clamp(24., 44.);
    let sub_sz = (min_dim * 0.052).clamp(16., 26.);
    let gap = (min_dim * 0.045).clamp(10., 22.);
    let busy = c.interactive && crate::standby_busy();
    let accent_bg = rgba((c.theme.accent << 8) | if busy { 0x16 } else { 0x26 });
    let accent_ring = rgba((c.theme.accent << 8) | if busy { 0x33 } else { 0x5c });

    let el = div()
        .id(SharedString::from(format!("standby-{}", w.id)))
        .size_full()
        .p(c.px(24.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(c.px(gap))
        .child(
            div()
                .size(c.px(badge))
                .rounded_full()
                .bg(accent_bg)
                .border_2()
                .border_color(accent_ring)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::Power.el(icon_sz * c.scale, c.accent())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(c.px(4.))
                .child(
                    div()
                        .text_size(c.font(title_sz))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if busy { c.dim() } else { c.fg() })
                        .child(if busy {
                            "Entering standby…"
                        } else {
                            "Standby"
                        }),
                )
                .child(
                    div()
                        .text_size(c.font(sub_sz))
                        .text_color(c.dim())
                        .child(if busy {
                            "Powering off display"
                        } else {
                            "Tap to power off"
                        }),
                ),
        );

    if c.interactive {
        el.cursor_pointer()
            .hover(|d| d.bg(rgba(0xffffff12)))
            .on_click(|_, window, _| {
                crate::trigger_standby_from_edge();
                window.refresh();
            })
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

/// The full widget screen for one page, as shown on the Edge.
pub fn screen(layout: &Layout, page: usize, c: &Ctx) -> Div {
    let (sw, sh) = screen_size(layout.portrait);
    let mut root = div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(layout.theme.background));
    if !layout.wallpaper.is_empty() {
        root = root.child(
            div()
                .absolute()
                .size_full()
                .child(image(PathBuf::from(&layout.wallpaper), true)),
        );
    }
    if let Some(p) = layout.pages.get(page) {
        for w in &p.widgets {
            let (_, _, fw, fh) = rect(w.slot, w.size, layout.portrait);
            let gap = if w.kind.full_bleed() { 0. } else { GAP };
            let tile = (fw * sw - 2. * gap, fh * sh - 2. * gap);
            root = root.child(
                place(w.slot, w.size, layout.portrait, c.scale, gap).child(widget(w, c, tile)),
            );
        }
    }
    root
}
