//! The plan view (P): what the Auto DJ is about to do, drawn out, with a hand on it. The
//! two records as two lanes on one ruler of bars, lined up as the mix lines them up, the
//! move's curves over them; beside them the moves the planner weighed, its length, the out
//! and in a phrase either way. apps/wetowl-desk/src/plan.rs, ported.
use gpui::{AnyElement, App, Context, Div, FontWeight, Window, canvas, div, point, prelude::*, px};
use lumen_ui::controls::{symbol, tip};
use wo_deskcore::plan_view::{Curve, Lane, PlanView};

use crate::booth::{LIT, Look, button, words};
use crate::paint::{self, c, c_a, fx, mix, rect, rect_r, text, vline};
use crate::{WetOwl, lock};

const DECKS: [u32; 2] = [0x46B4FF, 0xFF9F3D];
const VOICE: u32 = 0xF2C94C;
const STEMS: [u32; 3] = [0xE85D4A, 0x5FB3F0, VOICE];
const RED: u32 = 0xE5202A;

/// The plan in the lanes' place, `h` high.
pub fn view(this: &mut WetOwl, l: Look, h: f32, cx: &mut Context<WetOwl>) -> Div {
    let v = lock(&this.desk).plan_view();
    let shell = div().id("plan").flex_none().h(px(h)).flex().gap(px(20.)).p(px(10.)).bg(c(l.panel)).rounded(px(3.));
    let Some(v) = v else {
        return div().child(shell.flex_col().child(words("THE PLAN", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)).child(div().flex_1().flex().items_center().justify_center().child(words("Nothing planned yet: the Auto DJ plans once a record plays and the next is on its deck  ·  P back to the waveforms", 12., l.muted))));
    };
    let vv = v.clone();
    let lanes = canvas(|_, _, _| (), move |b, _, window, cx| paint_lanes(window, cx, fx(b), &vv)).flex_1().h_full();
    div().child(shell.child(lanes).child(side(&v, l, cx)))
}

fn paint_lanes(window: &mut Window, cx: &mut App, (x0, y0, w, h): (f32, f32, f32, f32), v: &PlanView) {
    let head = format!("{} → {}  ·  {} · {} bars", ["A", "B"][v.from.min(1)], ["A", "B"][v.to.min(1)], v.kind.word(), v.bars);
    let hw = text(window, cx, point(px(x0), px(y0 + 8.)), 0., 0.5, &head, 13., c(0xffffff), FontWeight::SEMIBOLD, false);
    window.with_content_mask(Some(gpui::ContentMask { bounds: gpui::Bounds::new(point(px(x0 + hw + 14.), px(y0)), gpui::size(px((w - hw - 14.).max(0.)), px(18.))) }), |window| {
        text(window, cx, point(px(x0 + hw + 14.), px(y0 + 8.)), 0., 0.5, &v.why, 11.5, c_a(0xffffff, 0.55), FontWeight::NORMAL, false);
    });
    let (lo, hi) = (-v.context, v.bars as f64 + v.context);
    let by = y0 + 24.;
    let bh = h - 24.;
    let x = |b: f64| x0 + w * ((b - lo) / (hi - lo)) as f32;
    let ruler_h = 16.;
    let lane_h = (bh - ruler_h - 8.) / 2.;
    let la = (x0, by, w, lane_h);
    let ruler_y = by + lane_h + 4. + ruler_h / 2.;
    let lb = (x0, by + lane_h + 8. + ruler_h, w, lane_h);
    // the move's bars lit across both lanes
    rect_r(window, x(0.), la.1, x(v.bars as f64) - x(0.), lb.1 + lane_h - la.1, 4., c_a(0xffffff, 0.035));
    let mut b = lo.ceil();
    while b <= hi {
        let major = (b as i64).rem_euclid(4) == 0;
        let t = if major { 5. } else { 2. };
        vline(window, x(b), ruler_y - t, ruler_y + t, 1., c_a(0xffffff, if major { 0.3 } else { 0.12 }));
        if major && (b as i64).rem_euclid(if v.bars > 32 { 16 } else { 8 }) == 0 {
            text(window, cx, point(px(x(b) + 3.), px(ruler_y)), 0., 0.5, &format!("{}", b as i64), 9.5, c_a(0xffffff, 0.4), FontWeight::NORMAL, true);
        }
        b += 1.;
    }
    lane(window, cx, la, &v.lanes[0], v.from, &x, lo, hi);
    lane(window, cx, lb, &v.lanes[1], v.to, &x, lo, hi);
    let curve = |window: &mut Window, r: (f32, f32, f32, f32), pick: &dyn Fn(&Curve) -> f32, col: gpui::Hsla, lw: f32| {
        let pts: Vec<(f32, f32)> = v.curves.iter().map(|cv| (x(cv.k * v.bars as f64), r.1 + r.3 - 4. - (r.3 - 8.) * pick(cv).clamp(0., 1.))).collect();
        if pts.len() > 1 {
            paint::line(window, &pts, lw, col);
        }
    };
    curve(window, la, &|c| c.from, c_a(DECKS[v.from.min(1)], 0.95), 2.);
    curve(window, lb, &|c| c.to, c_a(DECKS[v.to.min(1)], 0.95), 2.);
    let bass = |db: f32| ((db + 40.) / 40.).clamp(0., 1.);
    curve(window, la, &|c| bass(c.from_low) * 0.5, c_a(0xffffff, 0.35), 1.);
    curve(window, lb, &|c| bass(c.to_low) * 0.5, c_a(0xffffff, 0.35), 1.);
    for (i, sc) in STEMS.iter().enumerate() {
        if v.curves.iter().any(|c| c.from_stems.is_some()) {
            curve(window, la, &|c| c.from_stems.map_or(1., |s| s[i]) * (0.94 - 0.04 * i as f32), c_a(*sc, 0.7), 1.2);
        }
        if v.curves.iter().any(|c| c.to_stems.is_some()) {
            curve(window, lb, &|c| c.to_stems.map_or(1., |s| s[i]) * (0.94 - 0.04 * i as f32), c_a(*sc, 0.7), 1.2);
        }
    }
    // the filter: a shade where it takes a side's top or bottom away
    for (r, first) in [(la, true), (lb, false)] {
        for p in v.curves.windows(2) {
            let f = if first { p[0].from_filter } else { p[0].to_filter };
            if f.abs() < 0.05 {
                continue;
            }
            let (xa, xb) = (x(p[0].k * v.bars as f64), x(p[1].k * v.bars as f64));
            let hh = r.3 * f.abs() * 0.8;
            let top = if f > 0. { r.1 + r.3 - hh } else { r.1 };
            rect(window, xa, top, xb - xa, hh, c_a(0, 0.27));
        }
    }
    if v.mixing {
        vline(window, x(v.progress * v.bars as f64), la.1, lb.1 + lane_h, 1.5, c(0xffffff));
    }
}

