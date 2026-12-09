//! rekordbox's waveforms drawn in a GPUI canvas: the columns in its three styles (3Band,
//! RGB, Blue), its grid, hot cues, memory cues, the CUE point, the loop, the phrase band,
//! the playhead and the beat count. As the egui Desk's wave.rs.
use gpui::{App, FontWeight, Window};
use wo_deskcore::{Lines, PhraseKind, RbBin, WaveStyle, marks::PadLook};

use crate::paint::{c, c_a, mix, poly, rect, rect_r, text, text_width, vline};

pub const LOW: u32 = 0x1F5BE0;
pub const MID: u32 = 0xD0912F;
pub const HIGH: u32 = 0xF0E6D2;
const BLUE: u32 = 0x2A78E6;
pub const LOOP: u32 = 0xEBBA35;
pub const MEMORY: u32 = 0xE0141E;
pub const CUE_POINT: u32 = 0xEFA04C;
pub const BAR_ONE: u32 = 0xE5202A;
pub const BEAT_COUNT: u32 = 0x2E8BE6;
pub const HOT_CUES: [u32; 8] = [0xD83C6E, 0x3C8CD2, 0x78B450, 0x8C5CD2, 0x28A064, 0xD2643C, 0xD2B43C, 0x3CB4C8];

pub fn phrase_colour(k: PhraseKind) -> u32 {
    match k {
        PhraseKind::Intro => 0xBD4744,
        PhraseKind::Verse => 0x5B6AE0,
        PhraseKind::Bridge => 0xCBC859,
        PhraseKind::Chorus => 0x78B480,
        PhraseKind::Up => 0x9A6AD8,
        PhraseKind::Down => 0x4A55A8,
        PhraseKind::Outro => 0x6E7584,
    }
}

/// A hot cue's colour: rekordbox's own off a stick, else its letter's.
pub fn hot_cue_colour(i: usize, look: Option<&PadLook>) -> u32 {
    look.and_then(|l| l.rgb).unwrap_or(HOT_CUES[i % 8])
}

/// A rect in plain numbers.
#[derive(Clone, Copy, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Where the columns stand: a baseline this far down (0..1), growing up (or down).
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub enum Anchor {
    Up(f32),
    Down(f32),
}

impl Anchor {
    fn base(self, r: R) -> (f32, f32, f32) {
        match self {
            Anchor::Up(f) => {
                let y = r.y + r.h * f;
                (y, y - r.y - 1.0, -1.0)
            }
            Anchor::Down(f) => {
                let y = r.y + r.h * f;
                (y, r.bottom() - y - 1.0, 1.0)
            }
        }
    }
    /// The side away from the columns (the phrase band's).
    pub fn under(self, r: R) -> R {
        let (y, _, dir) = self.base(r);
        if dir < 0.0 { R { x: r.x, y, w: r.w, h: r.bottom() - y } } else { R { x: r.x, y: r.y, w: r.w, h: y - r.y } }
    }
    #[allow(dead_code)]
    pub fn grows_down(self) -> bool {
        matches!(self, Anchor::Down(_))
    }
}

fn rgb_colour(b: &RbBin) -> u32 {
    let k = b.rgb.map(|v| (v.clamp(0.0, 1.0).powf(0.75) * 255.0) as u32);
    (k[0] << 16) | (k[1] << 8) | k[2]
}

fn darken(col: u32, k: f32) -> u32 {
    if k <= 0.0 {
        return col;
    }
    let ch = |s: u32| ((col >> s) & 0xff) as f32;
    let l = (ch(16) * 0.3 + ch(8) * 0.55 + ch(0) * 0.15) as u32 / 3;
    mix(col, (l << 16) | (l << 8) | (l + 4).min(255), k * 0.72)
}

pub struct Columns {
    pub style: WaveStyle,
    pub anchor: Anchor,
    pub gain: f32,
    /// A dimmer copy mirrored past the baseline, this tall.
    pub reflect: f32,
    /// What was heard darkened, left of this x (over so many px).
    pub heard: Option<(f32, f32)>,
}

