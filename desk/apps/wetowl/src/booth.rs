//! The booth, laid out as rekordbox lays out its PERFORMANCE mode (2 Deck Horizontal): a bar
//! on top, rekordbox's effects (FX), the two enlarged waveforms across the whole width, the
//! two decks under them with a narrow mixer between, the crossfader and the master in a
//! strip, the browser filling the rest (the stage and the Auto DJ beside it). The egui
//! Desk's Club layout (apps/wetowl-desk/src/club.rs, fx_panel.rs, tracks.rs), ported.
//!
//! Two looks, one layout: rekordbox's own greys, or Lumen's palette (light or dark). The
//! decks' lights (PLAY green, CUE orange, MASTER, the hot cues' colours) are the same in both.
use std::cell::Cell;

use gpui::{
    AnyElement, BorderStyle, Bounds, ContentMask, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point,
    ScrollEvent, SharedString, Stateful, Window, canvas, div, fill, point, prelude::*, px, quad, size,
};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::theme::{self, Mode, pal};
use wo_deskcore::autogain::{AutoGain, Source};
use wo_deskcore::beat_fx::{BeatFxKind, ColorFxKind, ReleaseFxKind, Target};
use wo_deskcore::{DeckView, LaneWave, RbBin, Snapshot, WaveStyle, XfSide};

use crate::paint::{self, MONO, c, c_a, fx, mix, mmss, poly, rect, text, vline};
use crate::wave::{self, Anchor, Columns, R};
use crate::{SharedDesk, WetOwl, lock};

// the decks' lights, in both looks
pub const LIT: u32 = 0x1C70DE;
pub const PLAY: u32 = 0x2EC16B;
pub const CUE: u32 = 0xE59A3E;
pub const MASTER: u32 = 0xE8822A;
const HOT: u32 = 0xE5202A;
const HAND: u32 = 0xE8B04A;

/// The gap between rekordbox's panels: a hairline.
const G: f32 = 3.0;

/// The booth's greys: rekordbox's own, or Lumen's palette.
#[derive(Clone, Copy)]
pub struct Look {
    pub ground: u32,
    pub panel: u32,
    pub raised: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub lane: u32,
    pub well: u32,
    pub dark: bool,
    /// Lumen's look: softer corners, no outlines on buttons (rekordbox's stay square).
    pub lumen: bool,
}

pub fn look() -> Look {
    if theme::mode() == Mode::Rekordbox {
        return Look { ground: 0x0E0E0F, panel: 0x1B1B1D, raised: 0x262628, line: 0x323234, text: 0xE8E8EA, muted: 0xA0A0A6, lane: 0x050506, well: 0x0A0A0B, dark: true, lumen: false };
    }
    let p = pal();
    if p.dark {
        Look { ground: p.window_bg, panel: p.sidebar_bg, raised: 0x3a3a3e, line: 0x48484c, text: p.text, muted: p.text_dim, lane: 0x101012, well: 0x141416, dark: true, lumen: true }
    } else {
        Look { ground: p.window_bg, panel: p.sidebar_bg, raised: 0xe4e4e8, line: 0xcfcfd4, text: p.text, muted: p.text_dim, lane: 0x18181b, well: 0xdcdce2, dark: false, lumen: true }
    }
}

fn mono() -> SharedString {
    MONO.into()
}

// ---- what a press holds across frames ----

#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// A knob: its key, where the pointer went down, the value then.
    Knob(u32, f32, f32),
    /// A fader, slider or the crossfader, by key.
    Slide(u32),
    /// The jog ring of a deck, the pointer's angle last.
    Jog(usize, f32),
    /// A hand on a lane: the deck, the pointer's x last.
    Lane(usize, f32),
    /// CUE held on a deck.
    Cue(usize),
    /// A PAD FX held: deck, pad.
    PadFx(usize, usize),
    /// FX1's RELEASE held.
    Release,
    /// The tempo's − or + held on a deck (+1 / -1), since when.
    Tempo(usize, i8),
    /// The Auto Gain dragged: deck, the pointer's y then, the dB then.
    Gain(usize, f32, f32),
}

thread_local! {
    static HELD: Cell<Option<Held>> = const { Cell::new(None) };
}

/// PAD FX's eight (rekordbox's first bank, near enough): held, on the deck.
const PAD_FX: [(BeatFxKind, f64, &str); 8] = [
    (BeatFxKind::Echo, 0.5, "ECHO 1/2"),
    (BeatFxKind::Echo, 0.75, "ECHO 3/4"),
    (BeatFxKind::Reverb, 60.0, "REVERB"),
    (BeatFxKind::Trans, 0.25, "TRANS 1/4"),
    (BeatFxKind::Roll, 0.25, "ROLL 1/4"),
    (BeatFxKind::Roll, 0.125, "ROLL 1/8"),
    (BeatFxKind::Filter, 4.0, "FILTER"),
    (BeatFxKind::VinylBrake, 1.0, "V.BRAKE"),
];

/// A knob's or a slide's own hold let go when the left button comes up: on every page, not
/// only the booth's (whose release_all hears it there too).
fn let_go(window: &mut Window, mine: impl Fn(Held) -> bool + 'static) {
    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
        if phase.bubble() && e.button == MouseButton::Left && HELD.get().is_some_and(&mine) {
            HELD.set(None);
            window.refresh();
        }
    });
}

/// Lets go whatever the left button held, wherever it comes up (one handler for the booth).
fn release_all(desk: SharedDesk, window: &mut Window) {
    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
        if !phase.bubble() || e.button != MouseButton::Left {
            return;
        }
        let Some(h) = HELD.take() else { return };
        let mut d = lock(&desk);
        match h {
            Held::Jog(k, _) | Held::Lane(k, _) => d.scratch(k, false),
            Held::Cue(k) => d.cue_up(k),
            Held::PadFx(k, i) => {
                let (kind, beats, _) = PAD_FX[i];
                d.pad_fx(k, kind, beats, false);
            }
            Held::Release => d.release_fx(0, false),
            _ => {}
        }
        drop(d);
        window.refresh();
    });
}

// ---- the parts ----

/// A small flat button the rekordbox way: dark, its word light; lit, filled in `lit`. In
/// Lumen's look: a soft rounded key with no outline, its word in title case (rekordbox's
/// blue lit is the accent).
pub fn button(id: impl Into<gpui::ElementId>, word: impl Into<SharedString>, on: bool, lit: u32, l: Look) -> Stateful<Div> {
    let word: SharedString = word.into();
    let lit = if l.lumen && lit == LIT { pal().accent } else { lit };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(4.))
        .h(px(18.))
        .rounded(px(if l.lumen { 6. } else { 2. }))
        .when(!l.lumen, |d| d.border_1().border_color(c(if on { lit } else { l.line })))
        .bg(c(if on { lit } else { l.raised }))
        .text_size(px(if l.lumen { 10.5 } else { 9.5 }))
        .font_weight(if l.lumen { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
        .text_color(c(if on { 0xffffff } else { l.text }))
        .when(!on, |d| d.hover(|s| s.bg(c(mix(l.raised, l.text, 0.08)))))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(if l.lumen { SharedString::from(say(&word)) } else { word })
}

pub fn panel(l: Look) -> Div {
    if l.lumen {
        return div().bg(c(l.panel)).rounded(px(12.));
    }
    div().bg(c(l.panel)).border_1().border_color(c(l.line)).rounded(px(2.))
}

/// Words on the booth (a rekordbox label in capitals reads in title case in Lumen's look).
pub fn words(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    let s: SharedString = s.into();
    let s = if theme::mode() == Mode::Rekordbox { s } else { SharedString::from(say(&s)) };
    div().text_size(px(size)).text_color(c(color)).whitespace_nowrap().child(s)
}

/// A heading as each look writes it: rekordbox's in capitals, Lumen's as given.
pub fn heading(s: &str) -> String {
    if theme::mode() == Mode::Rekordbox { s.to_uppercase() } else { say(s) }
}

/// rekordbox's capitals in title case ("KEY SYNC" → "Key Sync", "OPEN THE STAGE" → "Open the
/// Stage"); a lone label that is a name on the gear ("CUE", "FX1", "BPM") and words not in
/// capitals stay as they are.
pub fn say(s: &str) -> String {
    // a lone label kept as the gear names it; acronyms kept wherever they are
    const KEEP: [&str; 6] = ["CUE", "AU", "MA", "MT", "REC", "TP"];
    const ACRONYMS: [&str; 16] = ["DJ", "FX", "FX1", "FX2", "BPM", "AG", "USB", "EQ", "MIDI", "CPU", "LFO", "HDMI", "OK", "ID", "DDJ", "LCD"];
    const SMALL: [&str; 11] = ["the", "a", "an", "of", "to", "in", "on", "by", "and", "or", "for"];
    let t = s.trim();
    if KEEP.contains(&t) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for (i, tok) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let letters = tok.chars().filter(|c| c.is_alphabetic()).count();
        let caps = letters >= 2 && tok.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
        if !caps {
            out.push_str(tok);
            if letters > 0 {
                first = false;
            }
            continue;
        }
        let bare: String = tok.chars().filter(|c| c.is_alphanumeric()).collect();
        if ACRONYMS.contains(&bare.as_str()) {
            out.push_str(tok);
            first = false;
            continue;
        }
        if bare == "MILKDROP" {
            out.push_str(&tok.replace("MILKDROP", "MilkDrop"));
            first = false;
            continue;
        }
        let lower = tok.to_lowercase();
        if !first && SMALL.contains(&lower.as_str()) {
            out.push_str(&lower);
            continue;
        }
        // a capital after anything not a letter ("V.BRAKE" → "V.Brake")
        let mut up = true;
        for ch in lower.chars() {
            if up && ch.is_alphabetic() {
                out.extend(ch.to_uppercase());
                up = false;
            } else {
                out.push(ch);
                if !ch.is_alphabetic() {
                    up = true;
                }
            }
        }
        first = false;
    }
    out
}

fn well(l: Look) -> Div {
    div().rounded(px(if l.lumen { 6. } else { 2. })).bg(c(l.well)).flex().items_center().justify_center()
}

