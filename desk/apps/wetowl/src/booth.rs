//! The booth, laid out as rekordbox lays out its PERFORMANCE mode (2 Deck Horizontal): a bar
//! on top, the two enlarged waveforms across the whole width, the two decks under them with
//! a narrow mixer between, the crossfader and the master in a strip, the browser filling the
//! rest. The egui Desk's Club layout (apps/wetowl-desk/src/club.rs), ported.
//!
//! Two looks, one layout: rekordbox's own greys, or Lumen's palette (light or dark). The
//! decks' lights (PLAY green, CUE orange, MASTER, the hot cues' colours) are the same in both.
use std::cell::Cell;

use gpui::{
    AnyElement, Bounds, BorderStyle, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, SharedString, Stateful, Window, canvas, div,
    fill, point, prelude::*, px, quad, rgb, size,
};
use lumen_ui::theme::{self, Mode, pal};
use wo_deskcore::{LaneWave, RbBin, Snapshot, XfSide};

use crate::{SharedDesk, WetOwl, lock};

// the waveform's 3 bands, as rekordbox's
const LOW: u32 = 0x1F5BE0;
const MID: u32 = 0xD0912F;
const HIGH: u32 = 0xF0E6D2;
const BAR_ONE: u32 = 0xE5202A;

// the decks' lights, in both looks
const LIT: u32 = 0x1C70DE;
const PLAY: u32 = 0x2EC16B;
const CUE: u32 = 0xE59A3E;
const MASTER: u32 = 0xE8822A;
const HOT: u32 = 0xE5202A;
const HOT_CUES: [u32; 8] = [0xD83C6E, 0x3C8CD2, 0x78B450, 0x8C5CD2, 0x28A064, 0xD2643C, 0xD2B43C, 0x3CB4C8];

/// The gap between rekordbox's panels: a hairline.
const G: f32 = 3.0;

/// The booth's greys: rekordbox's own, or Lumen's palette.
#[derive(Clone, Copy)]
struct Look {
    ground: u32,
    panel: u32,
    raised: u32,
    line: u32,
    text: u32,
    muted: u32,
    lane: u32,
    dark: bool,
}

fn look() -> Look {
    if theme::mode() == Mode::Rekordbox {
        return Look { ground: 0x0E0E0F, panel: 0x1B1B1D, raised: 0x262628, line: 0x323234, text: 0xE8E8EA, muted: 0xA0A0A6, lane: 0x050506, dark: true };
    }
    let p = pal();
    if p.dark {
        Look { ground: p.window_bg, panel: p.sidebar_bg, raised: 0x3a3a3e, line: 0x48484c, text: p.text, muted: p.text_dim, lane: 0x101012, dark: true }
    } else {
        Look { ground: p.window_bg, panel: p.sidebar_bg, raised: 0xe4e4e8, line: 0xcfcfd4, text: p.text, muted: p.text_dim, lane: 0x18181b, dark: false }
    }
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

fn c_a(v: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(v).into();
    h.a = a;
    h
}

/// `a` towards `b` by `k`.
fn mix(a: u32, b: u32, k: f32) -> u32 {
    let ch = |v: u32, s: u32| ((v >> s) & 0xff) as f32;
    let m = |s: u32| ((ch(a, s) + (ch(b, s) - ch(a, s)) * k).round().clamp(0., 255.) as u32) << s;
    m(16) | m(8) | m(0)
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn mono() -> SharedString {
    "monospace".into()
}

// ---- what a press holds across frames ----

#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// A knob: its key, where the pointer went down, the value then.
    Knob(u32, f32, f32),
    /// A fader or the crossfader, by key.
    Slide(u32),
    /// The jog ring of a deck, the pointer's angle last.
    Jog(usize, f32),
    /// CUE held on a deck.
    Cue(usize),
}

thread_local! {
    static HELD: Cell<Option<Held>> = const { Cell::new(None) };
}

/// Lets go whatever the left button held, wherever it comes up (one handler for the booth).
fn release_all(desk: SharedDesk, window: &mut Window) {
    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
        if !phase.bubble() || e.button != MouseButton::Left {
            return;
        }
        match HELD.take() {
            Some(Held::Jog(d, _)) => lock(&desk).scratch(d, false),
            Some(Held::Cue(d)) => lock(&desk).cue_up(d),
            Some(_) => {}
            None => return,
        }
        window.refresh();
    });
}

// ---- the parts ----

/// A small flat button the rekordbox way: dark, its word light; lit, filled in `lit`.
fn button(id: impl Into<gpui::ElementId>, word: impl Into<SharedString>, on: bool, lit: u32, l: Look) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(4.))
        .h(px(18.))
        .rounded(px(2.))
        .border_1()
        .border_color(c(if on { lit } else { l.line }))
        .bg(c(if on { lit } else { l.raised }))
        .text_size(px(9.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(if on { 0xffffff } else { l.text }))
        .when(!on, |d| d.hover(|s| s.bg(c(mix(l.raised, l.text, 0.08)))))
        .whitespace_nowrap()
        .child(word.into())
}

fn panel(l: Look) -> Div {
    div().bg(c(l.panel)).border_1().border_color(c(l.line)).rounded(px(2.))
}

fn words(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div().text_size(px(size)).text_color(c(color)).whitespace_nowrap().child(s.into())
}

