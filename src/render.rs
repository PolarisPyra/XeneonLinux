//! Widget rendering shared by the editor preview and the Edge display surface.
use crate::{
    feeds,
    icons::{self, Icon},
    live::Live,
    widgets::{Kind, Layout, ROWS, SLOTS, Sensor, Size, Theme, Widget, cells},
};
use chrono::{DateTime, Local, Timelike};
use gpui::{prelude::*, *};
use std::{cell::Cell, path::PathBuf, rc::Rc};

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
    let n = cells(slot, size).map(|c| c.len()).unwrap_or(1) as f32;
    if portrait {
        (0., slot as f32 / SLOTS as f32, 1., n / SLOTS as f32)
    } else {
        let (w, h) = size.cells();
        (
            (slot / ROWS) as f32 / 3.,
            (slot % ROWS) as f32 / 2.,
            w as f32 / 3.,
            h as f32 / 2.,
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
    let l = c.live;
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
        .child(match l.art.clone() {
            Some(p) => image(p, true).into_any_element(),
            None => Icon::Music.el(art_size * 0.35, c.dim()).into_any_element(),
        });
    let progress = if l.length > 0. {
        (l.position / l.length).clamp(0., 1.)
    } else {
        0.
    };
    let mmss = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
    let (p1, p2, p3) = (l.player.clone(), l.player.clone(), l.player.clone());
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
                .child(l.title.clone()),
        )
        .child(
            div()
                .text_size(c.font(f_artist))
                .line_height(relative(line))
                .text_color(c.dim())
                .truncate()
                .child(if l.album.is_empty() {
                    l.artist.clone()
                } else {
                    format!("{} — {}", l.artist, l.album)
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
                .child(mmss(l.position))
                .child(mmss(l.length)),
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
                    if l.playing { Icon::Pause } else { Icon::Play },
                    ctl,
                    {
                        let state = c.state.clone();
                        move || {
                            if let Some(state) = &state {
                                crate::toggle_play_optimistic(state);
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

/// Viper Mixer palette: dark chrome, flat sections, thin dividers, amber level
/// accents and a green "playing" indicator.
const V_BG: u32 = 0x0f0f10;
const V_HEAD_TOP: u32 = 0x2c2c2f;
const V_HEAD_BOT: u32 = 0x252527;
const V_FADER: u32 = 0x29292b;
const V_LINE: u32 = 0x1b1b1d;
const V_TEXT: u32 = 0xdedee0;
const V_TEXT2: u32 = 0xa9a9ae;
const V_DIM: u32 = 0x707076;
const V_AMBER: u32 = 0xf5a524;
const V_GREEN: u32 = 0x3dd68c;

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

/// Paint one channel fader in the style of Viper Mixer: a column of amber LED
/// dots on the left, a dark recessed groove with a glossy amber fill, a ribbed
/// metallic cap, and a split guide line on the right.
fn paint_fader(b: Bounds<Pixels>, fraction: f32, muted: bool, win: &mut Window) {
    let h = f32::from(b.size.height);
    if h <= 1. {
        return;
    }
    let k = fader_scale(h);
    let ox = f32::from(b.origin.x);
    let oy = f32::from(b.origin.y);
    let cx = ox + f32::from(b.size.width) / 2.;

    let (groove_top_offset, groove_h, cap_h) = fader_geometry(h);
    let groove_top = oy + groove_top_offset;
    let groove_bottom = groove_top + groove_h;
    let cap_w = FADER_CAP_W * k;
    // The cap stays inside the groove, flush with its top at full volume.
    let cap_cy = groove_top + cap_h / 2. + fader_travel(h) * (1. - fraction.clamp(0., 1.));
    let cap_top = cap_cy - cap_h / 2.;

    // 1. Guide line right of the groove, broken a little past halfway down.
    let gx = cx + 25.5 * k;
    let gw = 2. * k;
    let gtop = groove_top;
    let gbot = groove_bottom;
    let gap_c = groove_top + 0.548 * groove_h;
    let gap_h = 6. * k;
    let guide = rgba(0x47474bff);
    paint_rect(
        gx - gw / 2.,
        gtop,
        gw,
        (gap_c - gap_h / 2. - gtop).max(0.),
        guide,
        win,
    );
    paint_rect(
        gx - gw / 2.,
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
    let groove_w = 7. * k;
    let groove = Bounds::new(
        point(px(cx - groove_w / 2.), px(groove_top)),
        size(px(groove_w), px(groove_h)),
    );
    win.paint_quad(fill(groove, rgba(0x47474aff)).corner_radii(px(groove_w / 2.)));
    let inner_w = groove_w - 2. * k;
    let inner = Bounds::new(
        point(px(cx - inner_w / 2.), px(groove_top + 1. * k)),
        size(px(inner_w), px((groove_h - 2. * k).max(0.))),
    );
    win.paint_quad(fill(inner, rgb(0x141415)).corner_radii(px(inner_w / 2.)));

    // 4. Glossy amber level fill from the cap down to the groove's foot.
    let fill_top = cap_cy;
    let fill_h = groove_bottom - 2. * k - fill_top;
    if fill_h > 0.5 {
        let (edge, mid, core) = if muted {
            (0x3c3c40ff, 0x5a5a60ff, 0x8a8a90ff)
        } else {
            (0x8a4a12ff, 0xc2661aff, 0xffc27aff)
        };
        let layers = [(1.0, edge), (0.66, mid), (0.30, core)];
        for (w, color) in layers {
            let lw = inner_w * w;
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
/// button: a dark raised disc that turns amber-outlined when active (muted).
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
            linear_color_stop(rgb(0x3b2d11), 0.),
            linear_color_stop(rgb(0x1d1709), 1.),
        )
    } else {
        linear_gradient(
            180.,
            linear_color_stop(rgb(0x414145), 0.),
            linear_color_stop(rgb(0x28282c), 1.),
        )
    };
    let border = if active { rgb(V_AMBER) } else { rgb(0x151517) };
    let icon_color = if active { rgb(V_AMBER) } else { rgb(0xcfcfd3) };
    let el = div()
        .id(SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(unit(size))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .shadow(vec![
            BoxShadow::new(px(0.), unit(size * 0.04), rgba(0x000000a0).into())
                .blur_radius(unit(size * 0.08)),
            BoxShadow::new(px(0.), unit(-size * 0.015), rgba(0xffffff14).into())
                .blur_radius(unit(size * 0.03)),
        ])
        .child(icon.el(size * c.scale * 0.44, icon_color));
    if c.interactive && enabled {
        el.cursor_pointer()
            .hover(|d| d.border_color(rgb(0x4a4a50)))
            .on_click(move |_, window, _| {
                f();
                window.refresh();
            })
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

/// Rounded toolbar button after Viper Mixer's top-bar buttons: a dark gradient
/// chip with a hairline border, outlined in amber when active.
fn toolbar_button(
    c: &Ctx,
    id: String,
    icon: Icon,
    w: f32,
    h: f32,
    active: bool,
    f: impl Fn() + 'static,
) -> AnyElement {
    let bg = if active {
        linear_gradient(
            180.,
            linear_color_stop(rgb(0x35290f), 0.),
            linear_color_stop(rgb(0x1e1809), 1.),
        )
    } else {
        linear_gradient(
            180.,
            linear_color_stop(rgb(0x313134), 0.),
            linear_color_stop(rgb(0x202023), 1.),
        )
    };
    let border = if active { rgb(V_AMBER) } else { rgb(0x3a3a3e) };
    let icon_color = if active { rgb(V_AMBER) } else { rgb(0xd2d2d6) };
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
        .border_1()
        .border_color(border)
        .child(icon.el(h * c.scale * 0.42, icon_color));
    if c.interactive {
        el.cursor_pointer()
            .hover(|d| d.border_color(rgb(0x55555c)))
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
                    vtext(V_AMBER)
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
    let (p1, p2, p3) = (l.player.clone(), l.player.clone(), l.player.clone());
    let has_media = !l.title.is_empty();
    let now_title = if has_media {
        l.title.clone()
    } else {
        "No active media".to_string()
    };
    let now_artist = if l.album.is_empty() {
        l.artist.clone()
    } else {
        format!("{} — {}", l.artist, l.album)
    };
    let state_play = c.state.clone();
    let play_btn = toolbar_button(
        c,
        format!("vfplay-{}", w.id),
        if l.playing { Icon::Pause } else { Icon::Play },
        bh + if tight { 8. } else { 14. },
        bh,
        l.playing,
        move || {
            if let Some(state) = &state_play {
                crate::toggle_play_optimistic(state);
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
        false,
        move || crate::live::media(p1.clone(), "Previous"),
    );
    let next_btn = toolbar_button(
        c,
        format!("vfnext-{}", w.id),
        Icon::Next,
        bh + if tight { 2. } else { 4. },
        bh,
        false,
        move || crate::live::media(p3.clone(), "Next"),
    );
    let art = match l.art.clone() {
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
    let mut info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_start()
        .gap(c.px(2.))
        .child(
            div()
                .w_full()
                .truncate()
                .text_left()
                .text_size(c.font(f_track))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if has_media {
                    vtext(V_TEXT)
                } else {
                    vtext(V_DIM)
                })
                .child(now_title),
        );
    if !now_artist.is_empty() && !tight {
        info = info.child(
            div()
                .w_full()
                .truncate()
                .text_left()
                .text_size(c.font(f_artist))
                .text_color(vtext(0x8a8a90))
                .child(now_artist),
        );
    }
    // Status pill, like Viper's accent-outlined PipeWire chip.
    let (pill_label, pill_color, pill_bg) = if !has_media {
        ("Idle", 0x8a8a90u32, 0x1b1b1eu32)
    } else if l.playing {
        ("Playing", V_GREEN, 0x12261c)
    } else {
        ("Paused", 0x8a8a90, 0x1b1b1e)
    };
    let pill = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(c.px(7.))
        .h(c.px(bh * 0.72))
        .px(c.px(if compact { 8. } else { 12. }))
        .rounded(c.px(7.))
        .bg(rgb(pill_bg))
        .border_1()
        .border_color(rgb(pill_color))
        .child(
            div()
                .flex_none()
                .size(c.px(if compact { 6. } else { 8. }))
                .rounded_full()
                .bg(rgb(pill_color)),
        )
        .child(
            div()
                .text_size(c.font(if compact { 12. } else { 15. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pill_color))
                .child(pill_label),
        );
    let area_w = if tight {
        (tile.0 * 0.5).clamp(150., 300.)
    } else if compact {
        (tile.0 * 0.56).clamp(210., 420.)
    } else {
        (tile.0 * 0.52).clamp(380., 680.)
    };
    let mut playback = div()
        .flex_none()
        .w(c.px(area_w))
        .flex()
        .items_center()
        .justify_end()
        .gap(c.px(if compact { 8. } else { 12. }))
        .child(art)
        .child(info);
    if !compact {
        playback = playback.child(pill);
    }
    playback = playback.child(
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

#[cfg(test)]
mod tests {
    use super::fader_percent;

    #[test]
    fn fader_maps_pointer_height_to_percent() {
        assert_eq!(fader_percent(100., 200., 300.), 0);
        assert_eq!(fader_percent(100., 200., 100.), 100);
        assert_eq!(fader_percent(100., 200., 200.), 50);
        assert_eq!(fader_percent(100., 200., 150.), 75);
        assert_eq!(fader_percent(100., 200., 250.), 25);
        // Clamped above the top and below the bottom.
        assert_eq!(fader_percent(100., 200., 0.), 100);
        assert_eq!(fader_percent(100., 200., 900.), 0);
    }
}