fn ring(window: &mut Window, ctr: Point<Pixels>, r: f32, width: f32, color: Hsla) {
    let b = Bounds::new(point(ctr.x - px(r), ctr.y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(quad(b, px(r), gpui::transparent_black(), px(width), color, BorderStyle::Solid));
}

fn disc(window: &mut Window, ctr: Point<Pixels>, r: f32, color: Hsla) {
    let b = Bounds::new(point(ctr.x - px(r), ctr.y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(fill(b, color).corner_radii(px(r)));
}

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
pub fn knob(key: u32, v: f32, bipolar: bool, rest: f32, l: Look, set: impl Fn(f32) + Clone + 'static) -> gpui::Canvas<()> {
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
            paint::line(window, &[(f32::from(ctr.x) + 2.5 * a.cos(), f32::from(ctr.y) + 2.5 * a.sin()), (f32::from(ctr.x) + (rr - 1.0) * a.cos(), f32::from(ctr.y) + (rr - 1.0) * a.sin())], 1.8, c(l.text));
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
                    // the button let go where no up was heard (another page, off the window)
                    if e.pressed_button != Some(MouseButton::Left) {
                        HELD.set(None);
                        return;
                    }
                    moved((v0 - (f32::from(e.position.y) - y0) * 0.005).clamp(0.0, 1.0));
                    window.refresh();
                }
            });
            let_go(window, move |h| matches!(h, Held::Knob(k, ..) if k == key));
        },
    )
    .size(px(26.))
}

/// A slide, up/down (`vertical`) or across: a press or a drag sets it (0..1, up = 1); a
/// double-click to `rest` when there is one.
pub fn slide(key: u32, v: f32, vertical: bool, rest: Option<f32>, l: Look, set: impl Fn(f32) + Clone + 'static) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (ox, oy, w, h) = fx(b);
            let v = v.clamp(0.0, 1.0);
            let track = c(if l.dark { 0x0A0A0B } else { 0xc8c8ce });
            let capc = c(if l.dark { 0x3A3A40 } else { 0xfafafa });
            if vertical {
                paint::rect_r(window, ox + w / 2. - 2., oy + 6., 4., h - 12., 2., track);
                let y = oy + 6. + (h - 12.) * (1. - v);
                window.paint_quad(quad(Bounds::new(point(px(ox + 1.), px(y - 6.)), size(px(w - 2.), px(12.))), px(2.), capc, px(1.), c(l.line), BorderStyle::Solid));
                rect(window, ox + 3., y - 0.5, w - 6., 1., c(l.text));
            } else {
                paint::rect_r(window, ox + 6., oy + h / 2. - 2., w - 12., 4., 2., track);
                let x = ox + 6. + (w - 12.) * v;
                window.paint_quad(quad(Bounds::new(point(px(x - 7.), px(oy + 2.)), size(px(14.), px(h - 4.))), px(2.), capc, px(1.), c(l.line), BorderStyle::Solid));
                rect(window, x - 0.5, oy + 4., 1., h - 8., c(l.text));
            }
            let at = move |p: Point<Pixels>| {
                if vertical { (1. - (f32::from(p.y) - oy - 6.) / (h - 12.)).clamp(0., 1.) } else { ((f32::from(p.x) - ox - 6.) / (w - 12.)).clamp(0., 1.) }
            };
            let down = set.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) {
                    match rest.filter(|_| e.click_count >= 2) {
                        Some(r) => down(r),
                        None => {
                            HELD.set(Some(Held::Slide(key)));
                            down(at(e.position));
                        }
                    }
                    window.refresh();
                }
            });
            let moved = set.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && HELD.get() == Some(Held::Slide(key)) {
                    if e.pressed_button != Some(MouseButton::Left) {
                        HELD.set(None);
                        return;
                    }
                    moved(at(e.position));
                    window.refresh();
                }
            });
            let_go(window, move |h| h == Held::Slide(key));
        },
    )
}

/// A level meter, bottom up (or left to right) in `segments` (0: smooth): green, warm past
/// 0.8, hot past 0.92.
fn meter(level: f32, vertical: bool, segments: usize, l: Look) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (x, y, w, h) = fx(b);
            rect(window, x, y, w, h, c(if l.dark { 0x0A0A0B } else { 0xd4d4da }));
            let k = level.clamp(0., 1.);
            let colour = |f: f32| if f > 0.92 { HOT } else if f > 0.8 { CUE } else { PLAY };
            if segments == 0 {
                if vertical {
                    rect(window, x, y + h * (1. - k), w, h * k, c(colour(k)));
                } else {
                    rect(window, x, y, w * k, h, c(colour(k)));
                }
                return;
            }
            let n = segments as f32;
            for i in 0..segments {
                let f = (i as f32 + 1.) / n;
                if f > k + 0.5 / n {
                    break;
                }
                let s = h / n;
                rect(window, x, y + h - (i as f32 + 1.) * s + 1., w, s - 1.5, c(colour(f)));
            }
        },
    )
}

fn level(pk: f32) -> f32 {
    (1.0 + 20.0 * pk.max(1e-6).log10() / 48.0).clamp(0.0, 1.0)
}

/// A BEAT value as rekordbox writes it: 1/16 … 64, or a share (REVERB's, PITCH's).
fn value_words(kind: BeatFxKind, b: f64) -> String {
    match kind {
        BeatFxKind::Reverb => format!("{b:.0}%"),
        BeatFxKind::Pitch => format!("{b:+.0}%"),
        _ => beat_words(b),
    }
}

fn beat_words(b: f64) -> String {
    if b >= 1.0 {
        format!("{b}")
    } else if (b - 0.75).abs() < 1e-9 {
        "3/4".to_owned()
    } else {
        format!("1/{}", (1.0 / b).round())
    }
}

// ---- the state and the menus ----

/// What the booth keeps between frames.
pub struct BoothState {
    overview: [Option<(i64, usize, usize, Vec<Option<RbBin>>)>; 2],
    pub pad_mode: [PadMode; 2],
    /// Manual loops (IN/OUT) instead of auto loops, each deck.
    manual: [bool; 2],
    /// The waveforms' zoom: pixels a beat at 128 BPM.
    pub zoom: f32,
    /// The loop shown on a lane while it fades (kept after it ends).
    loop_was: [(f64, f64); 2],
    /// The plan: the move drawn out, with a hand on it (P).
    pub plan_open: bool,
    /// The side panels as they were before C folded them away.
    pub folded: Option<(bool, bool)>,
    pub room: Room,
}

/// The booth's rooms: the decks, the soundboard, the show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    Performance,
    Board,
    Show,
}