/// A ring of `r` about `ctr`.
fn ring(window: &mut Window, ctr: Point<Pixels>, r: f32, width: f32, color: Hsla) {
    let b = Bounds::new(point(ctr.x - px(r), ctr.y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(quad(b, px(r), gpui::transparent_black(), px(width), color, BorderStyle::Solid));
}

fn disc(window: &mut Window, ctr: Point<Pixels>, r: f32, color: Hsla) {
    let b = Bounds::new(point(ctr.x - px(r), ctr.y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(fill(b, color).corner_radii(px(r)));
}

/// An arc about `ctr` from `a0` to `a1` degrees (0 = right, clockwise).
fn arc(window: &mut Window, ctr: Point<Pixels>, r: f32, a0: f32, a1: f32, width: f32, color: Hsla) {
    let n = (((a1 - a0).abs() / 270.0) * 24.0).ceil().max(2.0) as usize;
    let mut pb = PathBuilder::stroke(px(width));
    for i in 0..=n {
        let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
        let p = point(ctr.x + px(r * a.cos()), ctr.y + px(r * a.sin()));
        if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// A small knob: an arc, a pointer; dragged up and down, a double-click back to its rest.
fn knob(key: u32, v: f32, bipolar: bool, rest: f32, l: Look, set: impl Fn(f32) + Clone + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let ctr = b.center();
            let rr = 9.0;
            arc(window, ctr, rr + 2.5, 135.0, 405.0, 2.0, c(l.line));
            let at = 135.0 + 270.0 * v.clamp(0.0, 1.0);
            if bipolar {
                if (at - 270.0).abs() > 0.5 {
                    arc(window, ctr, rr + 2.5, at.min(270.0), at.max(270.0), 2.0, c(LIT));
                }
            } else if at > 135.5 {
                arc(window, ctr, rr + 2.5, 135.0, at, 2.0, c(LIT));
            }
            disc(window, ctr, rr, c(if l.dark { 0x2C2C30 } else { 0xf4f4f6 }));
            ring(window, ctr, rr, 1.0, c(if l.dark { 0x46464C } else { 0xb8b8bf }));
            let a = at.to_radians();
            let mut pb = PathBuilder::stroke(px(1.8));
            pb.move_to(point(ctr.x + px(2.5 * a.cos()), ctr.y + px(2.5 * a.sin())));
            pb.line_to(point(ctr.x + px((rr - 1.0) * a.cos()), ctr.y + px((rr - 1.0) * a.sin())));
            if let Ok(path) = pb.build() {
                window.paint_path(path, c(l.text));
            }
            let down = set.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) {
                    if e.click_count >= 2 {
                        down(rest);
                    } else {
                        HELD.set(Some(Held::Knob(key, f32::from(e.position.y), v)));
                    }
                    window.refresh();
                }
            });
            let moved = set.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if let Some(Held::Knob(k, y0, v0)) = HELD.get()
                    && phase.bubble()
                    && k == key
                {
                    moved((v0 - (f32::from(e.position.y) - y0) * 0.005).clamp(0.0, 1.0));
                    window.refresh();
                }
            });
        },
    )
    .size(px(26.))
}

/// A slide, up/down (`vertical`) or across: a press or a drag sets it (0..1, up = 1).
fn slide(key: u32, v: f32, vertical: bool, l: Look, set: impl Fn(f32) + Clone + 'static) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
            let v = v.clamp(0.0, 1.0);
            if vertical {
                window.paint_quad(fill(Bounds::new(point(px(ox + w / 2. - 2.), px(oy + 6.)), size(px(4.), px(h - 12.))), c(if l.dark { 0x0A0A0B } else { 0xc8c8ce })).corner_radii(px(2.)));
                let y = oy + 6. + (h - 12.) * (1. - v);
                let cap = Bounds::new(point(px(ox + 1.), px(y - 6.)), size(px(w - 2.), px(12.)));
                window.paint_quad(quad(cap, px(2.), c(if l.dark { 0x3A3A40 } else { 0xfafafa }), px(1.), c(l.line), BorderStyle::Solid));
                window.paint_quad(fill(Bounds::new(point(px(ox + 3.), px(y - 0.5)), size(px(w - 6.), px(1.))), c(l.text)));
            } else {
                window.paint_quad(fill(Bounds::new(point(px(ox + 6.), px(oy + h / 2. - 2.)), size(px(w - 12.), px(4.))), c(if l.dark { 0x0A0A0B } else { 0xc8c8ce })).corner_radii(px(2.)));
                let x = ox + 6. + (w - 12.) * v;
                let cap = Bounds::new(point(px(x - 7.), px(oy + 2.)), size(px(14.), px(h - 4.)));
                window.paint_quad(quad(cap, px(2.), c(if l.dark { 0x3A3A40 } else { 0xfafafa }), px(1.), c(l.line), BorderStyle::Solid));
                window.paint_quad(fill(Bounds::new(point(px(x - 0.5), px(oy + 4.)), size(px(1.), px(h - 8.))), c(l.text)));
            }
            let at = move |p: Point<Pixels>| {
                if vertical {
                    (1. - (f32::from(p.y) - oy - 6.) / (h - 12.)).clamp(0., 1.)
                } else {
                    ((f32::from(p.x) - ox - 6.) / (w - 12.)).clamp(0., 1.)
                }
            };
            let down = set.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) {
                    HELD.set(Some(Held::Slide(key)));
                    down(at(e.position));
                    window.refresh();
                }
            });
            let moved = set.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && HELD.get() == Some(Held::Slide(key)) {
                    moved(at(e.position));
                    window.refresh();
                }
            });
        },
    )
}

