//! The booth, P0: the two decks' rekordbox waveform lanes (scrolling, playhead centred) with
//! the beat grid, drawn as quads through a GPUI canvas. Proves the frame rate before the port.
use gpui::{Bounds, Div, Hsla, Pixels, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use wo_deskcore::{LaneWave, RbBin};

use crate::{SharedDesk, lock};

const LOW: u32 = 0x1F5BE0;
const MID: u32 = 0xD0912F;
const HIGH: u32 = 0xF0E6D2;
const BAR_ONE: u32 = 0xE5202A;
/// rekordbox's zoom is by time: pixels a second of the record.
const PX_PER_S: f64 = 150.0;

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

fn c_a(v: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(v).into();
    h.a = a;
    h
}

struct Lanes {
    lanes: Vec<Option<LaneWave>>,
}

pub fn page(desk: &SharedDesk) -> Div {
    let d1 = desk.clone();
    div().size_full().p(px(8.)).child(
        canvas(
            move |bounds, _window: &mut Window, _cx| {
                let w = f32::from(bounds.size.width);
                let d = lock(&d1);
                let s = d.snapshot();
                let lanes = (0..2)
                    .map(|i| (s.decks[i].length > 0.0).then(|| d.lane_wave_at(i, s.decks[i].heard, w, 1.0, PX_PER_S, true)))
                    .collect();
                Lanes { lanes }
            },
            |bounds, lanes: Lanes, window, _cx| {
                let h = f32::from(bounds.size.height);
                let lane_h = ((h - 12.0) / 2.0).min(180.0);
                for (i, lane) in lanes.lanes.iter().enumerate() {
                    let top = f32::from(bounds.origin.y) + i as f32 * (lane_h + 12.0);
                    let r = Bounds::new(point(bounds.origin.x, px(top)), size(bounds.size.width, px(lane_h)));
                    window.paint_quad(fill(r, c(lumen_ui::theme::pal().field_bg)));
                    if let Some(l) = lane {
                        paint_lane(window, r, l);
                    }
                    // the playhead
                    let mid = f32::from(r.origin.x) + f32::from(r.size.width) / 2.0;
                    window.paint_quad(fill(Bounds::new(point(px(mid - 1.0), r.origin.y), size(px(2.0), r.size.height)), c(0xffffff)));
                }
            },
        )
        .size_full(),
    )
}

fn paint_lane(window: &mut Window, r: Bounds<Pixels>, l: &LaneWave) {
    let left = f32::from(r.origin.x);
    let right = left + f32::from(r.size.width);
    let top = f32::from(r.origin.y);
    let hgt = f32::from(r.size.height);
    let base = top + hgt / 2.0;
    let room = hgt / 2.0 - 4.0;
    let mid_x = left + f32::from(r.size.width) / 2.0;
    // beats and bars under the wave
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
        // what has been heard, darker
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