/// One record's lane: how hard each bar hits, its voice, phrases, drops, sections, hook.
#[allow(clippy::too_many_arguments)]
fn lane(window: &mut Window, cx: &mut App, (lx, ly, lw, lh): (f32, f32, f32, f32), l: &Lane, d: usize, x: &dyn Fn(f64) -> f32, lo: f64, hi: f64) {
    rect_r(window, lx, ly, lw, lh, 4., c_a(0, 0.24));
    let tone = DECKS[d.min(1)];
    let mask = gpui::ContentMask { bounds: gpui::Bounds::new(point(px(lx), px(ly)), gpui::size(px(lw), px(lh))) };
    window.with_content_mask(Some(mask), |window| {
        for (i, &(b, db)) in l.bars_db.iter().enumerate() {
            let next = l.bars_db.get(i + 1).map_or(b + 1., |n| n.0);
            if next < lo || b > hi {
                continue;
            }
            let k = ((db + 30.) / 26.).clamp(0.05, 1.) as f32;
            let bh = (lh - 14.) * k;
            rect(window, x(b) + 0.5, ly + lh - 6. - bh, (x(next) - x(b) - 1.).max(0.5), bh, c_a(tone, 0.22));
        }
        for (label, a, b) in &l.sections {
            if *b < lo || *a > hi {
                continue;
            }
            vline(window, x(*a), ly, ly + lh, 1., c_a(0xffffff, 0.08));
            text(window, cx, point(px(x(*a).max(lx) + 4.), px(ly + 8.)), 0., 0.5, label, 9.5, c_a(0xffffff, 0.4), FontWeight::NORMAL, false);
        }
        for &ph in l.phrases.iter().filter(|&&b| b >= lo && b <= hi) {
            vline(window, x(ph), ly + 14., ly + lh, 1., c_a(0xffffff, 0.16));
        }
        for &s in l.sung.iter().filter(|&&b| b >= lo - 1. && b <= hi) {
            rect(window, x(s) + 0.5, ly + lh - 5., (x(s + 1.) - x(s) - 1.).max(0.5), 4., c_a(VOICE, 0.85));
        }
        for &dr in l.drops.iter().filter(|&&b| b >= lo && b <= hi) {
            vline(window, x(dr), ly, ly + lh, 1.5, c_a(RED, 0.8));
            text(window, cx, point(px(x(dr) + 3.), px(ly + 20.)), 0., 0.5, "DROP", 9., c(RED), FontWeight::SEMIBOLD, true);
        }
        if let Some(&hk) = l.hook.iter().find(|&&b| b >= lo && b <= hi) {
            let w = l.hook_words.clone().unwrap_or_else(|| "hook".into());
            text(window, cx, point(px(x(hk) + 3.), px(ly + lh - 12.)), 0., 0.5, &format!("\u{201c}{w}\u{201d}"), 10., c_a(VOICE, 0.9), FontWeight::NORMAL, false);
        }
        if l.now >= lo && l.now <= hi {
            vline(window, x(l.now), ly, ly + lh, 1., c_a(0xffffff, 0.7));
        }
    });
    // whose lane
    rect_r(window, lx + 6., ly + 3., 16., 14., 3., c(tone));
    text(window, cx, point(px(lx + 14.), px(ly + 10.)), 0.5, 0.5, ["A", "B"][d.min(1)], 10., c(0x101010), FontWeight::BOLD, false);
    text(window, cx, point(px(lx + 30.), px(ly + 10.)), 0., 0.5, &l.record.title, 11.5, c_a(0xffffff, 0.8), FontWeight::SEMIBOLD, false);
}