impl Default for BoothState {
    fn default() -> Self {
        BoothState { overview: [None, None], pad_mode: [PadMode::HotCue; 2], manual: [false; 2], zoom: 110.0, loop_was: [(0., 0.); 2], plan_open: false, folded: None, room: Room::Performance }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PadMode {
    #[default]
    HotCue,
    BeatLoop,
    BeatJump,
    PadFx,
    MemoryCue,
    Parts,
}

impl PadMode {
    pub const ALL: [PadMode; 6] = [PadMode::HotCue, PadMode::BeatLoop, PadMode::BeatJump, PadMode::PadFx, PadMode::MemoryCue, PadMode::Parts];
    pub fn name(self) -> &'static str {
        match self {
            PadMode::HotCue => "HOT CUE",
            PadMode::BeatLoop => "BEAT LOOP",
            PadMode::BeatJump => "BEAT JUMP",
            PadMode::PadFx => "PAD FX",
            PadMode::MemoryCue => "MEMORY CUE",
            PadMode::Parts => "STEMS",
        }
    }
    /// A mode by its name ("beatloop", "pad-fx" …); HOT CUE else.
    pub fn named(s: &str) -> PadMode {
        let k: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
        PadMode::ALL.into_iter().find(|m| m.name().replace(' ', "") == k).unwrap_or(PadMode::HotCue)
    }
    fn next(self) -> PadMode {
        let i = PadMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        PadMode::ALL[(i + 1) % PadMode::ALL.len()]
    }
}

/// The booth's menus' choices (lumen-ui's menus send actions).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    PadMode(usize, PadMode),
    FxKind(usize, BeatFxKind),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct BoothPick(pub Pick);

impl WetOwl {
    pub fn on_booth_pick(&mut self, a: &BoothPick, _: &mut Window, cx: &mut gpui::Context<Self>) {
        match a.0 {
            Pick::PadMode(d, m) => self.booth.pad_mode[d] = m,
            Pick::FxKind(u, k) => lock(&self.desk).set_fx_kind(u, k),
        }
        cx.notify();
    }
}

/// A key in the booth (bound in main.rs), the v1 booth's map: 1 2 play, Q W sync, Z X start
/// in step, F G kill the bass, A the Auto DJ, M mix now, S N not that, P the plan, ← → the
/// crossfader (with shift: nudge the master), [ ] a 16-beat loop, H the show's hit, B its
/// blackout, , . the scene before / after, J mosh, L hold, V freeze, C the side panels, E the
/// effects, + − the zoom, ? the keys, Ctrl , the settings, Esc closes what is over the page.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct BoothKey(pub &'static str);

impl WetOwl {
    pub fn on_booth_key(&mut self, a: &BoothKey, _: &mut Window, cx: &mut gpui::Context<Self>) {
        use crate::overlays::Overlay;
        use wo_deskcore::ShowHand;
        match a.0 {
            // Settings: the booth's sheet while performing, the app's page while listening
            "ctrl-," if self.posture == crate::Posture::Perform => return self.toggle_overlay(Overlay::Settings, cx),
            "ctrl-," => {
                if self.page == crate::Page::Settings {
                    return self.leave_settings(cx);
                }
                return self.set_page(crate::Page::Settings, cx);
            }
            "ctrl-1" => return self.set_posture(crate::Posture::Listen, cx),
            "ctrl-2" => return self.set_posture(crate::Posture::Perform, cx),
            "?" | "shift-/" | "shift-?" => return self.toggle_overlay(Overlay::Keys, cx),
            "escape" => {
                self.overlay = None;
                return cx.notify();
            }
            _ => {}
        }
        if self.page != crate::Page::Booth || self.overlay.is_some() {
            return;
        }
        if a.0 == "k" {
            self.booth.room = if self.booth.room == Room::Show { Room::Performance } else { Room::Show };
            return cx.notify();
        }
        let mut d = lock(&self.desk);
        match a.0 {
            "1" => d.toggle_play(0),
            "2" => d.toggle_play(1),
            "q" => d.toggle_sync(0),
            "w" => d.toggle_sync(1),
            "z" => d.start_in_step(0),
            "x" => d.start_in_step(1),
            "f" => d.kill(0, 0),
            "g" => d.kill(1, 0),
            "a" => {
                let on = d.snapshot().auto;
                d.set_auto(!on);
            }
            "m" => d.mix_now(),
            "s" | "n" => d.not_that(),
            "[" => d.loop_beats(0, 16.0),
            "]" => d.loop_beats(1, 16.0),
            "left" | "right" => {
                let dir = if a.0 == "left" { -1.0 } else { 1.0 };
                let x = d.crossfader() + dir * 0.05;
                d.hand_crossfader(x);
            }
            "shift-left" | "shift-right" => {
                let m = d.master();
                d.nudge_by(m, if a.0 == "shift-left" { -0.01 } else { 0.01 });
            }
            "h" => d.show(ShowHand::Hit),
            "b" => {
                let on = !d.stage().blackout;
                d.show(ShowHand::Blackout(on));
            }
            "," => d.show(ShowHand::Previous),
            "." => d.show(ShowHand::Next),
            "j" => d.show(ShowHand::Mosh),
            "l" => {
                let held = d.stage().held;
                d.show(ShowHand::Hold(!held));
            }
            "v" => {
                let on = !d.stage().freeze;
                d.show(ShowHand::Freeze(on));
            }
            _ => {
                drop(d);
                match a.0 {
                    "p" => self.booth.plan_open = !self.booth.plan_open,
                    "e" => {
                        self.prefs.club_fx = !self.prefs.club_fx;
                        self.prefs.save();
                    }
                    // C: every side panel folded away, and back as they were
                    "c" => {
                        let (st, au) = (self.prefs.stage_panel, self.prefs.club_auto_dj);
                        if st || au {
                            self.booth.folded = Some((st, au));
                            self.prefs.stage_panel = false;
                            self.prefs.club_auto_dj = false;
                        } else {
                            let (st, au) = self.booth.folded.take().unwrap_or((true, false));
                            self.prefs.stage_panel = st;
                            self.prefs.club_auto_dj = au;
                        }
                        self.prefs.save();
                    }
                    "+" | "=" => self.booth.zoom = (self.booth.zoom * 1.25).clamp(40.0, 320.0),
                    "-" => self.booth.zoom = (self.booth.zoom * 0.8).clamp(40.0, 320.0),
                    _ => {}
                }
            }
        }
        cx.notify();
    }
}

// ---- the page ----

pub fn page(this: &mut WetOwl, snap: &Snapshot, browser: AnyElement, side: Option<AnyElement>, window: &mut Window, cx: &mut gpui::Context<WetOwl>) -> AnyElement {
    let l = look();
    let desk = this.desk.clone();
    {
        let d = lock(&desk);
        for k in 0..2 {
            let id = snap.decks[k].record.id;
            let n = 300;
            let wl = d.wave_len(k);
            let fresh = this.booth.overview[k].as_ref().is_some_and(|o| o.0 == id && o.1 == n && o.2 == wl);
            if !fresh {
                this.booth.overview[k] = Some((id, n, wl, d.rb_overview(k, n)));
            }
        }
    }
    for k in 0..2 {
        if let Some(lp) = snap.decks[k].looped {
            this.booth.loop_was[k] = lp;
        }
    }
    if this.booth.room != Room::Performance {
        let room = match this.booth.room {
            Room::Board => crate::board::view(this, l, cx).into_any_element(),
            _ => crate::show::view(this, snap, l, window, cx).into_any_element(),
        };
        let prompt = crate::faves::prompt(this, l, cx);
        return div().size_full().relative().flex().flex_col().gap(px(G)).p(px(4.)).bg(c(l.ground)).child(room).children(prompt).into_any_element();
    }
    let fx_on = this.prefs.club_fx;
    // the side panels narrower where the browser would be squeezed
    let content_w = this.win_w - if this.sidebar_shown() { lumen_ui::theme::SIDEBAR_W } else { 0.0 };
    let side_w = if content_w < 1350.0 { 300.0 } else { 380.0 };
    let rest = div().flex_1().min_h_0().flex().gap(px(G)).child(panel(l).flex_1().min_w_0().overflow_hidden().child(browser)).children(side.map(|s| div().w(px(side_w)).flex_none().child(s)));
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(G))
        .p(px(4.))
        .bg(c(l.ground))
        .when(fx_on, |d| d.child(fx_panel(this, l, cx)))
        .child(if this.booth.plan_open { crate::plan::view(this, l, lanes_h(this.win_h), cx).into_any_element() } else { lanes(this, snap, l).into_any_element() })
        .child(div().flex_none().h(px(258.)).flex().gap(px(G)).child(deck(this, snap, 0, l, cx)).child(mixer(desk.clone(), snap, l, cx)).child(deck(this, snap, 1, l, cx)))
        .child(strip(this, snap, l, cx))
        .child(rest)
        .child(canvas(|_, _, _| (), move |_, _, window, _| release_all(desk.clone(), window)).size_0())
        .into_any_element()
}

/// The booth in the window's toolbar, laid out as the music's so a hand finds it: at the
/// left the transport (the Auto DJ, Mix now, Not that); in the middle the LCD (the record
/// the room hears: its cover, title and deck, tempo and key, what drives it, the set's time);
/// at the right the level, the side panels (Up Next, the stage, the effects), what is
/// connected, the booth's settings.
pub fn toolbar(this: &mut WetOwl, s: &Snapshot, window: &mut Window, cx: &mut gpui::Context<WetOwl>) -> Div {
    use lumen_ui::controls::{capsule, capsule_button, round_button, slider};
    let l = look();
    let p = pal();
    let m = s.decks.iter().position(|d| d.master).unwrap_or(0);
    let heard = &s.decks[m];
    let set = s.set_seconds as u64;
    let (stage_on, auto_on, fx_on) = (this.prefs.stage_panel, this.prefs.club_auto_dj, this.prefs.club_fx);
    let fx_lit = lock(&this.desk).fx_units().iter().any(|u| u.on);
    let cpu = (s.load.average * 100.0).clamp(0.0, 100.0) as f32;
    let planned = s.mix.as_ref().is_some_and(|x| !x.mixing);
    // the transport: the Auto DJ on and off, Mix now (Space), Not that
    let transport = capsule("bt-transport")
        .child(capsule_button("bt-auto", "media-playlist-shuffle", true, s.auto).tooltip(tip(if s.auto { "The Auto DJ is mixing: off, and the decks are yours  (A)" } else { "The Auto DJ mixes the next record in  (A)" })).on_click(cx.listener(|this, _, _, cx| {
            let mut d = lock(&this.desk);
            let on = d.snapshot().auto;
            d.set_auto(!on);
            cx.notify();
        })))
        .child(capsule_button("bt-mixnow", "media-skip-forward", planned, false).tooltip(tip("Mix now: the next record comes in on the next bar  (Space)")).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).mix_now();
            cx.notify();
        })))
        .child(capsule_button("bt-notthat", "edit-delete", planned, false).tooltip(tip("Not that: another record for the next mix  (N)")).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).not_that();
            cx.notify();
        })));
    // what drives the music: a list in order, the Auto DJ, or the hands
    let (source, mixable) = match (&s.player, s.auto) {
        (Some(pv), _) => (format!("In order · {}", pv.name), true),
        (None, true) => ("Auto DJ".to_owned(), false),
        (None, false) => ("Your hands".to_owned(), false),
    };
    let lcd = {
        let base = div()
            .id("bt-lcd")
            .relative()
            .flex_shrink(1.)
            .w(px(crate::toolbar::LCD_W))
            .min_w(px(280.))
            .h(px(40.))
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(6.))
            .when(!lumen_ui::glass::available(), |d| d.bg(gpui::rgba(p.capsule)).border_1().border_color(gpui::rgba(p.hairline)))
            .child(lumen_ui::glass::region_live(10.0, lumen_ui::glass::Material::Control, "bt-lcd".into()));
        let base = lumen_ui::interact::attach(base, "bt-lcd".into());
        let path = (heard.record.id != 0).then(|| this.covers.get(&mut lock(&this.desk), &heard.record)).flatten();
        let title = if heard.record.title.is_empty() { "Nothing on the decks".to_owned() } else { heard.record.title.clone() };
        let frac = if heard.length > 0.0 { (heard.heard / heard.length) as f32 } else { 0.0 };
        let sub = format!("Deck {} · {:.1} BPM{}", m + 1, s.master_bpm, if heard.record.key.is_empty() { String::new() } else { format!(" · {}", heard.record.key) });
        let chip = div()
            .id("bt-source")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(20.))
            .px(px(8.))
            .rounded_full()
            .bg(gpui::rgba(p.hover))
            .text_size(px(11.))
            .text_color(c(if s.auto { p.accent } else { p.text_dim }))
            .child(div().max_w(px(150.)).truncate().child(source))
            .when(mixable, |d| {
                d.cursor_pointer()
                    .hover(|st| st.bg(gpui::rgba(p.pressed)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c(p.accent)).child("· Mix it"))
                    .tooltip(tip("The Auto DJ mixes the rest of this list from now (beatmatched) instead of fading one into the next"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        lock(&this.desk).mix_list();
                        this.toast("The Auto DJ mixes the list from now");
                        cx.notify();
                    }))
            });
        base.child(div().flex_none().child(crate::music::cover(path, &heard.record, 30., 5.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(div().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(c(p.text)).child(title))
                    .child(div().truncate().text_size(px(11.)).text_color(c(p.text_dim)).child(sub)),
            )
            .child(chip)
            .child(div().flex_none().w(px(58.)).flex().flex_col().items_end().child(words("Set", 9., p.text_dim)).child(words(format!("{}:{:02}:{:02}", set / 3600, set / 60 % 60, set % 60), 12., p.text).font_family(mono())))
            // where the heard record is: a hairline along the foot
            .child(
                div().absolute().left(px(46.)).right(px(8.)).bottom(px(2.)).h(px(2.)).rounded_full().bg(gpui::rgba(p.pressed)).child(div().h_full().w(gpui::relative(frac.clamp(0.0, 1.0))).rounded_full().bg(c(if heard.playing { p.text_dim } else { p.text_dim }))),
            )
    };
    let desk = this.desk.clone();
    let level = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .child(symbol(if s.master_level <= 0.001 { "audio-volume-muted" } else { "audio-volume-low" }, 13., p.text_dim))
        .child(slider("bt-level", s.master_level, 86., window, move |v, window, _| {
            lock(&desk).set_master_level(v);
            window.refresh();
        }))
        .child(symbol("audio-volume-high", 13., p.text_dim));
    let fx_btn = div()
        .id("bt-fx")
        .flex_none()
        .h(px(26.))
        .min_w(px(30.))
        .px(px(6.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(fx_on, |d| d.bg(gpui::rgba(p.pressed)))
        .hover(|d| d.bg(gpui::rgba(p.hover)))
        .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(c(if fx_lit { CUE } else if fx_on { p.text } else { p.text_dim })).child("FX"))
        .tooltip(tip("The effects over the waveforms  (E)"))
        .on_click(cx.listener(|this, _, _, cx| {
            this.prefs.club_fx = !this.prefs.club_fx;
            this.prefs.save();
            cx.notify();
        }));
    let panels = capsule("bt-panels")
        .child(capsule_button("bt-upnext", "view-queue", true, auto_on).tooltip(tip("Up Next: the Auto DJ's next mix and what comes after, beside the browser")).on_click(cx.listener(|this, _, _, cx| {
            this.prefs.club_auto_dj = !this.prefs.club_auto_dj;
            this.prefs.save();
            cx.notify();
        })))
        .child(capsule_button("bt-stage", "weather-clear", true, stage_on).tooltip(tip("The show's picture beside the browser  (C: every side panel)")).on_click(cx.listener(|this, _, _, cx| {
            this.prefs.stage_panel = !this.prefs.stage_panel;
            this.prefs.save();
            cx.notify();
        })))
        .child(fx_btn);
    let _ = (l, cpu);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(transport)
        .child(div().flex_1().min_w(px(8.)))
        .child(lcd)
        .child(div().flex_1().min_w(px(8.)))
        .child(level)
        .child(panels)
        .child(status_icons(this, s, l, cx))
        .child(round_button("bt-settings", "emblem-system", 32., 15.).tooltip(tip("Booth settings: sound, the stage, the gear  (Ctrl ,)")).on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Settings, cx))))
}