/// A level meter, bottom up (or left to right): green, warm past 0.8, hot past 0.92.
fn meter(level: f32, vertical: bool, l: Look) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            window.paint_quad(fill(b, c(if l.dark { 0x0A0A0B } else { 0xd4d4da })));
            let k = level.clamp(0., 1.);
            let col = if k > 0.92 { HOT } else if k > 0.8 { CUE } else { PLAY };
            let lit = if vertical {
                let h = b.size.height * k;
                Bounds::new(point(b.origin.x, b.origin.y + b.size.height - h), size(b.size.width, h))
            } else {
                Bounds::new(b.origin, size(b.size.width * k, b.size.height))
            };
            window.paint_quad(fill(lit, c(col)));
        },
    )
}

fn level(pk: f32) -> f32 {
    (1.0 + 20.0 * pk.max(1e-6).log10() / 48.0).clamp(0.0, 1.0)
}

// ---- the page ----

/// What the booth keeps between frames: each deck's overview (asked again when the record
/// or the width changes) and the pads' mode.
#[derive(Default)]
pub struct BoothState {
    overview: [Option<(i64, usize, usize, Vec<Option<RbBin>>)>; 2],
    pub pad_mode: [PadMode; 2],
    /// Manual loops (IN/OUT) instead of auto loops, each deck.
    manual: [bool; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PadMode {
    #[default]
    HotCue,
    BeatLoop,
    BeatJump,
    MemoryCue,
}

impl PadMode {
    const ALL: [PadMode; 4] = [PadMode::HotCue, PadMode::BeatLoop, PadMode::BeatJump, PadMode::MemoryCue];
    fn name(self) -> &'static str {
        match self {
            PadMode::HotCue => "HOT CUE",
            PadMode::BeatLoop => "BEAT LOOP",
            PadMode::BeatJump => "BEAT JUMP",
            PadMode::MemoryCue => "MEMORY CUE",
        }
    }
    fn next(self) -> PadMode {
        let i = PadMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        PadMode::ALL[(i + 1) % PadMode::ALL.len()]
    }
}

pub fn page(this: &mut WetOwl, snap: &Snapshot, browser: AnyElement, cx: &mut gpui::Context<WetOwl>) -> AnyElement {
    let l = look();
    let desk = this.desk.clone();
    // the overviews, asked again only when the record or the wave changes
    {
        let d = lock(&desk);
        for k in 0..2 {
            let id = snap.decks[k].record.id;
            let n = 400;
            let wl = d.wave_len(k);
            let fresh = this.booth.overview[k].as_ref().is_some_and(|o| o.0 == id && o.1 == n && o.2 == wl);
            if !fresh {
                this.booth.overview[k] = Some((id, n, wl, d.rb_overview(k, n)));
            }
        }
    }
    let lanes_h = 190.0;
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(G))
        .p(px(4.))
        .bg(c(l.ground))
        .child(top_bar(this, snap, l, cx))
        .child(lanes(desk.clone(), snap, l).h(px(lanes_h)).flex_none())
        .child(
            div()
                .flex_none()
                .h(px(256.))
                .flex()
                .gap(px(G))
                .child(deck(this, snap, 0, l, cx))
                .child(mixer(desk.clone(), snap, l, cx))
                .child(deck(this, snap, 1, l, cx)),
        )
        .child(strip(desk.clone(), snap, l, cx))
        .child(panel(l).flex_1().min_h_0().overflow_hidden().child(browser))
        .child(canvas(|_, _, _| (), move |_, _, window, _| release_all(desk.clone(), window)).size_0())
        .into_any_element()
}

