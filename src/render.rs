//! Widget rendering shared by the editor preview and the Edge display surface.
use crate::{
    feeds,
    icons::{self, Icon},
    live::Live,
    widgets::{Kind, Layout, ROWS, SLOTS, Sensor, Size, Theme, Widget, cells},
};
use chrono::{DateTime, Local, Timelike};
use gpui::{prelude::*, *};
use std::path::PathBuf;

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