/// What is connected: the stage, the controllers, the house, rekordbox; each lit, busy or in
/// trouble, its tip says how.
fn status_icons(this: &mut WetOwl, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let d = lock(&this.desk);
    let stage = d.stage();
    let controllers = d.controllers();
    let house = d.house().map(|(sv, u)| (sv.trim_start_matches("https://").to_owned(), u.map(str::to_owned)));
    let signing = d.library().signing_in;
    let following = d.following().is_some();
    drop(d);
    let icon = |id: &'static str, sym: &'static str, state: u8, t: String| {
        // 0 off, 1 on, 2 busy, 3 trouble
        let col = match state {
            1 => PLAY,
            2 => CUE,
            3 => HOT,
            _ => l.muted,
        };
        div().id(id).size(px(24.)).rounded(px(4.)).flex().items_center().justify_center().hover(|s| s.bg(c(mix(l.raised, l.text, 0.06)))).tooltip(tip(t)).child(symbol(sym, 14., col))
    };
    let (st, t) = if let Some(tr) = &stage.trouble {
        (3, format!("The stage: {tr}"))
    } else if stage.stages > 0 {
        (1, "The stage is showing".to_owned())
    } else if stage.starting {
        (2, "The stage window is opening".to_owned())
    } else {
        (0, "The stage is closed".to_owned())
    };
    let stage_i = icon("st-stage", "weather-clear", st, t);
    let (st, t) = if controllers.is_empty() {
        (0, "No controller found".to_owned())
    } else {
        let lines: Vec<String> = controllers.iter().map(|c| match &c.trouble { None => format!("{} · {}", c.name, c.layout), Some(why) => format!("{}: {why}", c.name) }).collect();
        (if controllers.iter().all(|c| c.trouble.is_none()) { 1 } else { 3 }, lines.join("\n"))
    };
    let ctl_i = icon("st-ctl", "input-gaming", st, t).on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Controllers, cx)));
    let (st, t) = match &house {
        _ if signing => (2, "Signing in…".to_owned()),
        Some((sv, Some(u))) => (1, format!("Signed in to the house: {u} at {sv}")),
        Some((sv, None)) => (1, format!("Signed in to the house at {sv}")),
        None => (0, "Not signed in to the house".to_owned()),
    };
    let house_i = icon("st-house", "user-home", st, t);
    let rb_words = lock(&this.desk).following().map(|v| crate::overlays::summary(&v));
    let rb = following.then(|| {
        let (st, t) = rb_words.unwrap_or((1, "Following rekordbox".to_owned()));
        icon("st-rb", "media-playlist-repeat", st, t).on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Rekordbox, cx)))
    });
    // the sound's load: only said when it runs short of time
    let cpu = (s.load.average * 100.0).clamp(0.0, 100.0) as f32;
    let load = (cpu > 60.0).then(|| icon("st-load", "dialog-warning", if cpu > 85.0 { 3 } else { 2 }, format!("The sound's load: {cpu:.0} % of the time it has (late: {})", s.load.late)));
    div().flex().items_center().gap(px(2.)).child(stage_i).child(ctl_i).child(house_i).children(rb).children(load)
}

// ---- the effects ----

/// rekordbox's effect panel: FX1, FX2, the RELEASE FX, the SOUND COLOR FX.
fn fx_panel(this: &mut WetOwl, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let units = lock(&this.desk).fx_units();
    let color = lock(&this.desk).color_fx();
    let sep = || div().w(px(1.)).bg(c(l.line)).my(px(2.));
    let unit = |u: usize| {
        let f = units[u].clone();
        let lvl_desk = this.desk.clone();
        let kind = f.kind;
        let row1 = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(words(["FX1", "FX2"][u], 11., l.muted).font_weight(FontWeight::SEMIBOLD).w(px(26.)))
            .child(button(("fx-on", u), "ON", f.on, LIT, l).w(px(40.)).h(px(22.)).tooltip(tip("The effect on and off (its echoes ring out)")).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).toggle_fx(u);
                cx.notify();
            })))
            .child(button(("fx-prev", u), "‹", false, LIT, l).w(px(20.)).h(px(22.)).ml(px(4.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).select_fx(u, -1);
                cx.notify();
            })))
            .child(
                button(("fx-name", u), f.kind.name(), false, LIT, l)
                    .w(px(108.))
                    .h(px(22.))
                    .tooltip(tip("The next effect · right-click: every one"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).select_fx(u, 1);
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                        use lumen_ui::menu::Item;
                        let items = BeatFxKind::ALL.into_iter().map(|k| Item::new(k.name(), BoothPick(Pick::FxKind(u, k))).checked(k == kind)).collect();
                        lumen_ui::menu::open(window, e.position, items, cx);
                    }),
            )
            .child(button(("fx-next", u), "›", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).select_fx(u, 1);
                cx.notify();
            })))
            .child(div().flex_1())
            .children([("1", Target::Deck(0)), ("2", Target::Deck(1)), ("M", Target::Master)].into_iter().enumerate().map(|(i, (w, t))| {
                button(SharedString::from(format!("fx-to-{u}-{i}")), w, f.target == t, LIT, l)
                    .w(px(24.))
                    .h(px(22.))
                    .tooltip(tip(match t {
                        Target::Deck(d) => format!("On deck {}", d + 1),
                        Target::Master => "On the master".to_owned(),
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).set_fx_target(u, t);
                        cx.notify();
                    }))
            }));
        let tapped = f.bpm.is_some();
        let row2 = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(button(("fx-b-less", u), "‹", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).step_fx_beats(u, -1);
                cx.notify();
            })))
            .child(well(l).w(px(44.)).h(px(22.)).child(words(value_words(f.kind, f.beats), 12., CUE).font_family(mono()).font_weight(FontWeight::SEMIBOLD)))
            .child(button(("fx-b-more", u), "›", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).step_fx_beats(u, 1);
                cx.notify();
            })))
            .child(
                button(("fx-tap", u), f.bpm.map(|b| format!("{b:.0}")).unwrap_or("TAP".into()), tapped, CUE, l)
                    .w(px(44.))
                    .h(px(22.))
                    .ml(px(6.))
                    .tooltip(tip(if tapped { "Tapped: tap again, or right-click for AUTO (the deck's tempo)" } else { "AUTO: the deck's tempo · tap in time to set one" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).tap_fx(u);
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).auto_fx_tempo(u);
                        cx.notify();
                    })),
            )
            .child(words("LEVEL", 9., l.muted).font_weight(FontWeight::SEMIBOLD).ml(px(8.)))
            .child(slide(400 + u as u32, f.level, false, Some(0.5), l, move |v| lock(&lvl_desk).set_fx_level(u, v)).flex_1().h(px(20.)))
            .child(words(format!("{:.0}%", f.level * 100.0), 10.5, l.text).font_family(mono()).w(px(34.)));
        div().flex_1().min_w(px(300.)).flex().flex_col().justify_between().child(row1).child(row2)
    };
    // the release (FX1's)
    let f0 = units[0].clone();
    let all = ReleaseFxKind::ALL;
    let ri = all.iter().position(|k| *k == f0.release).unwrap_or(0) as i32;
    let pick = move |dir: i32| all[(ri + dir).rem_euclid(all.len() as i32) as usize];
    let rb = f0.release_beats;
    let hold_desk = this.desk.clone();
    let releasing = f0.releasing || HELD.get() == Some(Held::Release);
    let release = div()
        .w(px(200.))
        .flex_none()
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .flex()
                .gap(px(2.))
                .child(button("rfx-prev", "‹", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).set_release_kind(0, pick(-1));
                    cx.notify();
                })))
                .child(well(l).flex_1().h(px(22.)).child(words(format!("RELEASE · {}", f0.release.name()), 9.5, l.text)))
                .child(button("rfx-next", "›", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).set_release_kind(0, pick(1));
                    cx.notify();
                }))),
        )
        .child(
            div()
                .flex()
                .gap(px(2.))
                .child(button("rfx-b-less", "‹", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).set_release_beats(0, rb / 2.0);
                    cx.notify();
                })))
                .child(well(l).w(px(36.)).h(px(22.)).child(words(beat_words(rb), 12., CUE).font_family(mono()).font_weight(FontWeight::SEMIBOLD)))
                .child(button("rfx-b-more", "›", false, LIT, l).w(px(20.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).set_release_beats(0, rb * 2.0);
                    cx.notify();
                })))
                .child(button("rfx-hold", "HOLD", releasing, LIT, l).flex_1().h(px(22.)).ml(px(4.)).tooltip(tip("Held: the release over FX1's deck (and FX1 off); let go: back")).on_mouse_down(MouseButton::Left, move |_, window, _| {
                    HELD.set(Some(Held::Release));
                    lock(&hold_desk).release_fx(0, true);
                    window.refresh();
                })),
        );
    // the sound colour
    let param_desk = this.desk.clone();
    let colour = div()
        .flex_1()
        .min_w(px(200.))
        .flex()
        .gap(px(6.))
        .child(
            div().flex_1().flex().flex_col().justify_between().children([0usize, 3].map(|row| {
                div().flex().gap(px(3.)).children(ColorFxKind::ALL[row..row + 3].iter().enumerate().map(|(i, &k)| {
                    button(("cfx", row + i), k.name(), color.kind == k, CUE, l).flex_1().h(px(22.)).tooltip(tip("The channel knobs (CFX) turn this")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).set_color_fx(k);
                        cx.notify();
                    }))
                }))
            })),
        )
        .child(div().flex().flex_col().items_center().justify_center().child(knob(500, color.param, false, 0.5, l, move |v| lock(&param_desk).set_color_param(v))).child(words("PARAM", 7.5, l.muted)));
    panel(l).flex_none().h(px(64.)).px(px(8.)).py(px(6.)).flex().gap(px(10.)).child(unit(0)).child(sep()).child(unit(1)).child(sep()).child(release).child(sep()).child(colour)
}