/// The bar on top: the master's tempo and deck and the set's time; AUTO DJ; the look.
fn top_bar(_this: &mut WetOwl, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let m = s.decks.iter().position(|d| d.master).unwrap_or(0);
    let set = s.set_seconds as u64;
    let rekordbox = theme::mode() == Mode::Rekordbox;
    div()
        .flex_none()
        .h(px(30.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .bg(c(mix(l.ground, l.panel, 0.5)))
        .child(
            button("look", if rekordbox { "LOOK · REKORDBOX" } else { "LOOK · LUMEN" }, false, LIT, l).w(px(120.)).on_click(cx.listener(move |_, _, window, cx| {
                // the booth's look, the whole window with it (rekordbox's greys or Lumen's)
                if rekordbox {
                    theme::set_mode(Mode::System);
                    theme::follow_system(window.appearance());
                } else {
                    theme::set_mode(Mode::Rekordbox);
                }
                crate::prefs::set_look(!rekordbox);
                window.refresh();
                cx.notify();
            })),
        )
        .child(div().flex_1())
        .child(words(format!("MASTER {}", m + 1), 10., MASTER).font_weight(gpui::FontWeight::SEMIBOLD))
        .child(words(format!("{:.2}", s.master_bpm), 16., l.text).font_family(mono()).font_weight(gpui::FontWeight::SEMIBOLD))
        .child(words(format!("{}:{:02}:{:02}", set / 3600, set / 60 % 60, set % 60), 12., l.muted).font_family(mono()))
        .child(div().flex_1())
        .child(button("auto-dj", "AUTO DJ", s.auto, 0x1E8F55, l).w(px(84.)).on_click(cx.listener(|this, _, _, cx| {
            let mut d = lock(&this.desk);
            let on = d.snapshot().auto;
            d.set_auto(!on);
            cx.notify();
        })))
}

/// The two enlarged waveforms, the deck's number at the left of each (lit: the master).
fn lanes(desk: SharedDesk, s: &Snapshot, l: Look) -> Div {
    let masters = [s.decks[0].master, s.decks[1].master];
    let num = |d: usize| {
        div()
            .w(px(20.))
            .h_full()
            .flex()
            .justify_center()
            .pt(px(4.))
            .bg(c(if masters[d] { mix(l.panel, l.text, 0.08) } else { l.panel }))
            .child(words((d + 1).to_string(), 13., if masters[d] { MASTER } else { l.text }).font_weight(gpui::FontWeight::SEMIBOLD))
    };
    let lane = |d: usize| {
        let desk = desk.clone();
        div()
            .flex_1()
            .flex()
            .gap(px(1.))
            .child(num(d))
            .child(
                canvas(
                    move |b, _, _| {
                        let w = f32::from(b.size.width);
                        let dk = lock(&desk);
                        let s = dk.snapshot();
                        let v = &s.decks[d];
                        (v.length > 0.0).then(|| {
                            let pps = 150.0 / v.tempo.clamp(0.25, 4.0);
                            dk.lane_wave_at(d, v.heard, w, 1.0, pps, true)
                        })
                    },
                    move |b, lw: Option<LaneWave>, window, _| {
                        window.paint_quad(fill(b, c(l.lane)));
                        if let Some(lw) = lw {
                            paint_lane(window, b, &lw);
                        }
                        let mid = b.origin.x + b.size.width / 2.;
                        window.paint_quad(fill(Bounds::new(point(mid - px(1.), b.origin.y), size(px(2.), b.size.height)), c(0xffffff)));
                    },
                )
                .flex_1()
                .h_full(),
            )
    };
    div().flex().flex_col().gap(px(G)).child(lane(0)).child(lane(1))
}

fn paint_lane(window: &mut Window, r: Bounds<Pixels>, l: &LaneWave) {
    let left = f32::from(r.origin.x);
    let right = left + f32::from(r.size.width);
    let top = f32::from(r.origin.y);
    let hgt = f32::from(r.size.height);
    let base = top + hgt * 0.5;
    let room = hgt / 2.0 - 3.0;
    let mid_x = left + f32::from(r.size.width) / 2.0;
    for &bx in &l.lines.beats {
        let x = left + bx;
        if x >= left && x <= right {
            window.paint_quad(fill(Bounds::new(point(px(x), px(top)), size(px(1.0), px(hgt))), c_a(0xffffff, 0.10)));
        }
    }
    for &bx in l.lines.bars.iter().chain(l.lines.twos.iter()).chain(l.lines.fours.iter().map(|(x, _)| x)) {
        let x = left + bx;
        if x >= left && x <= right {
            window.paint_quad(fill(Bounds::new(point(px(x), px(top)), size(px(1.0), px(hgt))), c_a(BAR_ONE, 0.55)));
        }
    }
    let bw = l.bin_w.max(1.0);
    for (i, b) in l.rb.iter().enumerate() {
        let Some(b) = b else { continue };
        let xa = left + l.x0 + i as f32 * l.bin_w;
        let xb = xa + bw;
        if xb < left || xa > right {
            continue;
        }
        let (xa, xb) = (xa.max(left), xb.min(right));
        let dim = if xb < mid_x { 0.55 } else { 1.0 };
        bands(window, xa, xb, base, room, b, dim);
    }
}

/// rekordbox's 3-band look: low under mid under high, mirrored about the baseline.
fn bands(window: &mut Window, xa: f32, xb: f32, base: f32, room: f32, b: &RbBin, dim: f32) {
    for (v, col) in [(b.bands[0], LOW), (b.bands[1], MID), (b.bands[2], HIGH)] {
        let hh = v.clamp(0.0, 1.0) * room;
        if hh < 0.5 {
            continue;
        }
        window.paint_quad(fill(Bounds::new(point(px(xa), px(base - hh)), size(px(xb - xa), px(hh * 2.0))), c_a(col, dim)));
    }
}

/// A deck: its record on top (cover, title, artist, tempo, key, time left large, SYNC and
/// MASTER), the overview, then the pads, the loop box, CUE and PLAY, the jog ring, SLIP/Q/MT.
fn deck(this: &mut WetOwl, s: &Snapshot, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let v = s.decks[d].clone();
    let desk = this.desk.clone();
    let left = (v.length - v.heard).max(0.0);
    let warn = v.playing && v.length > 0.0 && left < 30.0;
    let playable = v.record.playable();
    let cover = if playable { this.covers.get(&mut lock(&desk), &v.record) } else { None };
    let cover_el: AnyElement = match cover {
        Some(p) => gpui::img(p).size(px(34.)).rounded(px(2.)).object_fit(gpui::ObjectFit::Cover).flex_none().into_any_element(),
        None => div().size(px(34.)).rounded(px(2.)).bg(c(v.record.cover_rgb.unwrap_or(l.raised))).flex_none().into_any_element(),
    };
    let header = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(words((d + 1).to_string(), 11., l.muted))
        .child(cover_el)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(c(if playable { l.text } else { l.muted })).child(if playable { v.record.title.clone() } else { "No record".into() }))
                .child(div().truncate().text_size(px(11.)).text_color(c(l.muted)).child(v.record.artist.clone())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(words(format!("{:.2}", v.bpm), 13., l.text).font_family(mono()))
                .child(words(format!("{:+.1}% ±{:.0}", (v.rate - 1.0) * 100.0, v.range * 100.0), 10., l.muted).font_family(mono())),
        )
        .child(words(if v.record.key.is_empty() { "—".to_string() } else { v.record.key.clone() }, 12., l.muted).w(px(28.)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(words(format!("-{}", mmss(left)), 19., if warn { CUE } else { l.text }).font_family(mono()).font_weight(gpui::FontWeight::SEMIBOLD))
                .child(words(mmss(v.heard), 11., l.muted).font_family(mono())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .w(px(70.))
                .child(button(("sync", d), "BEAT SYNC", v.synced, LIT, l).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).toggle_sync(d);
                    cx.notify();
                })))
                .child(button(("master", d), "MASTER", v.master, MASTER, l)),
        );
    // the overview: the whole record, a click goes there
    let ov = this.booth.overview[d].as_ref().map(|o| o.3.clone()).unwrap_or_default();
    let (length, heard, cue, pads) = (v.length, v.heard, v.cue, v.pads);
    let looks = v.looks.clone();
    let overview_desk = desk.clone();
    let overview = canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            window.paint_quad(fill(b, c(l.lane)));
            let (ox, w) = (f32::from(b.origin.x), f32::from(b.size.width));
            let base = f32::from(b.origin.y) + f32::from(b.size.height) * 0.5;
            let room = f32::from(b.size.height) / 2. - 3.;
            if !ov.is_empty() && length > 0.0 {
                let bw = w / ov.len() as f32;
                let played = ox + w * (heard / length) as f32;
                for (i, bin) in ov.iter().enumerate() {
                    if let Some(bin) = bin {
                        let xa = ox + i as f32 * bw;
                        bands(window, xa, xa + bw.max(1.), base, room, bin, if xa < played { 0.45 } else { 1.0 });
                    }
                }
                let x_of = |t: f64| ox + w * (t / length).clamp(0., 1.) as f32;
                for (i, p) in pads.iter().enumerate() {
                    if let Some(p) = p {
                        let col = looks[i].as_ref().and_then(|l| l.rgb).unwrap_or(HOT_CUES[i]);
                        window.paint_quad(fill(Bounds::new(point(px(x_of(p.at) - 1.), b.origin.y), size(px(2.), px(5.))), c(col)));
                    }
                }
                if let Some(cu) = cue {
                    window.paint_quad(fill(Bounds::new(point(px(x_of(cu) - 1.), b.origin.y + b.size.height - px(5.)), size(px(2.), px(5.))), c(CUE)));
                }
                window.paint_quad(fill(Bounds::new(point(px(played - 1.), b.origin.y), size(px(2.), b.size.height)), c(0xffffff)));
            }
            let desk = overview_desk.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) && length > 0.0 {
                    let f = (f32::from(e.position.x) - ox) / w;
                    lock(&desk).seek_to(d, length * f.clamp(0., 1.) as f64);
                    window.refresh();
                }
            });
        },
    )
    .h(px(38.))
    .w_full();

    let body = if d == 0 {
        div().flex_1().flex().gap(px(8.)).child(pads_grid(this, &v, d, l, cx)).child(loops(this, &v, d, l, cx)).child(transport(desk.clone(), &v, d, l)).child(jog(desk.clone(), &v, d, l)).child(switches(&v, s.quantize, d, l, cx))
    } else {
        div().flex_1().flex().gap(px(8.)).child(transport(desk.clone(), &v, d, l)).child(jog(desk.clone(), &v, d, l)).child(switches(&v, s.quantize, d, l, cx)).child(loops(this, &v, d, l, cx)).child(pads_grid(this, &v, d, l, cx))
    };
    panel(l).flex_1().min_w_0().flex().flex_col().gap(px(6.)).px(px(8.)).py(px(6.)).child(header).child(overview).child(body)
}

