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
pub fn place(slot: usize, size: Size, portrait: bool, scale: f32) -> Div {
    let (x, y, w, h) = rect(slot, size, portrait);
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .w(relative(w))
        .h(relative(h))
        .p(px(GAP * scale))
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
        .text_size(c.px(22.))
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
                .text_size(c.px(26.))
                .text_color(c.fg())
                .child(kind.name()),
        )
        .child(div().text_size(c.px(20.)).text_color(c.dim()).child(hint))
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
    let frame = div()
        .size_full()
        .rounded(c.px(18.))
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
                                .text_size(c.px(big))
                                .font_weight(FontWeight::BOLD)
                                .line_height(relative(1.))
                                .child(time),
                        )
                        .child(
                            div()
                                .text_size(c.px(big * 0.3))
                                .text_color(c.accent())
                                .child(suffix),
                        ),
                )
                .child(
                    div()
                        .mt(c.px(big * 0.12))
                        .text_size(c.px((big * 0.2).max(20.)))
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
                        .text_size(c.px(cell * 0.6))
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
                        .text_size(c.px(cell * 0.78))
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
                        .text_size(c.px((cell * 0.16).max(18.)))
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
                                                .text_size(c.px(ring * 0.22))
                                                .font_weight(FontWeight::BOLD)
                                                .child(
                                                    v.map(|v| format!("{v:.0}"))
                                                        .unwrap_or("—".into()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(c.px(ring * 0.09))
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
                                .text_size(c.px(icon * 0.5))
                                .child(app.name.chars().next().unwrap_or('?').to_string())
                                .into_any_element(),
                        })
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .truncate()
                                .text_size(c.px(20.))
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
                        .text_size(c.px(size))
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
                        .text_size(c.px(22.))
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
                                .text_size(c.px(17.))
                                .text_color(c.accent())
                                .truncate()
                                .child(n.app.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_size(c.px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(n.summary.clone()),
                        )
                        .child(
                            div()
                                .text_size(c.px(19.))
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
                .text_size(c.px(size))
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
                .text_size(c.px(size * 0.38))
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
    let art_size = if tall {
        (tile.0 - 48.).min(tile.1 * 0.55)
    } else {
        tile.1 - 48.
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
        .text_size(c.px(art_size * 0.35))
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
    let ctl = (tile.1 * 0.2).clamp(52., 96.);
    let (p1, p2, p3) = (l.player.clone(), l.player.clone(), l.player.clone());
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .gap(c.px(10.))
        .child(
            div()
                .text_size(c.px(34.))
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(l.title.clone()),
        )
        .child(
            div()
                .text_size(c.px(24.))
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
                .h(c.px(6.))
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
                .text_size(c.px(18.))
                .text_color(c.dim())
                .child(mmss(l.position))
                .child(mmss(l.length)),
        )
        .child(
            div()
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
    let body = div().size_full().p(c.px(24.)).flex().gap(c.px(28.));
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
                        .text_size(c.px(22.))
                        .child(name),
                )
                .child(bar)
                .child(
                    div()
                        .w(c.px(64.))
                        .text_right()
                        .text_size(c.px(20.))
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

/// Volume percentage at pointer height `y` on a vertical fader whose travel
/// spans `height` from `top` (top is 100%, bottom is 0%).
pub fn fader_percent(top: f32, height: f32, y: f32) -> u32 {
    let fraction = ((top + height - y) / height.max(1.)).clamp(0., 1.);
    (fraction * 100.).round() as u32
}

/// Apply a pointer position on a fader track to its channel's volume.
fn fader_apply(
    bounds: Bounds<Pixels>,
    inset: Pixels,
    y: Pixels,
    state: &crate::State,
    app: Option<u32>,
    window: &mut Window,
) {
    let top = f32::from(bounds.origin.y) + f32::from(inset);
    let height = f32::from(bounds.size.height) - 2. * f32::from(inset);
    let percent = fader_percent(top, height, f32::from(y));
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
    let step = -dy / height.max(60.) * 100.;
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
    let next = (current as f32 + step).round().clamp(0., 150.) as u32;
    if next == current {
        return;
    }
    crate::set_volume_optimistic(state, app, next);
    crate::live::set_volume(app, next);
    window.refresh();
}

/// Paint one detailed vertical fader: recessed slot, accent fill, tick marks and
/// a fader cap on the `fraction` (0..=1) line.
fn paint_fader(
    b: Bounds<Pixels>,
    fraction: f32,
    muted: bool,
    theme: Theme,
    scale: f32,
    compact: bool,
    win: &mut Window,
) {
    let unit = |v: f32| px(v * scale);
    let cx = b.center().x;
    let cap_h = unit(if compact { 18. } else { 24. });
    let track_w = unit(if compact { 14. } else { 20. });
    let travel = (b.size.height - cap_h).max(px(1.));
    let track = Bounds::new(
        point(cx - track_w / 2., b.origin.y + cap_h / 2.),
        size(track_w, travel),
    );
    let text = theme.text;
    // Recessed slot.
    win.paint_quad(fill(track, rgba((text << 8) | 0x24)).corner_radii(track_w / 2.));
    // Tick marks beside the slot: one per 5%, longer at each quarter.
    for i in 0..=20 {
        let f = i as f32 / 20.;
        let y = track.origin.y + travel * (1. - f);
        let major = i % 5 == 0;
        let len = unit(if major {
            if compact { 8. } else { 12. }
        } else if compact {
            4.
        } else {
            6.
        });
        let mut p = PathBuilder::stroke(unit(if major { 1.8 } else { 1.2 }));
        p.move_to(point(track.origin.x - len, y));
        p.line_to(point(track.origin.x, y));
        p.move_to(point(track.origin.x + track_w, y));
        p.line_to(point(track.origin.x + track_w + len, y));
        if let Ok(path) = p.build() {
            win.paint_path(path, rgba((text << 8) | if major { 0x99 } else { 0x55 }));
        }
    }
    // Filled part from the bottom up to the cap.
    let cap_y = track.origin.y + travel * (1. - fraction.clamp(0., 1.));
    let fill_h = track.origin.y + track.size.height - cap_y;
    let fill_color = if muted {
        rgba((text << 8) | 0x44)
    } else {
        Rgba {
            a: 0.92,
            ..rgb(theme.accent)
        }
    };
    if fill_h > px(0.5) {
        let radius = px((f32::from(fill_h) / 2.)
            .min(f32::from(track_w) / 2.)
            .max(0.));
        win.paint_quad(
            fill(
                Bounds::new(point(track.origin.x, cap_y), size(track_w, fill_h)),
                fill_color,
            )
            .corner_radii(radius),
        );
    }
    // Fader cap with grip ribs.
    let cap_w = unit(if compact { 44. } else { 58. });
    let cap = Bounds::new(
        point(cx - cap_w / 2., cap_y - cap_h / 2.),
        size(cap_w, cap_h),
    );
    let cap_color = if muted {
        rgba((text << 8) | 0x66)
    } else {
        rgb(theme.accent)
    };
    win.paint_quad(
        fill(cap, cap_color)
            .corner_radii(cap_h / 2.)
            .border_widths(unit(1.5))
            .border_color(rgba(0x00000099)),
    );
    let grip = if muted {
        rgba((text << 8) | 0x99)
    } else {
        rgba(0x00000080)
    };
    for dy in [-0.2f32, 0., 0.2] {
        let gy = cap.center().y + cap_h * dy;
        let half = cap_w * 0.22;
        let mut p = PathBuilder::stroke(unit(1.8));
        p.move_to(point(cap.center().x - half, gy));
        p.line_to(point(cap.center().x + half, gy));
        if let Ok(path) = p.build() {
            win.paint_path(path, grip);
        }
    }
}

/// A mixer channel: the system output or one app's audio stream.
struct Channel {
    app: Option<u32>,
    name: String,
    icon: String,
    volume: u32,
    muted: bool,
}

/// Interactive vertical fader track for one channel. Tapping sets the level at
/// the touch point; dragging with a mouse follows the pointer.
fn fader_lane(
    w: &Widget,
    c: &Ctx,
    ch: &Channel,
    n: usize,
    fraction: f32,
    inset: Pixels,
    compact: bool,
) -> AnyElement {
    let theme = c.theme;
    let scale = c.scale;
    let muted = ch.muted;
    let app = ch.app;
    let dragging = Rc::new(Cell::new(false));
    if !c.interactive {
        return div()
            .relative()
            .flex_1()
            .h_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, win, _| {
                        paint_fader(b, fraction, muted, theme, scale, compact, win);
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
    div()
        .id(SharedString::from(format!("vfader-{}-{n}", w.id)))
        .relative()
        .flex_1()
        .h_full()
        .cursor_pointer()
        .child(
            canvas(
                move |b, _, _| {
                    prepaint_bounds.set(b);
                },
                move |b, _, win, _| {
                    paint_fader(b, fraction, muted, theme, scale, compact, win);
                    win.on_mouse_event(move |e: &MouseMoveEvent, phase, win, _cx| {
                        if phase == DispatchPhase::Bubble
                            && dragging_move.get()
                            && e.dragging()
                            && let Some(state) = &state_move
                        {
                            fader_apply(b, inset, e.position.y, state, app, win);
                        }
                    });
                    win.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                        if phase == DispatchPhase::Bubble && dragging_up.get() {
                            dragging_up.set(false);
                        }
                    });
                },
            )
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, win, _cx| {
            dragging_down.set(true);
            if let Some(state) = &state_down {
                fader_apply(bounds_down.get(), inset, e.position.y, state, app, win);
            }
        })
        // Vertical touch drags arrive as pans (scroll deltas); wheel input too.
        // Slide the fader by that distance so dragging a fader works by touch.
        .on_scroll(move |e: &ScrollEvent, window, _cx| {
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

/// Channel strip: icon and name, percentage readout, fader, mute button.
fn channel_strip(
    w: &Widget,
    c: &Ctx,
    ch: &Channel,
    n: usize,
    compact: bool,
    strip_w: f32,
) -> AnyElement {
    let theme = c.theme;
    let fg = c.fg();
    let dim = c.dim();
    let icon_sz = if compact { 24. } else { 34. };
    let name_text = if ch.name.is_empty() {
        "App".to_string()
    } else {
        ch.name.clone()
    };
    let icon_el: AnyElement = match ch.app {
        None => (if ch.muted {
            Icon::VolumeMute
        } else {
            Icon::Volume
        })
        .el(icon_sz, if ch.muted { dim } else { c.accent() })
        .into_any_element(),
        Some(_) => match feeds::icon(&ch.icon) {
            Some(p) => img(p).size(c.px(icon_sz * 0.92)).into_any_element(),
            None => Icon::Music
                .el(icon_sz, if ch.muted { dim } else { fg })
                .into_any_element(),
        },
    };
    let cap = if compact { 18. } else { 24. };
    let inset = c.px(cap / 2.);
    let fraction = (ch.volume as f32 / 100.).clamp(0., 1.);
    let scale_fs = if compact { 11. } else { 14. };
    let lpad = (inset - c.px(scale_fs * 0.6)).max(px(0.));
    let labels = div()
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .items_end()
        .pr(c.px(4.))
        .pt(lpad)
        .pb(lpad)
        .text_size(c.px(scale_fs))
        .text_color(dim)
        .child("100")
        .child("75")
        .child("50")
        .child("25")
        .child("0");
    let fader = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .gap(c.px(2.))
        .child(labels)
        .child(fader_lane(w, c, ch, n, fraction, inset, compact));
    let state_mute = c.state.clone();
    let app = ch.app;
    let mute_btn = button(
        c,
        format!("vfmute-{}-{n}", w.id),
        if ch.muted {
            Icon::VolumeMute
        } else {
            Icon::Volume
        },
        if compact { 32. } else { 44. },
        move || {
            if let Some(state) = &state_mute {
                crate::toggle_mute_optimistic(state, app);
            }
            crate::live::toggle_mute(app);
        },
    );
    let value = div()
        .text_size(c.px(if compact { 19. } else { 28. }))
        .font_weight(FontWeight::BOLD)
        .line_height(relative(1.))
        .text_color(if ch.muted { dim } else { c.accent() })
        .child(if ch.muted {
            "Muted".to_string()
        } else {
            format!("{}%", ch.volume)
        });
    let mut strip = div()
        .w(c.px(strip_w))
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(c.px(if compact { 6. } else { 10. }))
        .p(c.px(if compact { 8. } else { 12. }))
        .rounded(c.px(14.))
        .bg(rgba((theme.text << 8) | 0x0d));
    if compact {
        strip = strip.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(c.px(6.))
                .child(icon_el)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(c.px(16.))
                        .text_color(if ch.muted { dim } else { fg })
                        .child(name_text),
                ),
        );
    } else {
        strip = strip.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(c.px(4.))
                .child(icon_el)
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_center()
                        .text_size(c.px(20.))
                        .text_color(if ch.muted { dim } else { fg })
                        .child(name_text),
                ),
        );
    }
    strip = strip.child(value).child(fader).child(mute_btn);
    strip.into_any_element()
}

/// Volume mixer rendered as vertical faders, with a now-playing header and
/// play/pause transport.
fn vfaders(w: &Widget, c: &Ctx, tile: (f32, f32)) -> AnyElement {
    let l = c.live;
    let compact = tile.1 < 520.;
    let pad = if compact { 16. } else { 24. };
    let gap = if compact { 10. } else { 16. };
    let ctl = if compact {
        38.
    } else {
        (tile.1 * 0.085).clamp(46., 60.)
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
    let play_btn = button(
        c,
        format!("vfplay-{}", w.id),
        if l.playing { Icon::Pause } else { Icon::Play },
        ctl,
        move || {
            if let Some(state) = &state_play {
                crate::toggle_play_optimistic(state);
            }
            crate::live::media(p2.clone(), "PlayPause");
        },
    );
    let prev_btn = button(
        c,
        format!("vfprev-{}", w.id),
        Icon::Prev,
        ctl * 0.78,
        move || crate::live::media(p1.clone(), "Previous"),
    );
    let next_btn = button(
        c,
        format!("vfnext-{}", w.id),
        Icon::Next,
        ctl * 0.78,
        move || crate::live::media(p3.clone(), "Next"),
    );
    let mut header = div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(c.px(if compact { 8. } else { 12. }))
        .child(Icon::Faders.el(if compact { 26. } else { 32. }, c.accent()))
        .child(title(c, "Volume Mixer"))
        .child(div().flex_1());
    if !compact {
        header = header.child(match l.art.clone() {
            Some(p) => img(p)
                .flex_none()
                .size(c.px(52.))
                .rounded(c.px(10.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .flex_none()
                .size(c.px(52.))
                .rounded(c.px(10.))
                .bg(c.faint())
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::Music.el(26., c.dim()))
                .into_any_element(),
        });
    }
    let mut info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_end()
        .gap(c.px(2.))
        .child(
            div()
                .w_full()
                .truncate()
                .text_right()
                .text_size(c.px(if compact { 18. } else { 24. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if has_media { c.fg() } else { c.dim() })
                .child(now_title),
        );
    if !compact && !now_artist.is_empty() {
        info = info.child(
            div()
                .w_full()
                .truncate()
                .text_right()
                .text_size(c.px(17.))
                .text_color(c.dim())
                .child(now_artist),
        );
    }
    header = header.child(info).child(
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(c.px(if compact { 8. } else { 12. }))
            .child(prev_btn)
            .child(play_btn)
            .child(next_btn),
    );

    let mut channels: Vec<Channel> = vec![Channel {
        app: None,
        name: "Output".into(),
        icon: String::new(),
        volume: l.volume,
        muted: l.muted,
    }];
    for a in &l.apps {
        channels.push(Channel {
            app: Some(a.index),
            name: a.name.clone(),
            icon: a.icon.clone(),
            volume: a.volume,
            muted: a.muted,
        });
    }
    let inner_w = tile.0 - 2. * pad;
    let bank_gap = if compact { 8. } else { 12. };
    let strip_min = if compact { 178. } else { 172. };
    let max_strip = if compact { 250. } else { 300. };
    let fit = (((inner_w + bank_gap) / (strip_min + bank_gap)).floor() as usize).max(1);
    let shown = channels.len().min(fit);
    let extra = channels.len() - shown;
    let extra_w = if extra > 0 { 64. + bank_gap } else { 0. };
    let strip_w = ((inner_w - extra_w - bank_gap * (shown as f32 - 1.)).max(100.) / shown as f32)
        .min(max_strip);
    let mut bank = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_stretch()
        .justify_center()
        .gap(c.px(bank_gap));
    for (n, ch) in channels.iter().take(shown).enumerate() {
        bank = bank.child(channel_strip(w, c, ch, n, compact, strip_w));
    }
    if extra > 0 {
        bank = bank.child(
            div()
                .w(c.px(64.))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(c.px(2.))
                .child(
                    div()
                        .text_size(c.px(if compact { 18. } else { 24. }))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.dim())
                        .child(format!("+{extra}")),
                )
                .child(
                    div()
                        .text_size(c.px(if compact { 12. } else { 14. }))
                        .text_color(c.dim())
                        .child("more"),
                ),
        );
    }
    div()
        .size_full()
        .p(c.px(pad))
        .flex()
        .flex_col()
        .gap(c.px(gap))
        .child(header)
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
                        .text_size(c.px(22.))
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
            let tile = (fw * sw - 2. * GAP, fh * sh - 2. * GAP);
            root = root
                .child(place(w.slot, w.size, layout.portrait, c.scale).child(widget(w, c, tile)));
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