// ---- the waveforms ----

/// The two lanes' height: smaller on a short window, so the browser keeps its rows.
fn lanes_h(win_h: f32) -> f32 {
    if win_h < 860.0 {
        128.0
    } else if win_h < 1000.0 {
        160.0
    } else {
        190.0
    }
}

/// The two enlarged waveforms, the deck's number at the left of each (lit: the master; a bar
/// while it decodes); the wheel zooms, a hand moves the record.
fn lanes(this: &mut WetOwl, s: &Snapshot, l: Look) -> Stateful<Div> {
    let style = match this.prefs.wave_style {
        WaveStyle::WetOwl => WaveStyle::ThreeBand,
        st => st,
    };
    let groups = this.prefs.bar_groups;
    let zoom = this.booth.zoom;
    let loop_was = this.booth.loop_was;
    let lane = |d: usize| {
        let desk = this.desk.clone();
        let v = s.decks[d].clone();
        let loaded = v.record.id != 0 || v.length > 0.0;
        let num = div()
            .w(px(20.))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .pt(px(4.))
            .pb(px(4.))
            .bg(c(if v.master { mix(l.panel, l.text, 0.08) } else { l.panel }))
            .child(words((d + 1).to_string(), 13., if v.master { MASTER } else { l.text }).font_weight(FontWeight::SEMIBOLD))
            .when(v.decoded < 1.0 && loaded, |x| x.child(div().w(px(12.)).h(px(2.)).bg(c(l.well)).child(div().h_full().w(px(12. * v.decoded.max(0.))).bg(c(LIT)))));
        let vv = v.clone();
        let lw_desk = desk.clone();
        let wave = canvas(
            move |b, _, _| {
                let w = f32::from(b.size.width);
                let dk = lock(&lw_desk);
                let pps = zoom as f64 * 128.0 / 60.0 / vv.tempo.clamp(0.25, 4.0);
                let lw = (vv.record.id != 0 || vv.length > 0.0).then(|| dk.lane_wave_at(d, vv.heard, w, 2.0, pps, true));
                let bar = dk.bar_at(d, vv.heard);
                (lw, bar)
            },
            move |b, (lw, bar): (Option<LaneWave>, Option<(i64, usize)>), window, cx| {
                let (x0, y0, w, h) = fx(b);
                let r = R { x: x0, y: y0, w, h };
                rect(window, x0, y0, w, h, c(l.lane));
                let play = x0 + w / 2.;
                window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                    if let Some(lw) = &lw {
                        let x = |lx: f32| x0 + lx;
                        wave::hatch(window, r, x0, x(lw.start));
                        wave::hatch(window, r, x(lw.end), x0 + w);
                        let anchor = Anchor::Up(0.64);
                        let under = anchor.under(r);
                        let phrases: Vec<_> = lw.lines.phrases.iter().map(|(a, b, ph)| (x(*a), x(*b), ph.clone())).collect();
                        wave::phrase_band(window, cx, under, &phrases, 0.82, true);
                        wave::columns(window, r, &lw.rb, x0 + lw.x0, lw.bin_w, &Columns { style, anchor, gain: 1.0, reflect: if under.h > 24.0 { 0.45 } else { 0.0 }, heard: None });
                        wave::grid(window, cx, r, &lw.lines, groups);
                        if let Some(a) = lw.arriving.map(x).filter(|a| *a > x0 && *a < x0 + w) {
                            rect(window, a, y0, x0 + w - a, h, c_a(0, 0.24));
                            vline(window, a, y0, y0 + h, 1.0, c_a(0xffffff, 0.27));
                        }
                        // the loop (its last place kept)
                        let (la, lb) = loop_was[d];
                        if v.looped.is_some() && lb > la {
                            let tx = |t: f64| play + ((t - lw.heard) * lw.px_per_s) as f32;
                            wave::loop_band(window, r, tx(la), tx(lb), 1.0);
                            if let Some(bt) = v.loop_beats {
                                let ws = wave::loop_words(bt);
                                let tw = paint::text_width(window, &ws, 9.5, FontWeight::SEMIBOLD) + 12.0;
                                paint::rect_r(window, tx(la) + 6.0, y0 + 6.0, tw, 16.0, 3.0, c_a(wave::LOOP, 0.9));
                                text(window, cx, point(px(tx(la) + 6.0 + tw / 2.), px(y0 + 14.0)), 0.5, 0.5, &ws, 9.5, c(0x0E0E0F), FontWeight::SEMIBOLD, false);
                            }
                        }
                        for &m in &lw.lines.memory {
                            wave::memory_cue(window, r, x(m), false);
                        }
                        if let Some(cu) = lw.lines.cue {
                            wave::cue_point(window, r, x(cu), false);
                        }
                        for (px_, i, pad) in &lw.lines.pads {
                            let look = v.looks[*i].as_ref();
                            let name = look.map(|l| l.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| pad_label(pad.auto));
                            let tag = ((b'A' + *i as u8) as char).to_string();
                            wave::hot_cue(window, cx, r, x(*px_), &tag, Some(&name), wave::hot_cue_colour(*i, look), false);
                        }
                    }
                    vline(window, play, y0, y0 + h, 2.0, c(0xffffff));
                    if let Some((bar, beat)) = bar.filter(|_| lw.is_some()) {
                        // under a hot cue's name by the playhead it would be drawn over: at the foot
                        let clash = lw.as_ref().is_some_and(|lw| lw.lines.pads.iter().any(|(px_, _, _)| (x0 + px_ - play) > -12.0 && (x0 + px_ - play) < 140.0));
                        wave::beat_count(window, cx, play + 44.0, if clash { y0 + h - 18.0 } else { y0 + 3.0 }, bar, beat);
                    }
                });
                // the hand: dragged, the record goes with it; clicked while parked, it goes there
                let pps = lw.as_ref().map(|l| l.px_per_s).unwrap_or(0.0);
                let heard = lw.as_ref().map(|l| l.heard).unwrap_or(0.0);
                let playing = v.playing;
                let down_desk = desk.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                    if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) && pps > 0.0 {
                        let mut dk = lock(&down_desk);
                        if !playing {
                            dk.seek_to(d, (heard + (f32::from(e.position.x) - play) as f64 / pps).max(0.0));
                        }
                        dk.scratch(d, true);
                        HELD.set(Some(Held::Lane(d, f32::from(e.position.x))));
                        window.refresh();
                    }
                });
                let move_desk = desk.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                    if let Some(Held::Lane(k, was)) = HELD.get()
                        && phase.bubble()
                        && k == d
                        && pps > 0.0
                    {
                        let x = f32::from(e.position.x);
                        lock(&move_desk).scratch_by(d, -((x - was) as f64) / pps);
                        HELD.set(Some(Held::Lane(d, x)));
                        window.refresh();
                    }
                });
            },
        )
        .flex_1()
        .h_full();
        div().flex_1().flex().gap(px(1.)).child(num).child(wave)
    };
    let zoom_w = this.booth.zoom;
    let lanes_h = lanes_h(this.win_h);
    div()
        .id("lanes")
        .flex_none()
        .h(px(lanes_h))
        .flex()
        .flex_col()
        .gap(px(G))
        .child(lane(0))
        .child(lane(1))
        .on_scroll(move |e: &ScrollEvent, window, cx| {
            let dy = f32::from(e.delta.pixel_delta(px(20.)).y);
            if dy.abs() > 0.1 {
                ZOOM.set(Some((zoom_w * 1.0015f32.powf(dy * 4.0)).clamp(40.0, 320.0)));
                window.refresh();
                cx.stop_propagation();
            }
        })
}

thread_local! {
    /// The zoom asked for by the wheel, taken by the next frame.
    pub static ZOOM: Cell<Option<f32>> = const { Cell::new(None) };
}

/// A pad placed by the booth: its word ("drop", "break" …); by hand: "".
/// A pad's name as each look writes it: "DROP" (rekordbox's) or "Drop".
fn pad_label(k: Option<wo_deskcore::PadKind>) -> String {
    let n = pad_name(k);
    if theme::mode() == Mode::Rekordbox {
        return n.to_uppercase();
    }
    let mut ch = n.chars();
    ch.next().map(|f| f.to_uppercase().chain(ch).collect()).unwrap_or_default()
}

fn pad_name(k: Option<wo_deskcore::PadKind>) -> String {
    use wo_deskcore::PadKind;
    match k {
        Some(PadKind::Intro) => "Intro",
        Some(PadKind::Drop) => "Drop",
        Some(PadKind::Break) => "Break",
        Some(PadKind::Out) => "Out",
        None => "Cue",
    }
    .to_string()
}

// ---- the decks ----