/// The pads as rekordbox lists them: A–H in two columns; the mode under them.
fn pads_grid(this: &mut WetOwl, v: &wo_deskcore::DeckView, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let mode = this.booth.pad_mode[d];
    let loops: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
    let jumps: [f64; 8] = [-1.0, 1.0, -2.0, 2.0, -4.0, 4.0, -8.0, 8.0];
    let cell = |i: usize| -> AnyElement {
        let base = div().id(("pad", d * 8 + i)).h(px(23.)).flex().items_center().gap(px(6.)).px(px(4.)).rounded(px(2.)).overflow_hidden();
        match mode {
            PadMode::HotCue => {
                let letter = ((b'A' + i as u8) as char).to_string();
                let col = v.looks[i].as_ref().and_then(|l| l.rgb).unwrap_or(HOT_CUES[i]);
                let set = v.pads[i];
                let name = set.map(|p| v.looks[i].as_ref().map(|l| l.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| mmss(p.at)));
                let sq = div().size(px(14.)).flex_none().rounded(px(2.)).flex().items_center().justify_center().text_size(px(9.5)).font_weight(gpui::FontWeight::SEMIBOLD);
                let sq = if set.is_some() { sq.bg(c(col)).text_color(c(0xffffff)) } else { sq.border_1().border_color(c(l.line)).text_color(c(l.muted)) };
                base.bg(c(l.raised))
                    .hover(|s| s.bg(c(mix(l.raised, l.text, 0.08))))
                    .child(sq.child(letter))
                    .child(div().truncate().text_size(px(10.5)).text_color(c(l.text)).children(name))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).clear_pad(d, i);
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        let mut dk = lock(&this.desk);
                        if e.modifiers().shift {
                            dk.clear_pad(d, i);
                        } else {
                            dk.pad(d, i);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            PadMode::BeatLoop => {
                let lit = v.looped.is_some() && v.loop_beats == Some(loops[i]);
                let b = loops[i];
                let w = if b < 1.0 { format!("1/{}", (1.0 / b).round()) } else { format!("{b}") };
                base.bg(c(if lit { LIT } else { l.raised }))
                    .child(words(format!("{w} BEATS"), 10.5, if lit { 0xffffff } else { l.text }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_beats(d, b);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            PadMode::BeatJump => {
                let b = jumps[i];
                base.bg(c(l.raised))
                    .hover(|s| s.bg(c(mix(l.raised, l.text, 0.08))))
                    .child(words(format!("{} {}", if b < 0.0 { "◀" } else { "▶" }, b.abs()), 10.5, l.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).jump(d, b);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            PadMode::MemoryCue => match v.memory.get(i).copied() {
                Some(at) => base
                    .bg(c(l.raised))
                    .hover(|s| s.bg(c(mix(l.raised, l.text, 0.08))))
                    .child(div().size(px(8.)).flex_none().rounded(px(1.)).bg(c(HOT)))
                    .child(words(mmss(at), 10.5, l.text).font_family(mono()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).seek_to(d, at);
                        cx.notify();
                    }))
                    .into_any_element(),
                None => base.bg(c(mix(l.panel, l.raised, 0.4))).into_any_element(),
            },
        }
    };
    let col = |k: usize| div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).children((0..4).map(|r| cell(k * 4 + r)));
    div()
        .flex_1()
        .min_w(px(120.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().flex().gap(px(6.)).child(col(0)).child(col(1)))
        .child(div().flex().when(d == 1, |x| x.justify_end()).child(button(("pad-mode", d), mode.name(), false, LIT, l).gap(px(4.)).child(lumen_ui::controls::symbol("go-down", 9., l.text)).w(px(104.)).on_click(cx.listener(move |this, _, _, cx| {
            this.booth.pad_mode[d] = this.booth.pad_mode[d].next();
            cx.notify();
        }))))
}

/// The loop box: an auto loop of the length shown (‹ › halve and double), or IN / OUT /
/// EXIT by hand; AU and MA choose.
fn loops(this: &mut WetOwl, v: &wo_deskcore::DeckView, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let manual = this.booth.manual[d];
    let beats = lock(&this.desk).loop_len(d);
    let auto_on = v.looped.is_some() && v.loop_beats.is_some();
    let half = |id: (&'static str, usize), w: &'static str, on: bool, lit: u32| button(id, w, on, lit, l).flex_1().h(px(22.));
    let mut col = div().w(px(92.)).flex_none().flex().flex_col().justify_center().gap(px(4.));
    if manual {
        let by_hand = v.looped.is_some() && v.loop_beats.is_none();
        col = col
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .child(half(("in", d), "IN", v.loop_open, CUE).h(px(40.)).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_in(d);
                        cx.notify();
                    })))
                    .child(half(("out", d), "OUT", by_hand, CUE).h(px(40.)).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_out(d);
                        cx.notify();
                    }))),
            )
            .child(button(("exit", d), if v.looped.is_some() { "EXIT" } else { "RELOOP" }, v.looped.is_some(), CUE, l).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                let mut dk = lock(&this.desk);
                if dk.snapshot().decks[d].looped.is_some() {
                    dk.unloop(d);
                } else {
                    dk.loop_out(d);
                }
                cx.notify();
            })));
    } else {
        let shown = if beats < 1.0 { format!("1/{}", (1.0 / beats).round()) } else { format!("{beats}") };
        col = col
            .child(
                div()
                    .id(("loop", d))
                    .h(px(40.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(c(if auto_on { CUE } else { l.line }))
                    .bg(c(if auto_on { mix(l.panel, CUE, 0.22) } else { l.lane }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(words(shown, 15., if auto_on { CUE } else if l.dark { l.text } else { 0xffffff }).font_family(mono()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_toggle(d);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .child(half(("less", d), "‹", false, LIT).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_len_step(d, -1);
                        cx.notify();
                    })))
                    .child(half(("more", d), "›", false, LIT).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_len_step(d, 1);
                        cx.notify();
                    }))),
            );
    }
    col.child(
        div()
            .flex()
            .gap(px(3.))
            .child(half(("au", d), "AU", !manual, LIT).on_click(cx.listener(move |this, _, _, cx| {
                this.booth.manual[d] = false;
                cx.notify();
            })))
            .child(half(("ma", d), "MA", manual, LIT).on_click(cx.listener(move |this, _, _, cx| {
                this.booth.manual[d] = true;
                cx.notify();
            }))),
    )
}