/// `bins` across `r` from `x0`, `bin_w` apart.
pub fn columns(window: &mut Window, r: R, bins: &[Option<RbBin>], x0: f32, bin_w: f32, cl: &Columns) {
    let (base, room, dir) = cl.anchor.base(r);
    for (i, b) in bins.iter().enumerate() {
        let Some(b) = b else { continue };
        let xa = x0 + i as f32 * bin_w;
        let xb = xa + bin_w.max(1.0);
        if xb < r.x || xa > r.right() {
            continue;
        }
        let (xa, xb) = (xa.max(r.x), xb.min(r.right()));
        let dim = cl.heard.map_or(0.0, |(at, edge)| ((at - (xa + xb) / 2.0) / edge).clamp(0.0, 1.0));
        let mut put = |v: f32, col: u32, k: f32, d: f32, alpha: f32| {
            let hh = (v * cl.gain).clamp(0.0, 1.0) * room * k;
            if hh < 0.3 {
                return;
            }
            let (ya, yb) = if d < 0.0 { (base - hh, base) } else { (base, base + hh) };
            rect(window, xa, ya, xb - xa, yb - ya, c_a(darken(col, dim), alpha));
        };
        match cl.style {
            WaveStyle::ThreeBand | WaveStyle::WetOwl => {
                for (v, col) in [(b.bands[0], LOW), (b.bands[1], MID), (b.bands[2], HIGH)] {
                    put(v, col, 1.0, dir, 1.0);
                    if cl.reflect > 0.0 {
                        put(v, col, cl.reflect, -dir, 0.42);
                    }
                }
            }
            WaveStyle::Rgb => {
                put(b.height, rgb_colour(b), 1.0, dir, 1.0);
                if cl.reflect > 0.0 {
                    put(b.height, rgb_colour(b), cl.reflect, -dir, 0.42);
                }
            }
            WaveStyle::Blue => {
                let col = mix(BLUE, 0xffffff, (b.white * 0.95).min(1.0));
                put(b.blue, col, 1.0, dir, 1.0);
                if cl.reflect > 0.0 {
                    put(b.blue, col, cl.reflect, -dir, 0.42);
                }
            }
        }
    }
}

/// rekordbox's grid: every beat a grey line dotted at both ends, each bar's one red at both
/// ends; with `groups` the two- and four-bar marks, the fours numbered.
pub fn grid(window: &mut Window, cx: &mut App, r: R, l: &Lines, groups: bool) {
    let x = |lx: f32| r.x + lx;
    let thin = (l.beats.len() + l.bars.len() + l.twos.len() + l.fours.len()) as f32 > r.w / 7.0;
    if !thin {
        for &bx in &l.beats {
            vline(window, x(bx), r.y, r.bottom(), 1.0, c_a(0xffffff, 0.10));
            rect_r(window, x(bx) - 1.5, r.y + 0.5, 3.0, 3.0, 1.0, c_a(0xffffff, 0.47));
            rect_r(window, x(bx) - 1.5, r.bottom() - 3.5, 3.0, 3.0, 1.0, c_a(0xffffff, 0.47));
        }
    }
    for &bx in l.bars.iter().chain(&l.twos).chain(l.fours.iter().map(|f| &f.0)) {
        vline(window, x(bx), r.y, r.bottom(), 1.0, c_a(0xffffff, 0.18));
        vline(window, x(bx), r.y, r.y + 6.0, 2.0, c(BAR_ONE));
        vline(window, x(bx), r.bottom() - 6.0, r.bottom(), 2.0, c(BAR_ONE));
    }
    if groups {
        for &bx in &l.twos {
            vline(window, x(bx), r.y + 7.0, r.y + 11.0, 3.0, c_a(0xffffff, 0.35));
            vline(window, x(bx), r.bottom() - 11.0, r.bottom() - 7.0, 3.0, c_a(0xffffff, 0.35));
        }
        for &(bx, n) in &l.fours {
            vline(window, x(bx), r.y + 7.0, r.y + 14.0, 3.0, c_a(0xffffff, 0.67));
            vline(window, x(bx), r.bottom() - 14.0, r.bottom() - 7.0, 3.0, c_a(0xffffff, 0.67));
            text(window, cx, gpui::point(gpui::px(x(bx) + 5.0), gpui::px(r.bottom() - 9.0)), 0.0, 1.0, &n.to_string(), 9.5, c_a(0xffffff, 0.43), FontWeight::NORMAL, true);
        }
    }
}

/// A hot cue's flag: its colour's square with its letter at the edge the columns grow to,
/// its line across, its name on a tab beside.
#[allow(clippy::too_many_arguments)]
pub fn hot_cue(window: &mut Window, cx: &mut App, r: R, x: f32, tag: &str, name: Option<&str>, col: u32, down: bool) {
    vline(window, x, r.y, r.bottom(), 1.0, c_a(col, 0.85));
    let y = if down { r.bottom() - 15.0 } else { r.y + 1.0 };
    rect_r(window, x, y, 14.0, 14.0, 2.0, c(col));
    text(window, cx, gpui::point(gpui::px(x + 7.0), gpui::px(y + 7.0)), 0.5, 0.5, tag, 10.0, c(0xffffff), FontWeight::SEMIBOLD, false);
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        let w = text_width(window, n, 10.0, FontWeight::SEMIBOLD);
        rect(window, x + 14.0, y, w + 8.0, 14.0, c_a(0, 0.67));
        text(window, cx, gpui::point(gpui::px(x + 18.0), gpui::px(y + 7.0)), 0.0, 0.5, n, 10.0, c(0xffffff), FontWeight::SEMIBOLD, false);
    }
}

