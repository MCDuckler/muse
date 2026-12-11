//! The tonearm: a satin S-arm on a small round plinth up and to the right of the record,
//! reaching across its top (the record stands half out of its sleeve, upward).
//! Drawn from shapes (so it turns), its shadow on the stage falling further the higher it is
//! lifted. Where its needle is follows the record's progress: the outer groove at the start,
//! the label's edge at the end.
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};

use super::pictures::LABEL;

/// The grooves, as parts of the record's radius: the first and the last.
pub const OUTER: f32 = 0.945;
pub const INNER: f32 = LABEL + 0.04;

/// The arm's measures for a record at `deck` of radius `r`.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub deck: (f32, f32),
    pub r: f32,
    pub pivot: (f32, f32),
    pub len: f32,
}

impl Geo {
    pub fn new(deck: (f32, f32), r: f32) -> Geo {
        Geo { deck, r, pivot: (deck.0 + r * 1.1, deck.1 - r * 0.95), len: r * 1.3 }
    }

    /// The angle (radians, from the pivot) that puts the needle at `rr` of the radius:
    /// where the arm's circle crosses that groove, on the right side of the record.
    pub fn angle_for(&self, rr: f32) -> f32 {
        let (px_, py) = self.pivot;
        let (dx, dy) = (self.deck.0 - px_, self.deck.1 - py);
        let d = (dx * dx + dy * dy).sqrt();
        let g = rr * self.r;
        let a = ((self.len * self.len - g * g + d * d) / (2.0 * d)).clamp(-self.len, self.len);
        let h = (self.len * self.len - a * a).max(0.0).sqrt();
        let (ux, uy) = (dx / d, dy / d);
        // the solution above the line pivot→centre: the needle crosses the record's top (the
        // rest of the record is behind its sleeve)
        let (nx, ny) = (px_ + a * ux - h * uy, py + a * uy + h * ux);
        (ny - py).atan2(nx - px_).rem_euclid(std::f32::consts::TAU)
    }

    /// Off the record, resting.
    pub fn rest(&self) -> f32 {
        192_f32.to_radians()
    }

    /// The angle from the pivot to a point (the hand's), in the arm's range.
    pub fn angle_to(&self, p: (f32, f32)) -> f32 {
        (p.1 - self.pivot.1).atan2(p.0 - self.pivot.0).rem_euclid(std::f32::consts::TAU)
    }

    /// The groove under the needle at `angle`, as a part of the radius.
    pub fn groove_at(&self, angle: f32) -> f32 {
        let n = self.needle(angle);
        let (dx, dy) = (n.0 - self.deck.0, n.1 - self.deck.1);
        (dx * dx + dy * dy).sqrt() / self.r
    }

    pub fn needle(&self, angle: f32) -> (f32, f32) {
        (self.pivot.0 + self.len * angle.cos(), self.pivot.1 + self.len * angle.sin())
    }

    /// The needle's angle for progress `p` (0..1) through the record.
    pub fn for_progress(&self, p: f32) -> f32 {
        self.angle_for(OUTER + (INNER - OUTER) * p.clamp(0.0, 1.0))
    }

    /// Progress for a groove (None: off the record).
    pub fn progress_of(&self, rr: f32) -> Option<f32> {
        (rr <= 0.99 && rr >= INNER - 0.02).then(|| ((OUTER - rr) / (OUTER - INNER)).clamp(0.0, 1.0))
    }

    /// How near (px) a point is to the arm at `angle` (its tube and head).
    pub fn distance(&self, angle: f32, p: (f32, f32)) -> f32 {
        let a = self.pivot;
        let b = self.needle(angle);
        let (abx, aby) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        let (cx, cy) = (a.0 + abx * t, a.1 + aby * t);
        ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
    }
}

fn pt(o: Point<Pixels>, p: (f32, f32)) -> Point<Pixels> {
    point(o.x + px(p.0), o.y + px(p.1))
}