/// CUE and PLAY, round: CUE ringed orange (held: from the cue and back), PLAY green.
fn transport(desk: SharedDesk, v: &wo_deskcore::DeckView, d: usize, l: Look) -> Div {
    let on_cue = v.cue.is_some_and(|c| (c - v.heard).abs() < 0.06) && !v.playing;
    let held = HELD.get() == Some(Held::Cue(d));
    let side = 46.0;
    let cue_desk = desk.clone();
    let cue = div()
        .id(("cue", d))
        .size(px(side))
        .rounded_full()
        .border_2()
        .border_color(c(if on_cue || held { CUE } else { mix(CUE, l.panel, 0.45) }))
        .bg(c(if held { mix(l.panel, CUE, 0.35) } else { l.raised }))
        .flex()
        .items_center()
        .justify_center()
        .child(words("CUE", 11., if on_cue || held { CUE } else { l.text }).font_weight(gpui::FontWeight::SEMIBOLD))
        .on_mouse_down(MouseButton::Left, move |_, window, _| {
            HELD.set(Some(Held::Cue(d)));
            lock(&cue_desk).cue_down(d);
            window.refresh();
        });
    let play = div()
        .id(("play", d))
        .size(px(side))
        .rounded_full()
        .border_2()
        .border_color(c(if v.playing { PLAY } else { mix(PLAY, l.panel, 0.45) }))
        .bg(c(if v.playing { mix(l.panel, PLAY, 0.25) } else { l.raised }))
        .flex()
        .items_center()
        .justify_center()
        .child(lumen_ui::controls::symbol(if v.playing { "media-playback-pause" } else { "media-playback-start" }, 16., if v.playing { PLAY } else { l.text }))
        .on_click(move |_, window, _| {
            lock(&desk).toggle_play(d);
            window.refresh();
        });
    div().w(px(50.)).flex_none().flex().flex_col().items_center().justify_center().gap(px(10.)).child(cue).child(play)
}