fn side(v: &PlanView, l: Look, cx: &mut Context<WetOwl>) -> AnyElement {
    let steer = !v.mixing;
    let lengths = [4u32, 8, 16, 32, 64];
    let bars = div().flex().items_center().gap(px(2.)).child(words("BARS", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD).w(px(44.))).children(lengths.iter().map(|&n| {
        button(("plan-bars", n as usize), n.to_string(), v.bars == n, LIT, l).w(px(36.)).h(px(22.)).when(!steer, |b| b.opacity(0.5)).on_click(cx.listener(move |this, _, _, cx| {
            if steer {
                lock(&this.desk).set_bars(n);
            }
            cx.notify();
        }))
    }))
    .child(div().flex_1())
    .child(button("plan-auto", "AUTO", false, LIT, l).w(px(56.)).h(px(22.)).tooltip(tip("Back to the Auto DJ's own choice")).when(!steer, |b| b.opacity(0.5)).on_click(cx.listener(move |this, _, _, cx| {
        if steer {
            lock(&this.desk).let_the_planner_choose();
        }
        cx.notify();
    })));
    let mut nudges = div().flex();
    for (w, what, i) in [("OUT", "The old record goes out", 0usize), ("IN", "The new record comes in", 1)] {
        let mut half = div().flex_1().flex().items_center().gap(px(4.)).child(words(w, 11., l.muted).font_weight(FontWeight::SEMIBOLD).w(px(30.)));
        for (ic, dir, when) in [("go-previous", -1i32, "sooner"), ("go-next", 1, "later")] {
            half = half.child(div().id(("plan-nudge", i * 2 + (dir > 0) as usize)).w(px(32.)).h(px(22.)).rounded(px(3.)).bg(c(l.well)).flex().items_center().justify_center().hover(|s| s.bg(c(mix(l.well, 0xffffff, 0.08)))).when(!steer, |b| b.opacity(0.5)).tooltip(tip(format!("{what} a phrase {when}"))).child(symbol(ic, 11., l.text)).on_click(cx.listener(move |this, _, _, cx| {
                if steer {
                    let mut d = lock(&this.desk);
                    if i == 0 { d.nudge_out(dir) } else { d.nudge_in(dir) }
                }
                cx.notify();
            })));
        }
        nudges = nudges.child(half);
    }
    let top = v.options.iter().map(|o| o.score).fold(0.01f64, f64::max);
    let to = DECKS[v.to.min(1)];
    let opts = div().id("plan-opts").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().children(v.options.iter().enumerate().map(|(i, o)| {
        let chosen = o.chosen;
        div()
            .id(("plan-opt", i))
            .h(px(22.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .rounded(px(4.))
            .when(chosen, |d| d.bg(c_a(to, 0.18)))
            .when(!chosen && steer, |d| d.hover(|s| s.bg(c_a(0xffffff, 0.05))))
            .tooltip(tip(o.why.clone()))
            .child(div().w(px(36.)).flex_none().child(div().h(px(4.)).w(px((36. * (o.score.max(0.) / top)) as f32)).rounded(px(2.)).bg(c_a(0xffffff, 0.35))))
            .child(words(format!("{} · {}", o.kind.word(), o.bars), 11.5, if chosen { l.text } else { mix(l.text, l.panel, 0.2) }).when(chosen, |w| w.font_weight(FontWeight::SEMIBOLD)).flex_none())
            .child(div().flex_1().min_w_0().truncate().text_size(px(10.5)).text_color(c(l.muted)).child(o.why.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if steer && !chosen {
                    lock(&this.desk).steer_option(i);
                }
                cx.notify();
            }))
    }));
    div().w(px(400.)).flex_none().flex().flex_col().gap(px(6.)).child(bars).child(nudges).child(words("WHAT IT WEIGHED", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)).child(opts).into_any_element()
}