/// A deck: its record on top (cover, title, artist, tempo, key, KEY SYNC / KEY SHIFT, time
/// left large, SYNC and MASTER), the overview and phrases, then the pads, the loop box, CUE
/// and PLAY, the jog ring, SLIP/Q/MT.
fn deck(this: &mut WetOwl, s: &Snapshot, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Stateful<Div> {
    let v = s.decks[d].clone();
    let other = s.decks[1 - d].clone();
    let desk = this.desk.clone();
    let left = (v.length - v.heard).max(0.0);
    let warn = v.playing && v.length > 0.0 && left < 30.0;
    let playable = v.record.playable();
    let cover = if playable { this.covers.get(&mut lock(&desk), &v.record) } else { None };
    let cover_el: AnyElement = match cover {
        Some(p) => gpui::img(p).size(px(34.)).rounded(px(2.)).object_fit(gpui::ObjectFit::Cover).flex_none().into_any_element(),
        None if playable => div().size(px(34.)).rounded(px(2.)).flex_none().bg(c(v.record.cover_rgb.unwrap_or(l.raised))).flex().items_center().justify_center().child(words(v.record.initials(), 11., 0xffffff)).into_any_element(),
        None => div().size(px(34.)).flex_none().into_any_element(),
    };
    use wo_deskcore::records::{semis_to, shift_camelot};
    let key_now = shift_camelot(&v.record.key, v.key_semis);
    let in_key = !v.record.key.is_empty() && semis_to(&key_now, &shift_camelot(&other.record.key, other.key_semis)) == Some(0);
    let kw = format!("{} {}", if key_now.is_empty() { "—" } else { &key_now }, if v.key_semis == 0 { "±0".to_owned() } else { format!("{:+}", v.key_semis) });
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
                .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(c(if playable { l.text } else { l.muted })).child(if playable { v.record.title.clone() } else { "No record".into() }))
                .child(div().truncate().text_size(px(11.)).text_color(c(l.muted)).child(v.record.artist.clone())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(div().flex().gap(px(8.)).child(words(format!("{:.2}", v.bpm), 13., l.text).font_family(mono())).child(words(key_now.clone(), 12., if v.key_semis != 0 { CUE } else { l.muted }).font_weight(FontWeight::SEMIBOLD)))
                .child(words(format!("{:+.1}% ±{:.0}", (v.rate - 1.0) * 100.0, v.range * 100.0), 10., l.muted).font_family(mono())),
        )
        .child(div().flex().flex_col().items_end().child(words(format!("-{}", mmss(left)), 19., if warn { CUE } else { l.text }).font_family(mono()).font_weight(FontWeight::SEMIBOLD)).child(words(mmss(v.heard), 11., l.muted).font_family(mono())))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .w(px(70.))
                .child(button(("key-sync", d), "KEY SYNC", in_key && v.key_semis != 0, LIT, l).h(px(16.)).tooltip(tip("Its key to the other deck's, the fewest semitones away")).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).key_sync(d);
                    cx.notify();
                })))
                .child(
                    div()
                        .flex()
                        .h(px(16.))
                        .child(button(("key-less", d), "‹", false, LIT, l).w(px(14.)).h(px(16.)).tooltip(tip("A semitone down")).on_click(cx.listener(move |this, _, _, cx| {
                            lock(&this.desk).key_shift(d, -1);
                            cx.notify();
                        })))
                        .child(
                            div()
                                .id(("key-reset", d))
                                .flex_1()
                                .flex()
                                .justify_center()
                                .items_center()
                                .tooltip(tip("Its own key again (double-click)"))
                                .child(words(kw, 10., if v.key_semis != 0 { CUE } else { l.text }).font_weight(FontWeight::SEMIBOLD))
                                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                    if e.click_count() >= 2 {
                                        lock(&this.desk).key_reset(d);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(button(("key-more", d), "›", false, LIT, l).w(px(14.)).h(px(16.)).tooltip(tip("A semitone up")).on_click(cx.listener(move |this, _, _, cx| {
                            lock(&this.desk).key_shift(d, 1);
                            cx.notify();
                        }))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .w(px(70.))
                .child(button(("sync", d), "BEAT SYNC", v.synced, LIT, l).h(px(16.)).tooltip(tip(format!("In step with the other deck  ({})", ["Q", "W"][d]))).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).toggle_sync(d);
                    cx.notify();
                })))
                .child(button(("master", d), "MASTER", v.master, MASTER, l).h(px(16.)).tooltip(tip("The master: the deck the other syncs to and the Auto DJ mixes out of"))),
        );
    let overview = overview(this, &v, d, l);
    let body = div().flex_1().min_h_0().flex().gap(px(8.));
    let body = if d == 0 {
        body.child(pads_grid(this, &v, d, l, cx)).child(loops(this, &v, d, l, cx)).child(transport(desk.clone(), &v, d, l)).child(jog(this, &v, d, l, cx)).child(switches(&v, s.quantize, d, l, cx))
    } else {
        body.child(transport(desk.clone(), &v, d, l)).child(jog(this, &v, d, l, cx)).child(switches(&v, s.quantize, d, l, cx)).child(loops(this, &v, d, l, cx)).child(pads_grid(this, &v, d, l, cx))
    };
    // a record dragged from the browser lands here
    panel(l)
        .id(("deck", d))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(5.))
        .px(px(8.))
        .py(px(6.))
        .child(header)
        .child(overview)
        .child(body)
        .drag_over::<crate::music::Dragged>(|st, _, _, _| st.border_color(c(LIT)).border_2())
        .on_drop(cx.listener(move |this, dr: &crate::music::Dragged, _, cx| {
            if !dr.0.playable() {
                return;
            }
            let mut desk = lock(&this.desk);
            // the deck the room hears never takes a record by a drop: the other one does
            if desk.snapshot().decks[d].playing {
                drop(desk);
                this.toast(format!("Deck {} is playing · drop it on deck {}", d + 1, 2 - d));
            } else {
                desk.load_by_hand(d, dr.0.clone());
            }
            cx.notify();
        }))
}

/// The deck's overview: the whole record on its foot (heard darker), the phrases under it,
/// where it sings along the top, hot cues, memory cues, the loop, the CUE point; the
/// pointer's ghost and time; a click goes there.
fn overview(this: &mut WetOwl, v: &DeckView, d: usize, l: Look) -> Div {
    let desk = this.desk.clone();
    let bins = this.booth.overview[d].as_ref().map(|o| o.3.clone()).unwrap_or_default();
    let style = match this.prefs.wave_style {
        WaveStyle::WetOwl => WaveStyle::ThreeBand,
        st => st,
    };
    let (phrases, vocals) = {
        let dk = lock(&desk);
        (dk.phrases(d), dk.vocal_spans(d))
    };
    let v = v.clone();
    let strip = canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, cx| {
            let (x0, y0, w, h) = fx(b);
            rect(window, x0, y0, w, h, c(l.lane));
            let (bx, bw) = (x0 + 2., w - 4.);
            let len = v.length.max(1.0);
            let x_of = |t: f64| bx + bw * (t / len).clamp(0., 1.) as f32;
            let at = x_of(v.heard);
            let wr = R { x: bx, y: y0 + 5., w: bw, h: h - 10. };
            let band = R { x: bx, y: wr.bottom() - 3., w: bw, h: 3. };
            let ph: Vec<_> = phrases.iter().map(|p| (x_of(p.start), x_of(p.end), p.clone())).collect();
            wave::phrase_band(window, cx, band, &ph, 0.9, false);
            if !bins.is_empty() {
                let cols = R { x: bx, y: wr.y, w: bw, h: wr.h - 4. };
                wave::columns(window, cols, &bins, bx, bw / bins.len() as f32, &Columns { style, anchor: Anchor::Up(1.0), gain: 1.45, reflect: 0., heard: Some((at, 2.0)) });
            }
            for &(a, bb) in &vocals {
                let (xa, xb) = (x_of(a), x_of(bb));
                rect(window, xa, y0 + 1., (xb - xa).max(1.), 2., c(0x2E8BE6));
            }
            if let Some((a, bb)) = v.looped {
                wave::loop_band(window, wr, x_of(a), x_of(bb).max(x_of(a) + 2.0), 1.0);
            }
            for &m in &v.memory {
                let x = x_of(m);
                poly(window, &[(x - 3.5, wr.y - 2.), (x + 3.5, wr.y - 2.), (x, wr.y + 3.)], c(wave::MEMORY));
            }
            for (i, pad) in v.pads.iter().enumerate() {
                let Some(pad) = pad else { continue };
                let x = x_of(pad.at);
                let col = wave::hot_cue_colour(i, v.looks[i].as_ref());
                vline(window, x, wr.y, wr.bottom(), 1.0, c_a(col, 0.6));
                rect(window, x, wr.y - 2., 9., 9., c(col));
                text(window, cx, point(px(x + 4.5), px(wr.y + 2.5)), 0.5, 0.5, &((b'A' + i as u8) as char).to_string(), 7.5, c(0xffffff), FontWeight::SEMIBOLD, false);
            }
            if let Some(cu) = v.cue {
                let x = x_of(cu);
                poly(window, &[(x - 4., wr.bottom() + 2.), (x, wr.bottom() - 4.), (x + 4., wr.bottom() + 2.)], c(wave::CUE_POINT));
            }
            vline(window, at, wr.y - 2., wr.bottom() + 2., 2.0, c(0xffffff));
            // the pointer: a ghost playhead and its time
            if let Some(p) = HOVER.get().filter(|p| b.contains(p)) {
                let x = f32::from(p.x).clamp(bx, bx + bw);
                vline(window, x, wr.y, wr.bottom(), 1.0, c_a(0xffffff, 0.55));
                let t = (x - bx) as f64 / bw as f64 * len;
                text(window, cx, point(px(x + 4.), px(y0 + 2.)), 0.0, 0.0, &format!("→ {}", mmss(t)), 10., c(0xffffff), FontWeight::NORMAL, true);
            }
            let length = v.length;
            let seek = desk.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) && length > 0.0 {
                    let f = (f32::from(e.position.x) - bx) / bw;
                    lock(&seek).seek_to(d, length * f.clamp(0., 1.) as f64);
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() {
                    let was = HOVER.get().is_some_and(|p| b.contains(&p));
                    let now = b.contains(&e.position);
                    if now {
                        HOVER.set(Some(e.position));
                    } else if was {
                        HOVER.set(None);
                    }
                    if now || was {
                        window.refresh();
                    }
                }
            });
        },
    )
    .h(px(40.))
    .w_full();
    div().flex_none().child(strip)
}

thread_local! {
    static HOVER: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
}