/// The jog ring: the record's turn as a mark going round, the CUE point on the ring, the
/// tempo in the middle; a hand on the ring is a hand on the record. − / + a tempo step.
fn jog(desk: SharedDesk, v: &wo_deskcore::DeckView, d: usize, l: Look) -> Div {
    let (heard, cue, held, playable) = (v.heard, v.cue, v.held, v.record.playable());
    let ring_desk = desk.clone();
    let side = 140.0;
    let shown = format!("{:.2}", v.bpm);
    let (whole, frac) = shown.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((shown.clone(), "00".into()));
    let step_pct = if v.range <= 0.061 { 0.02 } else if v.range <= 0.161 { 0.04 } else { 0.5 };
    let step = step_pct / 100.0 / v.range.max(0.01);
    let pitch = v.pitch;
    let tempo_btn = |id: &'static str, w: &'static str, dir: f64| {
        let desk = desk.clone();
        button((id, d), w, false, LIT, l).w(px(20.)).h(px(15.)).on_click(move |_, window, _| {
            lock(&desk).set_pitch(d, (pitch + dir * step).clamp(-1.0, 1.0));
            window.refresh();
        })
    };
    div()
        .size(px(side))
        .flex_none()
        .relative()
        .child(
            canvas(
                |_, _, _| (),
                move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                    let ctr = b.center();
                    let rad = f32::from(b.size.width) / 2. - 4.;
                    disc(window, ctr, rad, c(if l.dark { 0x121214 } else { 0xf0f0f3 }));
                    ring(window, ctr, rad + 3., 6., c(if l.dark { 0x3A3A3F } else { 0xc4c4cb }));
                    ring(window, ctr, rad - 6., 1., c(l.line));
                    let turn = (heard / 1.8).fract() as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    disc(window, point(ctr.x + px(rad * turn.cos()), ctr.y + px(rad * turn.sin())), 3.5, c(if held { CUE } else { l.text }));
                    if let Some(cu) = cue {
                        let a = (cu / 1.8).fract() as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        disc(window, point(ctr.x + px(rad * a.cos()), ctr.y + px(rad * a.sin())), 2.5, c(HOT));
                    }
                    let angle = move |p: Point<Pixels>| f32::from(p.y - ctr.y).atan2(f32::from(p.x - ctr.x));
                    let inside = move |p: Point<Pixels>| {
                        let (dx, dy) = (f32::from(p.x - ctr.x), f32::from(p.y - ctr.y));
                        let r = (dx * dx + dy * dy).sqrt();
                        r <= rad + 6. && r >= rad * 0.55
                    };
                    let down_desk = ring_desk.clone();
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                        if phase.bubble() && e.button == MouseButton::Left && inside(e.position) && playable {
                            HELD.set(Some(Held::Jog(d, angle(e.position))));
                            lock(&down_desk).scratch(d, true);
                            window.refresh();
                        }
                    });
                    let move_desk = ring_desk.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                        if let Some(Held::Jog(k, was)) = HELD.get()
                            && phase.bubble()
                            && k == d
                        {
                            let a = angle(e.position);
                            let mut da = a - was;
                            if da > std::f32::consts::PI {
                                da -= std::f32::consts::TAU;
                            } else if da < -std::f32::consts::PI {
                                da += std::f32::consts::TAU;
                            }
                            lock(&move_desk).scratch_by(d, da as f64 / std::f64::consts::TAU * 1.8);
                            HELD.set(Some(Held::Jog(d, a)));
                            window.refresh();
                        }
                    });
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .font_family(mono())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c(l.text))
                        .child(div().text_size(px(24.)).child(whole))
                        .child(div().text_size(px(13.)).pb(px(3.)).child(format!(".{frac}"))),
                )
                .child(words(format!("{:+.1}%", (v.rate - 1.0) * 100.0), 10., l.muted).font_family(mono()))
                .child(div().flex().gap(px(6.)).mt(px(4.)).child(tempo_btn("slower", "−", -1.0)).child(tempo_btn("faster", "+", 1.0))),
        )
}

