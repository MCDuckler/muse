//! Cover Flow: covers in a row, the middle one facing, the others turned in two stacks,
//! standing on a mirror floor. Used by Now Playing (the list playing, the record rising out
//! of the middle sleeve) and by Albums (the library's albums).
pub mod geometry;
pub mod pictures;
pub mod warp;

use std::sync::Arc;

use gpui::{Hsla, PathBuilder, Pixels, Point, Window, point, px};

use self::geometry::{Flow, Pose};
use self::pictures::Pictures;

/// One cover in the flow: its picture's key, its place from the middle, and the colour drawn
/// while its picture has not come.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub key: u64,
    pub t: f32,
    pub color: u32,
}

/// What was drawn where (nearest first), for clicks.
pub type Hits = Vec<(usize, [(f32, f32); 4])>;

fn quad(window: &mut Window, o: Point<Pixels>, q: &[(f32, f32); 4], color: Hsla) {
    let mut pb = PathBuilder::fill();
    for (i, p) in q.iter().enumerate() {
        let p = point(o.x + px(p.0), o.y + px(p.1));
        if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn hsla(c: u32, a: f32) -> Hsla {
    let mut h: Hsla = gpui::rgb(c).into();
    h.a = a;
    h
}

/// Paints the flow: the far covers first, `behind` called just before each cover (what
/// stands behind it: its record; behind the nearest, the arm too, flagged). Returns where
/// each cover went, nearest first.
pub fn paint(
    window: &mut Window,
    o: Point<Pixels>,
    flow: &Flow,
    items: &[Item],
    pics: &mut Pictures,
    room: f32,
    scale: f32,
    mut behind: impl FnMut(&mut Window, usize, &Pose, bool),
) -> Hits {
    let mut order: Vec<(usize, Item, Pose)> = items.iter().enumerate().map(|(i, it)| (i, *it, flow.pose(it.t, room))).filter(|(_, _, p)| p.alpha > 0.003).collect();
    order.sort_by(|a, b| b.1.t.abs().total_cmp(&a.1.t.abs()));
    let mut hits: Hits = vec![];
    let nearest = order.last().map(|(i, _, _)| *i);
    for (i, it, pose) in order {
        behind(window, i, &pose, Some(i) == nearest);
        let outline = flow.outline(&pose);
        let at_rest = (pose.turn.abs() - flow.turn).abs() < 1e-4 && (pose.z - flow.depth).abs() < 1e-3;
        let mut drawn = false;
        if at_rest && let Some(w) = pics.warp(it.key, flow, &pose, scale) {
            let b = gpui::Bounds::new(point(o.x + px(pose.x + w.dx), o.y + px(flow.cy + w.dy)), gpui::size(px(w.w), px(w.h)));
            let _ = window.paint_image(b, b, gpui::Corners::default(), w.img.clone(), 0, false);
            drawn = true;
        }
        if !drawn && let Some(e) = pics.get(it.key) {
            let (face, refl): (Arc<_>, Arc<_>) = (e.face.clone(), e.refl.clone());
            warp::strips(window, o, flow, &pose, &face, Some(&refl));
            drawn = true;
        }
        if !drawn {
            // its colour, and its colour on the floor
            quad(window, o, &outline, hsla(it.color, 1.0));
            quad(window, o, &flow.reflection(&pose), hsla(it.color, 0.12));
        }
        // further out, darker; at the ends, gone into the dark
        let dark = 1.0 - pose.light * pose.alpha;
        if dark > 0.004 {
            quad(window, o, &outline, hsla(0x000000, dark));
            quad(window, o, &flow.reflection(&pose), hsla(0x000000, dark));
        }
        hits.push((i, outline));
    }
    hits.reverse();
    hits
}

/// The cover under `pt`, nearest first.
pub fn hit(hits: &Hits, pt: (f32, f32)) -> Option<usize> {
    hits.iter().find(|(_, q)| geometry::inside(q, pt)).map(|(i, _)| *i)
}