/// The pads as rekordbox lists them: A–H in two columns, the mode under them (a click the
/// next, a right-click every one).
fn pads_grid(this: &mut WetOwl, v: &DeckView, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let mode = this.booth.pad_mode[d];
    let loops: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
    let jumps: [f64; 8] = [-1.0, 1.0, -2.0, 2.0, -4.0, 4.0, -8.0, 8.0];
    let parts = wo_deskcore::parts::Part::ALL;
    let held_fx = match HELD.get() {
        Some(Held::PadFx(k, i)) if k == d => Some(i),
        _ => None,
    };
    let n = if mode == PadMode::Parts { parts.len() } else { 8 };
    let cell = |i: usize| -> AnyElement {
        let base = div().id(("pad", d * 8 + i)).h(px(23.)).flex().items_center().gap(px(6.)).px(px(4.)).rounded(px(2.)).overflow_hidden();
        let plain = |b: Stateful<Div>, lit: bool| b.bg(c(if lit { mix(l.raised, LIT, 0.8) } else { l.raised })).when(!lit, |b| b.hover(|s| s.bg(c(mix(l.raised, l.text, 0.08)))));
        let tag = |w: String, lit: bool| words(w, 10.5, if lit { 0xffffff } else { l.text }).font_weight(FontWeight::SEMIBOLD);
        match mode {
            PadMode::HotCue => {
                let letter = ((b'A' + i as u8) as char).to_string();
                let col = wave::hot_cue_colour(i, v.looks[i].as_ref());
                let set = v.pads[i];
                let name = set.map(|p| v.looks[i].as_ref().map(|l| l.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| match p.auto {
                    Some(k) => pad_label(Some(k)),
                    None => mmss(p.at),
                }));
                let sq = div().size(px(14.)).flex_none().rounded(px(2.)).flex().items_center().justify_center().text_size(px(9.5)).font_weight(FontWeight::SEMIBOLD);
                let sq = if set.is_some() { sq.bg(c(col)).text_color(c(0xffffff)) } else { sq.border_1().border_color(c(l.line)).text_color(c(l.muted)) };
                plain(base, false)
                    .tooltip(tip(if set.is_some() { "Jump here · shift- or right-click clears" } else { "A hot cue here" }))
                    .child(sq.child(letter))
                    .child(div().truncate().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(l.text)).children(name))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).clear_pad(d, i);
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        let mut dk = lock(&this.desk);
                        if e.modifiers().shift && dk.snapshot().decks[d].pads[i].is_some() {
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
                plain(base, lit)
                    .child(tag(beat_words(b), lit))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_beats(d, b);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            PadMode::BeatJump => {
                let b = jumps[i];
                plain(base, false)
                    .child(tag(format!("{} {}", if b < 0.0 { "◀" } else { "▶" }, b.abs()), false))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).jump(d, b);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            PadMode::PadFx => {
                let (kind, beats, name) = PAD_FX[i];
                let lit = held_fx == Some(i);
                let desk = this.desk.clone();
                plain(base, lit)
                    .tooltip(tip("Held: the effect on this deck; let go: gone (its echo rings out)"))
                    .child(tag(name.to_string(), lit))
                    .on_mouse_down(MouseButton::Left, move |_, window, _| {
                        if HELD.get().is_none() {
                            HELD.set(Some(Held::PadFx(d, i)));
                            lock(&desk).pad_fx(d, kind, beats, true);
                            window.refresh();
                        }
                    })
                    .into_any_element()
            }
            PadMode::MemoryCue => match v.memory.get(i).copied() {
                Some(at) => plain(base, false)
                    .child(div().size(px(9.)).flex_none().child(canvas(|_, _, _| (), |b, _, window, _| {
                        let (x, y, w, h) = fx(b);
                        poly(window, &[(x, y), (x + w, y), (x + w / 2., y + h)], c(wave::MEMORY));
                    }).size_full()))
                    .child(words(mmss(at), 10.5, l.text).font_family(mono()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).seek_to(d, at);
                        cx.notify();
                    }))
                    .into_any_element(),
                None => base.bg(c(mix(l.panel, l.raised, 0.4))).into_any_element(),
            },
            PadMode::Parts => {
                let p = parts[i];
                let lit = v.part == p;
                plain(base, lit)
                    .child(tag(p.word().to_uppercase(), lit))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).set_part(d, p);
                        cx.notify();
                    }))
                    .into_any_element()
            }
        }
    };
    let rows = 4;
    let cols = n.div_ceil(rows);
    let grid = div().flex().gap(px(6.)).children((0..cols).map(|k| div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).children((0..rows).filter(|r| k * rows + r < n).map(|r| cell(k * rows + r)).collect::<Vec<_>>())).collect::<Vec<_>>());
    div()
        .flex_1()
        .min_w(px(120.))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(4.))
        .child(grid)
        .child(
            div().flex().when(d == 1, |x| x.justify_end()).child(
                button(("pad-mode", d), mode.name(), false, LIT, l)
                    .gap(px(4.))
                    .child(symbol("go-down", 9., l.text))
                    .w(px(104.))
                    .h(px(16.))
                    .tooltip(tip("The pads' mode · right-click: every one"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.booth.pad_mode[d] = this.booth.pad_mode[d].next();
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                        use lumen_ui::menu::Item;
                        let items = PadMode::ALL.into_iter().map(|m| Item::new(m.name(), BoothPick(Pick::PadMode(d, m))).checked(m == mode)).collect();
                        lumen_ui::menu::open(window, e.position, items, cx);
                    }),
            ),
        )
}

/// The loop box: an auto loop of the length shown (‹ › halve and double), or IN / OUT /
/// EXIT by hand; AU and MA choose.
fn loops(this: &mut WetOwl, v: &DeckView, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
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
                    .child(half(("in", d), "IN", v.loop_open, CUE).h(px(40.)).tooltip(tip("Loop in here (the cue point too)")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_in(d);
                        cx.notify();
                    })))
                    .child(half(("out", d), "OUT", by_hand, CUE).h(px(40.)).tooltip(tip("Loop out here: the loop plays")).on_click(cx.listener(move |this, _, _, cx| {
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
                    .tooltip(tip("A loop this many beats long from the bar (looping: let go). ‹ › set the length"))
                    .child(words(shown, 15., if auto_on { CUE } else { 0xE8E8EA }).font_family(mono()).font_weight(FontWeight::SEMIBOLD))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_toggle(d);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .child(half(("less", d), "‹", false, LIT).tooltip(tip("The loop half as long")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_len_step(d, -1);
                        cx.notify();
                    })))
                    .child(half(("more", d), "›", false, LIT).tooltip(tip("The loop twice as long")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).loop_len_step(d, 1);
                        cx.notify();
                    }))),
            );
    }
    col.child(
        div()
            .flex()
            .gap(px(3.))
            .child(half(("au", d), "AU", !manual, LIT).tooltip(tip("Auto beat loop")).on_click(cx.listener(move |this, _, _, cx| {
                this.booth.manual[d] = false;
                cx.notify();
            })))
            .child(half(("ma", d), "MA", manual, LIT).tooltip(tip("Manual loop: IN and OUT")).on_click(cx.listener(move |this, _, _, cx| {
                this.booth.manual[d] = true;
                cx.notify();
            }))),
    )
}

/// CUE and PLAY, round: CUE ringed orange (held: from the cue and back), PLAY green.
fn transport(desk: SharedDesk, v: &DeckView, d: usize, l: Look) -> Div {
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
        .child(words("CUE", 11., if on_cue || held { CUE } else { l.text }).font_weight(FontWeight::SEMIBOLD))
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
        .tooltip(tip(["Play 1  (1)", "Play 2  (2)"][d]))
        .child(symbol(if v.playing { "media-playback-pause" } else { "media-playback-start" }, 16., if v.playing { PLAY } else { l.text }))
        .on_click(move |_, window, _| {
            lock(&desk).toggle_play(d);
            window.refresh();
        });
    div().w(px(50.)).flex_none().flex().flex_col().items_center().justify_center().gap(px(10.)).child(cue).child(play)
}

/// The jog ring: the record's turn as a mark going round (a turn every 1.8 s), the CUE point
/// on the ring, the tempo in the middle; a hand on the ring is a hand on the record. − / + a
/// tempo step (held: on and on), 0 % back to the record's own tempo slowly.
fn jog(this: &mut WetOwl, v: &DeckView, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let (heard, cue, held, playable) = (v.heard, v.cue, v.held, v.record.playable());
    let ring_desk = desk.clone();
    let shown = format!("{:.2}", v.bpm);
    let (whole, frac) = shown.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((shown.clone(), "00".into()));
    let step_pct = if v.range <= 0.061 { 0.02 } else if v.range <= 0.161 { 0.04 } else { 0.5 };
    let step = step_pct / 100.0 / v.range.max(0.01);
    let (going, can, secs) = {
        let dk = lock(&desk);
        (dk.tempo_returning(d), dk.can_return(d), dk.tempo_return_secs())
    };
    let can_now = can && (v.pitch.abs() > 1e-6 || going.is_some());
    let tempo_btn = |id: &'static str, w: &'static str, dir: i8| {
        let desk = desk.clone();
        button((id, d), w, HELD.get() == Some(Held::Tempo(d, dir)), LIT, l).w(px(20.)).h(px(15.)).tooltip(tip(if dir < 0 { "Slower a step (held: on and on)" } else { "Faster a step (held: on and on)" })).on_mouse_down(MouseButton::Left, move |_, window, _| {
            let mut dk = lock(&desk);
            let p = dk.snapshot().decks[d].pitch;
            dk.set_pitch(d, (p + dir as f64 * step).clamp(-1.0, 1.0));
            HELD.set(Some(Held::Tempo(d, dir)));
            TEMPO_SINCE.set(Some(std::time::Instant::now()));
            window.refresh();
        })
    };
    // held: a step every frame after 0.4 s
    if let Some(Held::Tempo(k, dir)) = HELD.get()
        && k == d
        && TEMPO_SINCE.get().is_some_and(|t| t.elapsed().as_secs_f32() > 0.4)
    {
        let mut dk = lock(&desk);
        let p = dk.snapshot().decks[d].pitch;
        dk.set_pitch(d, (p + dir as f64 * step).clamp(-1.0, 1.0));
    }
    let tip_return = if !can {
        "Synced: this deck's tempo is the master's (SYNC off to take it back to its own)".to_owned()
    } else if going.is_some() {
        "Going back to the record's own tempo: press to stop where it is".to_owned()
    } else {
        format!("Back to the record's own tempo (0 %), slowly: over {secs:.0} s (Settings → Tempo return)")
    };
    let back = button(("tempo-return", d), "0 %", going.is_some(), LIT, l)
        .w(px(46.))
        .h(px(15.))
        .relative()
        .tooltip(tip(tip_return))
        .children(going.map(|k| div().absolute().bottom_0().left_0().h(px(2.)).w(px(46. * k as f32)).bg(c(0xffffff))))
        .on_click(cx.listener(move |this, _, _, cx| {
            if can_now {
                lock(&this.desk).tempo_return(d);
            }
            cx.notify();
        }));
    let side = 146.0;
    div()
        .size(px(side))
        .flex_none()
        .my_auto()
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
                        disc(window, point(ctr.x + px(rad * a.cos()), ctr.y + px(rad * a.sin())), 2.5, c(wave::MEMORY));
                    }
                    let angle = move |p: Point<Pixels>| f32::from(p.y - ctr.y).atan2(f32::from(p.x - ctr.x));
                    let inside = move |p: Point<Pixels>| {
                        let (dx, dy) = (f32::from(p.x - ctr.x), f32::from(p.y - ctr.y));
                        let r = (dx * dx + dy * dy).sqrt();
                        r <= rad + 6. && r >= rad * 0.62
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
                .gap(px(1.))
                .child(div().flex().items_end().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_color(c(l.text)).child(div().text_size(px(24.)).child(whole)).child(div().text_size(px(13.)).pb(px(3.)).child(format!(".{frac}"))))
                .child(words(format!("{:+.1}%", (v.rate - 1.0) * 100.0), 10., l.muted).font_family(mono()))
                .child(div().flex().gap(px(6.)).mt(px(3.)).child(tempo_btn("slower", "−", -1)).child(tempo_btn("faster", "+", 1)))
                .child(div().mt(px(2.)).child(back)),
        )
}