/// SLIP and Q at the top, MT at the foot.
fn switches(v: &wo_deskcore::DeckView, quantize: bool, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    div()
        .w(px(42.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .py(px(4.))
        .child(button(("slip", d), "SLIP", v.slip, LIT, l).h(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).toggle_slip(d);
            cx.notify();
        })))
        .child(button(("q", d), "Q", quantize, LIT, l).h(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
            let mut dk = lock(&this.desk);
            let q = dk.snapshot().quantize;
            dk.set_quantize(!q);
            cx.notify();
        })))
        .child(div().flex_1())
        .child(button(("mt", d), "MT", v.keylock, LIT, l).h(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).toggle_keylock(d);
            cx.notify();
        })))
}

/// The narrow mixer: each channel TRIM, HIGH, MID, LOW, CUE (the headphones), its fader and
/// meter.
fn mixer(desk: SharedDesk, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let channel = |d: usize| {
        let v = &s.decks[d];
        let k = |i: usize, name: &'static str, val: f32, bip: bool| {
            let desk = desk.clone();
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(knob((d * 8 + i) as u32, val, bip, 0.5, l, move |nv| {
                    let mut dk = lock(&desk);
                    match i {
                        0 => dk.set_gain(d, nv),
                        1 => dk.set_eq(d, 2, nv),
                        2 => dk.set_eq(d, 1, nv),
                        _ => dk.set_eq(d, 0, nv),
                    }
                }))
                .child(words(name, 7., l.muted))
        };
        let fader_desk = desk.clone();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.))
            .child(k(0, "TRIM", v.gain, false))
            .child(k(1, "HIGH", v.eq[2], true))
            .child(k(2, "MID", v.eq[1], true))
            .child(k(3, "LOW", v.eq[0], true))
            .child(button(("phones", d), "CUE", v.headphones, CUE, l).w(px(40.)).h(px(16.)).mt(px(2.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).toggle_headphones(d);
                cx.notify();
            })))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(4.))
                    .py(px(3.))
                    .child(slide(100 + d as u32, v.fader, true, l, move |nv| lock(&fader_desk).set_fader(d, nv)).w(px(22.)).h_full())
                    .child(meter(level(v.peak), true, l).w(px(4.)).h_full()),
            )
    };
    panel(l).w(px(104.)).flex_none().flex().py(px(4.)).child(channel(0)).child(div().w(px(1.)).bg(c(l.line)).my(px(6.))).child(channel(1))
}

/// The strip under the decks: the crossfader (its assign either side), REC, the master's
/// level and meters.
fn strip(desk: SharedDesk, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let assign = s.crossfader_assign;
    let side = |sd: XfSide| {
        div().flex().gap(px(2.)).children((0..2).map(|dk| {
            let on = assign[dk] == sd;
            button(SharedString::from(format!("xf-{}-{dk}", sd == XfSide::Left)), (dk + 1).to_string(), on, LIT, l).w(px(24.)).h(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
                let mut d = lock(&this.desk);
                let mut a = d.snapshot().crossfader_assign;
                a[dk] = if a[dk] == sd { XfSide::Thru } else { sd };
                d.set_crossfader_assign(a);
                cx.notify();
            }))
        }))
    };
    let xf_desk = desk.clone();
    let lvl_desk = desk.clone();
    let rec = lock(&desk).recording();
    let (lp, rp) = (s.decks[0].peak_lr.0.max(s.decks[1].peak_lr.0), s.decks[0].peak_lr.1.max(s.decks[1].peak_lr.1));
    panel(l)
        .flex_none()
        .h(px(38.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(div().flex_1())
        .child(side(XfSide::Left))
        .child(slide(200, s.crossfader, false, l, move |x| {
            let mut d = lock(&xf_desk);
            d.set_auto(false);
            d.hand_crossfader(x);
        }).w(px(220.)).h(px(28.)))
        .child(side(XfSide::Right))
        .child(div().flex_1())
        .child(
            button("rec", if rec.on { format!("{}:{:02}", rec.seconds as u64 / 60, rec.seconds as u64 % 60) } else { "REC".into() }, rec.on, 0xC8342C, l).w(px(56.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).toggle_recording();
                cx.notify();
            })),
        )
        .child(words("MASTER OUT", 10., l.muted).font_weight(gpui::FontWeight::SEMIBOLD))
        .child(knob(300, s.master_level, false, 0.75, l, move |nv| lock(&lvl_desk).set_master_level(nv)))
        .child(div().w(px(160.)).flex().flex_col().gap(px(3.)).child(meter(level(lp), false, l).h(px(4.)).w_full()).child(meter(level(rp), false, l).h(px(4.)).w_full()))
}