fn circle(window: &mut Window, o: Point<Pixels>, c: (f32, f32), r: f32, color: impl Into<gpui::Background>) {
    let b = Bounds::new(point(o.x + px(c.0 - r), o.y + px(c.1 - r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(fill(b, color).corner_radii(px(r)));
}

fn poly(window: &mut Window, o: Point<Pixels>, pts: &[(f32, f32)], color: Hsla) {
    let mut pb = PathBuilder::fill();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 { pb.move_to(pt(o, *p)) } else { pb.line_to(pt(o, *p)) }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn tube(window: &mut Window, o: Point<Pixels>, a: (f32, f32), c1: (f32, f32), c2: (f32, f32), b: (f32, f32), w: f32, color: Hsla) {
    let mut pb = PathBuilder::stroke(px(w));
    pb.move_to(pt(o, a));
    pb.cubic_bezier_to(pt(o, b), pt(o, c1), pt(o, c2));
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn hsla(rgb: u32, a: f32) -> Hsla {
    let mut h: Hsla = gpui::rgb(rgb).into();
    h.a = a;
    h
}

/// The plinth under the arm (painted before the record's shadow falls on anything).
pub fn paint_base(window: &mut Window, o: Point<Pixels>, g: &Geo, dark: bool, alpha: f32) {
    let s = g.r;
    let p = g.pivot;
    circle(window, o, (p.0 + s * 0.02, p.1 + s * 0.035), s * 0.165, hsla(0x000000, 0.22 * alpha));
    circle(window, o, p, s * 0.16, hsla(if dark { 0x1d1d20 } else { 0x2a2a2e }, alpha));
    circle(window, o, p, s * 0.148, hsla(if dark { 0x26262a } else { 0x333338 }, alpha));
}

/// The arm at `angle`, lifted `lift` (0 resting on the record or its rest, 1 held up).
pub fn paint(window: &mut Window, o: Point<Pixels>, g: &Geo, angle: f32, lift: f32, alpha: f32) {
    let s = g.r;
    let p = g.pivot;
    let n = g.needle(angle);
    let (dx, dy) = ((n.0 - p.0) / g.len, (n.1 - p.1) / g.len);
    let perp = (-dy, dx);
    // the S: the tube leaves the pivot bending one way and comes into the head the other
    let bend = s * 0.07;
    let head_from = (n.0 - dx * s * 0.2, n.1 - dy * s * 0.2);
    let c1 = (p.0 + dx * g.len * 0.35 + perp.0 * bend, p.1 + dy * g.len * 0.35 + perp.1 * bend);
    let c2 = (p.0 + dx * g.len * 0.65 - perp.0 * bend, p.1 + dy * g.len * 0.65 - perp.1 * bend);
    // the head turned in (offset angle) toward the groove
    let off = 0.36_f32;
    let (hx, hy) = (dx * off.cos() - dy * off.sin(), dx * off.sin() + dy * off.cos());
    let (hpx, hpy) = (-hy, hx);
    let hl = s * 0.2;
    let hw = s * 0.05;
    let tip = (head_from.0 + hx * hl, head_from.1 + hy * hl);
    let head = [
        (head_from.0 + hpx * hw * 0.7, head_from.1 + hpy * hw * 0.7),
        (tip.0 + hpx * hw, tip.1 + hpy * hw),
        (tip.0 - hpx * hw, tip.1 - hpy * hw),
        (head_from.0 - hpx * hw * 0.7, head_from.1 - hpy * hw * 0.7),
    ];
    // the counterweight behind the pivot
    let cw_a = (p.0 - dx * s * 0.1, p.1 - dy * s * 0.1);
    let cw_b = (p.0 - dx * s * 0.27, p.1 - dy * s * 0.27);
    let cw = s * 0.062;
    let weight = [
        (cw_a.0 + perp.0 * cw, cw_a.1 + perp.1 * cw),
        (cw_b.0 + perp.0 * cw, cw_b.1 + perp.1 * cw),
        (cw_b.0 - perp.0 * cw, cw_b.1 - perp.1 * cw),
        (cw_a.0 - perp.0 * cw, cw_a.1 - perp.1 * cw),
    ];
    // the shadow: further and softer the higher it is held
    let sh = (s * (0.025 + 0.07 * lift), s * (0.04 + 0.1 * lift));
    let sa = (0.34 - 0.14 * lift) * alpha;
    let so = point(o.x + px(sh.0), o.y + px(sh.1));
    let shadow = hsla(0x000000, sa);
    tube(window, so, p, c1, c2, head_from, s * 0.042, shadow);
    poly(window, so, &head, shadow);
    poly(window, so, &weight, shadow);
    // a lifted arm is a little nearer: a shade bigger
    let grow = 1.0 + 0.02 * lift;
    let lp = |q: (f32, f32)| (p.0 + (q.0 - p.0) * grow, p.1 + (q.1 - p.1) * grow);
    let (c1, c2, head_from) = (lp(c1), lp(c2), lp(head_from));
    let head = head.map(lp);
    // satin metal: a darker edge, the body, a thin light along the top
    tube(window, o, p, c1, c2, head_from, s * 0.042, hsla(0x7c7c84, alpha));
    tube(window, o, p, c1, c2, head_from, s * 0.03, hsla(0xc4c4ca, alpha));
    let top = (-0.35 * perp.0 - 0.6 * dx, -0.35 * perp.1 - 0.6 * dy);
    let lo = point(o.x + px(top.0 * s * 0.006), o.y + px(top.1 * s * 0.006));
    tube(window, lo, p, c1, c2, head_from, s * 0.008, hsla(0xf4f4f7, 0.8 * alpha));
    // a satin cylinder seen from above: dark sides, a lighter band along its top
    poly(window, o, &weight, hsla(0x5a5a62, alpha));
    let band = |f0: f32, f1: f32| {
        [
            (weight[0].0 + (weight[3].0 - weight[0].0) * f0, weight[0].1 + (weight[3].1 - weight[0].1) * f0),
            (weight[1].0 + (weight[2].0 - weight[1].0) * f0, weight[1].1 + (weight[2].1 - weight[1].1) * f0),
            (weight[1].0 + (weight[2].0 - weight[1].0) * f1, weight[1].1 + (weight[2].1 - weight[1].1) * f1),
            (weight[0].0 + (weight[3].0 - weight[0].0) * f1, weight[0].1 + (weight[3].1 - weight[0].1) * f1),
        ]
    };
    poly(window, o, &band(0.18, 0.62), hsla(0xa8a8b0, alpha));
    poly(window, o, &band(0.3, 0.42), hsla(0xdcdce2, alpha));
    // the ring where it meets the arm's stub
    let ring = [weight[0], weight[3], (weight[3].0 - dx * s * 0.015, weight[3].1 - dy * s * 0.015), (weight[0].0 - dx * s * 0.015, weight[0].1 - dy * s * 0.015)];
    poly(window, o, &ring, hsla(0x2c2c30, alpha));
    poly(window, o, &head, hsla(0x18181b, alpha));
    // the cartridge's front edge, and the finger lift
    let cart = [
        (tip.0 + hpx * hw * 0.8 - hx * s * 0.05, tip.1 + hpy * hw * 0.8 - hy * s * 0.05),
        (tip.0 + hpx * hw * 0.8, tip.1 + hpy * hw * 0.8),
        (tip.0 - hpx * hw * 0.8, tip.1 - hpy * hw * 0.8),
        (tip.0 - hpx * hw * 0.8 - hx * s * 0.05, tip.1 - hpy * hw * 0.8 - hy * s * 0.05),
    ];
    poly(window, o, &cart, hsla(0x55555c, alpha));
    let lift_tab = [
        (head_from.0 + hpx * hw * 0.7, head_from.1 + hpy * hw * 0.7),
        (head_from.0 + hpx * hw * 2.4 + hx * s * 0.02, head_from.1 + hpy * hw * 2.4 + hy * s * 0.02),
        (head_from.0 + hpx * hw * 2.4 + hx * s * 0.04, head_from.1 + hpy * hw * 2.4 + hy * s * 0.04),
        (head_from.0 + hpx * hw * 0.7 + hx * s * 0.05, head_from.1 + hpy * hw * 0.7 + hy * s * 0.05),
    ];
    poly(window, o, &lift_tab, hsla(0xb0b0b6, alpha));
    // the bearing
    circle(window, o, p, s * 0.075, gpui::linear_gradient(135., gpui::linear_color_stop(hsla(0xe2e2e6, alpha), 0.), gpui::linear_color_stop(hsla(0x6e6e76, alpha), 1.)));
    circle(window, o, p, s * 0.03, hsla(0x3a3a40, alpha));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needle_lands_where_it_was_asked_on_the_right() {
        let g = Geo::new((400.0, 300.0), 200.0);
        for rr in [OUTER, 0.7, INNER] {
            let a = g.angle_for(rr);
            assert!((g.groove_at(a) - rr).abs() < 1e-3, "groove {rr}");
            assert!(g.needle(a).1 < 300.0 - 0.3 * rr * 200.0, "on the top half at {rr}");
        }
        // at rest the needle is off the record
        assert!(g.groove_at(g.rest()) > 1.02);
        // progress runs inward
        assert!(g.groove_at(g.for_progress(0.0)) > g.groove_at(g.for_progress(1.0)));
        assert_eq!(g.progress_of(g.groove_at(g.for_progress(0.5))).map(|p| (p * 100.0).round()), Some(50.0));
    }
}
