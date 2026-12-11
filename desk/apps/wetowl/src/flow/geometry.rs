//! Cover Flow's geometry: where each cover stands and how it is turned, as a function of
//! `t` (places from the middle), and what a turned cover looks like seen in perspective.
//!
//! Each cover is seen in its own perspective about its own middle (as Cover Flow's layers
//! are), so every cover in a stack has the same shape and only its place differs: a stack's
//! covers can be warped once and moved about freely.

/// The flow measured: the middle cover's side, its centre, the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    /// The middle cover's side (logical px).
    pub side: f32,
    /// Its centre.
    pub cx: f32,
    pub cy: f32,
    /// How far the first cover of a stack stands from the middle, and each next one further.
    pub first: f32,
    pub step: f32,
    /// How far back a stack stands, and how far the camera is (both in px).
    pub depth: f32,
    pub camera: f32,
    /// A stack's turn (radians).
    pub turn: f32,
}

/// A cover's pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Centre x on screen (its own perspective's middle), depth, turn.
    pub x: f32,
    pub z: f32,
    pub turn: f32,
    /// 1 lit as the middle, darker further out; 0..1 how present (fading off the ends).
    pub light: f32,
    pub alpha: f32,
}

/// How tall a reflection is, as a part of what it reflects.
pub const REFLECT: f32 = 0.34;

impl Flow {
    pub fn new(side: f32, cx: f32, cy: f32) -> Flow {
        Flow { side, cx, cy, first: side * 0.80, step: side * 0.19, depth: side * 0.5, camera: side * 2.6, turn: 66_f32.to_radians() }
    }

    /// The cover `t` places from the middle.
    pub fn pose(&self, t: f32, room: f32) -> Pose {
        let s = t.signum();
        let a = t.abs();
        // into a stack: the turn and the depth come over the first place, smoothly
        let e = if a < 1.0 { a * a * (3.0 - 2.0 * a) } else { 1.0 };
        let x = if a < 1.0 { self.first * (0.35 * a + 0.65 * e) } else { self.first + (a - 1.0) * self.step };
        let light = if a < 1.0 { 1.0 - 0.38 * e } else { (0.62 - (a - 1.0) * 0.045).max(0.3) };
        let cx = self.cx + s * x;
        // fading out where the stage ends (room: half the stage's width)
        let edge = (room - x - self.side * 0.12) / (self.side * 0.25);
        Pose { x: cx, z: self.depth * e, turn: s * self.turn * e, light, alpha: edge.clamp(0.0, 1.0) }
    }

    /// The column `u` (−½…½ across the cover, left to right as printed) of a cover at `p`:
    /// its offset from the pose's centre and its half height.
    pub fn column(&self, p: &Pose, u: f32) -> (f32, f32) {
        let w = u * self.side;
        let (s, c) = p.turn.sin_cos();
        // a turned cover's outer edge comes toward us
        let z = p.z - w * s;
        let k = self.camera / (self.camera + z);
        (w * c * k, self.side * 0.5 * k)
    }

    /// The column at screen offset `dx` from the pose's centre (inverse of [`column`]).
    pub fn column_at(&self, p: &Pose, dx: f32) -> f32 {
        let (s, c) = p.turn.sin_cos();
        let f = self.camera;
        // dx = w c f / (f + z0 − w s)  ⇒  w = dx (f + z0) / (c f + dx s)
        let w = dx * (f + p.z) / (c * f + dx * s);
        w / self.side
    }

    /// The cover's outline: top-left, top-right, bottom-right, bottom-left (screen px).
    pub fn outline(&self, p: &Pose) -> [(f32, f32); 4] {
        let (lx, lh) = self.column(p, -0.5);
        let (rx, rh) = self.column(p, 0.5);
        [(p.x + lx, self.cy - lh), (p.x + rx, self.cy - rh), (p.x + rx, self.cy + rh), (p.x + lx, self.cy + lh)]
    }

    /// Its reflection's outline under it.
    pub fn reflection(&self, p: &Pose) -> [(f32, f32); 4] {
        let (lx, lh) = self.column(p, -0.5);
        let (rx, rh) = self.column(p, 0.5);
        [
            (p.x + lx, self.cy + lh),
            (p.x + rx, self.cy + rh),
            (p.x + rx, self.cy + rh + 2.0 * rh * REFLECT),
            (p.x + lx, self.cy + lh + 2.0 * lh * REFLECT),
        ]
    }
}

/// Whether `pt` is inside the quad `q` (convex, any winding).
pub fn inside(q: &[(f32, f32); 4], pt: (f32, f32)) -> bool {
    let mut sign = 0.0_f32;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let cross = (b.0 - a.0) * (pt.1 - a.1) - (b.1 - a.1) * (pt.0 - a.0);
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow() -> Flow {
        Flow::new(380.0, 800.0, 450.0)
    }

    #[test]
    fn the_middle_faces_us_whole() {
        let f = flow();
        let p = f.pose(0.0, 800.0);
        assert_eq!(p.turn, 0.0);
        let o = f.outline(&p);
        assert!((o[1].0 - o[0].0 - 380.0).abs() < 0.01);
        assert!((o[2].1 - o[1].1 - 380.0).abs() < 0.01);
    }

    #[test]
    fn stacks_turn_inward_with_outer_edges_nearer() {
        let f = flow();
        let r = f.pose(2.0, 800.0);
        let o = f.outline(&r);
        // right stack: its right (outer) edge is taller
        assert!(o[2].1 - o[1].1 > o[3].1 - o[0].1);
        let l = f.pose(-2.0, 800.0);
        let o = f.outline(&l);
        assert!(o[3].1 - o[0].1 > o[2].1 - o[1].1);
        // and narrow
        assert!(o[1].0 - o[0].0 < 200.0);
    }

    #[test]
    fn poses_move_on_continuously_and_outward() {
        let f = flow();
        let mut last = f.pose(-6.0, 2000.0).x;
        let mut t = -6.0;
        while t < 6.0 {
            t += 0.01;
            let p = f.pose(t, 2000.0);
            assert!(p.x > last - 1e-3, "x keeps going right at {t}");
            assert!((p.x - last).abs() < 8.0, "no jump at {t}");
            last = p.x;
        }
    }

    #[test]
    fn column_at_inverts_column() {
        let f = flow();
        for t in [0.0, 0.4, 1.0, -1.0, 3.0] {
            let p = f.pose(t, 800.0);
            for u in [-0.5, -0.2, 0.0, 0.3, 0.5] {
                let (dx, _) = f.column(&p, u);
                assert!((f.column_at(&p, dx) - u).abs() < 1e-3, "t {t} u {u}");
            }
        }
    }

    #[test]
    fn a_stack_cover_is_hit_inside_its_outline() {
        let f = flow();
        let p = f.pose(1.0, 800.0);
        let o = f.outline(&p);
        let mid = ((o[0].0 + o[1].0) * 0.5, f.cy);
        assert!(inside(&o, mid));
        assert!(!inside(&o, (o[1].0 + 5.0, f.cy)));
    }
}