/// A memory cue: a red ▼ at the edge and a red line.
pub fn memory_cue(window: &mut Window, r: R, x: f32, down: bool) {
    vline(window, x, r.y, r.bottom(), 1.0, c_a(MEMORY, 0.9));
    if down {
        poly(window, &[(x - 5.0, r.bottom()), (x + 5.0, r.bottom()), (x, r.bottom() - 7.0)], c(MEMORY));
    } else {
        poly(window, &[(x - 5.0, r.y), (x + 5.0, r.y), (x, r.y + 7.0)], c(MEMORY));
    }
}

/// The CUE point: an orange ▲ on the edge the columns stand on.
pub fn cue_point(window: &mut Window, r: R, x: f32, down: bool) {
    if down {
        poly(window, &[(x - 6.0, r.y), (x + 6.0, r.y), (x, r.y + 8.0)], c(CUE_POINT));
    } else {
        poly(window, &[(x - 6.0, r.bottom()), (x, r.bottom() - 8.0), (x + 6.0, r.bottom())], c(CUE_POINT));
    }
}

/// A loop: yellow over it, its ends marked.
pub fn loop_band(window: &mut Window, r: R, xa: f32, xb: f32, k: f32) {
    rect(window, xa, r.y, xb - xa, r.h, c_a(LOOP, 0.30 * k));
    vline(window, xa, r.y, r.bottom(), 2.0, c_a(LOOP, 0.95 * k));
    vline(window, xb, r.y, r.bottom(), 2.0, c_a(LOOP, 0.95 * k));
}

/// The phrase band: each phrase its colour, its word at its start where it fits.
pub fn phrase_band(window: &mut Window, cx: &mut App, band: R, phrases: &[(f32, f32, wo_deskcore::Phrase)], alpha: f32, words: bool) {
    for (xa, xb, ph) in phrases {
        let (xa, xb) = (xa.max(band.x), xb.min(band.right()));
        if xb - xa < 1.0 {
            continue;
        }
        rect(window, xa + 0.5, band.y, xb - xa - 1.0, band.h, c_a(phrase_colour(ph.kind), alpha));
        if words && band.h >= 10.0 && xb - xa > 34.0 {
            let sz = (band.h * 0.62).clamp(8.0, 11.0);
            text(window, cx, gpui::point(gpui::px(xa + 4.0), gpui::px(band.y + band.h / 2.0)), 0.0, 0.5, &ph.label.to_uppercase(), sz, c_a(0, 0.78), FontWeight::SEMIBOLD, false);
        }
    }
}

/// Beyond the record's ends: faint diagonal hatching.
pub fn hatch(window: &mut Window, r: R, x0: f32, x1: f32) {
    let (x0, x1) = (x0.max(r.x), x1.min(r.right()));
    if x1 - x0 < 1.0 {
        return;
    }
    let mut x = x0 - (x0 % 10.0);
    while x < x1 {
        rect(window, x, r.y, 1.0, r.h, c_a(0xffffff, 0.035));
        x += 10.0;
    }
}

/// rekordbox's beat count by the playhead: "63.2Bars".
pub fn beat_count(window: &mut Window, cx: &mut App, x: f32, y: f32, bar: i64, beat: usize) {
    let w = format!("{bar}.{beat}Bars");
    text(window, cx, gpui::point(gpui::px(x + 1.0), gpui::px(y + 1.0)), 0.5, 0.0, &w, 13.0, c_a(0, 0.78), FontWeight::SEMIBOLD, false);
    text(window, cx, gpui::point(gpui::px(x), gpui::px(y)), 0.5, 0.0, &w, 13.0, c(BEAT_COUNT), FontWeight::SEMIBOLD, false);
}

/// A loop's length in words: "¼ beat", "1 beat", "4 beats", "2 bars".
pub fn loop_words(beats: f64) -> String {
    match beats {
        b if b < 0.3 => "¼ beat".into(),
        b if b < 0.6 => "½ beat".into(),
        b if (b - 1.0).abs() < 1e-6 => "1 beat".into(),
        b if b >= 8.0 && (b / 4.0).fract().abs() < 1e-6 => format!("{} bars", b / 4.0),
        b => format!("{b} beats"),
    }
}