thread_local! {
    static TEMPO_SINCE: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// SLIP and Q at the top, MT at the foot.
fn switches(v: &DeckView, quantize: bool, d: usize, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    div()
        .w(px(42.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .py(px(4.))
        .child(button(("slip", d), "SLIP", v.slip, LIT, l).h(px(20.)).tooltip(tip("Slip: a scratch or a loop let go, the record goes on from where it would have been")).on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).toggle_slip(d);
            cx.notify();
        })))
        .child(button(("q", d), "Q", quantize, LIT, l).h(px(20.)).tooltip(tip("Quantize: cues and loops set by hand land on the beat")).on_click(cx.listener(move |this, _, _, cx| {
            let mut dk = lock(&this.desk);
            let q = dk.snapshot().quantize;
            dk.set_quantize(!q);
            cx.notify();
        })))
        .child(div().flex_1())
        .child(button(("mt", d), "MT", v.keylock, LIT, l).h(px(20.)).tooltip(tip("Master tempo: its key stays as its tempo moves")).on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).toggle_keylock(d);
            cx.notify();
        })))
}

// ---- the mixer and the strip ----

/// The Auto Gain under TRIM, as rekordbox shows it: "AG −6.2" (by hand ✎); dragged up and
/// down by hand (kept for the record), double-clicked back to the measured.
fn gain_tag(desk: SharedDesk, d: usize, a: &AutoGain, on: bool, l: Look) -> Stateful<Div> {
    let w = match (on, a.db) {
        (false, _) => "AG off".to_owned(),
        (true, None) => "AG …".to_owned(),
        (true, Some(db)) => format!("AG {}{:.1}{}", if db < 0.0 { "−" } else { "+" }, db.abs(), if a.source == Some(Source::Hand) { " ✎" } else { "" }),
    };
    let t = if !on {
        "Auto Gain is off (Settings › Booth)".to_owned()
    } else if let Some(db) = a.db {
        let measured = a.lufs.map(|l| format!(", measured at {l:.1} LUFS")).unwrap_or_default();
        let whose = match a.source {
            Some(Source::Hand) => "set by hand",
            Some(Source::House) => "the house's measurement (this Desk's own on the way)",
            _ => "brought to −14 LUFS",
        };
        format!("Auto Gain {db:+.1} dB: {whose}{measured}.\nDrag up or down to set it for this record (kept) · double-click: the measured value again")
    } else {
        "Auto Gain: the record is being measured".to_owned()
    };
    let col = if a.source == Some(Source::Hand) { HAND } else { l.muted };
    let db = a.db.unwrap_or(0.0);
    let reset = desk.clone();
    let drag_desk = desk.clone();
    div()
        .id(("gain", d))
        .tooltip(tip(t))
        .flex()
        .flex_col()
        .items_center()
        .child(words("TRIM", 7., l.muted))
        .child(words(w, 7., col))
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, _| {
            if !on {
                return;
            }
            if e.click_count >= 2 {
                lock(&reset).set_auto_gain(d, None);
            } else {
                HELD.set(Some(Held::Gain(d, f32::from(e.position.y), db)));
            }
            window.refresh();
        })
        .child(canvas(|_, _, _| (), move |_, _, window, _| {
            let desk = drag_desk.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if let Some(Held::Gain(k, y0, db0)) = HELD.get()
                    && phase.bubble()
                    && k == d
                {
                    let fine = e.modifiers.shift;
                    let now = db0 - (f32::from(e.position.y) - y0) * if fine { 0.02 } else { 0.1 };
                    lock(&desk).set_auto_gain(d, Some((now * 10.0).round() / 10.0));
                    window.refresh();
                }
            });
        }).size_0())
}

/// The narrow mixer: each channel TRIM (its Auto Gain under it), HIGH, MID, LOW, CUE (the
/// headphones), its fader and meter.
fn mixer(desk: SharedDesk, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let phones = lock(&desk).audio_view().headphones;
    let channel = |d: usize| {
        let v = &s.decks[d];
        let k = |i: usize, name: AnyElement, val: f32, bip: bool| {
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
                .child(name)
        };
        let label = |w: &'static str| words(w, 7., l.muted).into_any_element();
        let fader_desk = desk.clone();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.))
            .child(k(0, gain_tag(desk.clone(), d, &v.auto_gain, s.auto_gain_on, l).into_any_element(), v.gain, false))
            .child(k(1, label("HIGH"), v.eq[2], true))
            .child(k(2, label("MID"), v.eq[1], true))
            .child(k(3, label("LOW"), v.eq[0], true))
            .child(
                button(("phones", d), "CUE", v.headphones, CUE, l)
                    .w(px(40.))
                    .h(px(16.))
                    .mt(px(2.))
                    .tooltip(tip(if phones { "In the headphones, before the fader" } else { "In the headphones (Settings › Sound: a headphones output first)" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).toggle_headphones(d);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(4.))
                    .py(px(3.))
                    .child(slide(100 + d as u32, v.fader, true, None, l, move |nv| lock(&fader_desk).set_fader(d, nv)).w(px(22.)).h_full())
                    .child(meter(level(v.peak), true, 12, l).w(px(4.)).h_full()),
            )
    };
    panel(l).w(px(104.)).flex_none().flex().py(px(4.)).child(channel(0)).child(div().w(px(1.)).bg(c(l.line)).my(px(6.))).child(channel(1))
}

/// The strip under the decks: the headphones' blend and level, the crossfader (its assign
/// either side), REC, the master's level and meters.
fn strip(this: &mut WetOwl, s: &Snapshot, l: Look, cx: &mut gpui::Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let audio = lock(&desk).audio_view();
    let side = |sd: XfSide| {
        div().flex().gap(px(2.)).children((0..2).map(|dk| {
            let on = s.crossfader_assign[dk] == sd;
            button(SharedString::from(format!("xf-{}-{dk}", sd == XfSide::Left)), (dk + 1).to_string(), on, LIT, l)
                .w(px(24.))
                .h(px(20.))
                .tooltip(tip(format!("Deck {} on the crossfader's {} (again: THRU)", dk + 1, if sd == XfSide::Left { "left" } else { "right" })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut d = lock(&this.desk);
                    let mut a = d.snapshot().crossfader_assign;
                    a[dk] = if a[dk] == sd { XfSide::Thru } else { sd };
                    d.set_crossfader_assign(a);
                    drop(d);
                    this.prefs.crossfader_off = false;
                    this.prefs.crossfader_assign = a;
                    this.prefs.save();
                    cx.notify();
                }))
        }))
    };
    let xf_desk = desk.clone();
    let lvl_desk = desk.clone();
    let mix_desk = desk.clone();
    let hl_desk = desk.clone();
    let rec = lock(&desk).recording();
    let (lp, rp) = (s.decks[0].peak_lr.0.max(s.decks[1].peak_lr.0), s.decks[0].peak_lr.1.max(s.decks[1].peak_lr.1));
    let phones = (!audio.console_mixes).then(|| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(symbol("audio-headphones", 15., if audio.headphones { l.muted } else { mix(l.muted, l.panel, 0.5) }))
            .child(knob(301, audio.prefs.head_mix, false, 0.0, l, move |v| lock(&mix_desk).set_head_mix(v)))
            .child(words("MIX", 9., l.muted).font_weight(FontWeight::SEMIBOLD))
            .child(knob(302, audio.prefs.head_level, false, 0.75, l, move |v| lock(&hl_desk).set_head_level(v)))
            .child(words("LEVEL", 9., l.muted).font_weight(FontWeight::SEMIBOLD))
    });
    let xf: AnyElement = if s.crossfader_off {
        div().w(px(220.)).h(px(28.)).flex().items_center().justify_center().child(words("CROSSFADER OFF", 9.5, l.muted)).into_any_element()
    } else {
        slide(200, s.crossfader, false, Some(0.5), l, move |x| {
            let mut d = lock(&xf_desk);
            d.set_auto(false);
            d.hand_crossfader(x);
        })
        .w(px(220.))
        .h(px(28.))
        .into_any_element()
    };
    panel(l)
        .flex_none()
        .h(px(38.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(12.))
        .children(phones)
        .child(div().flex_1())
        .child(side(XfSide::Left))
        .child(xf)
        .child(side(XfSide::Right))
        .child(div().flex_1())
        .when(rec.on, |x| x.child(div().size(px(7.)).rounded_full().bg(c(0xE5202A))))
        .child(
            button("rec", if rec.on { format!("{}:{:02}", rec.seconds as u64 / 60, rec.seconds as u64 % 60) } else { "REC".into() }, rec.on, 0xC8342C, l)
                .w(px(56.))
                .h(px(22.))
                .tooltip(tip(if rec.on { "Recording the master: stop" } else { "Record the master (into Music / WetOwl recordings)" }))
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut d = lock(&this.desk);
                    d.toggle_recording();
                    if !d.recording().on {
                        let said = match d.last_recording() {
                            Some(Ok(path)) => Some(format!("Recorded: {}", path.display())),
                            Some(Err(why)) => Some(format!("The recording failed: {why}")),
                            None => None,
                        };
                        drop(d);
                        if let Some(s) = said {
                            this.toast(s);
                        }
                    }
                    cx.notify();
                })),
        )
        .child(words("MASTER OUT", 10., l.muted).font_weight(FontWeight::SEMIBOLD))
        .child(knob(300, s.master_level, false, 0.75, l, move |nv| lock(&lvl_desk).set_master_level(nv)))
        .child(div().w(px(160.)).flex().flex_col().gap(px(3.)).child(meter(level(lp), false, 0, l).h(px(4.)).w_full()).child(meter(level(rp), false, 0, l).h(px(4.)).w_full()))
}
