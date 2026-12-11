//! Turned covers drawn. GPUI draws pictures upright only, so:
//!
//! - a cover resting in a stack is warped once on the CPU (all of a stack's covers have one
//!   shape), its reflection with it, edges smooth;
//! - a cover on its way (turning between the middle and a stack) is drawn on the GPU as thin
//!   upright strips of its picture, each strip as tall as that column is seen.
use std::sync::Arc;

use gpui::{Bounds, Corners, Pixels, Point, RenderImage, Window, point, px, size};
use image::RgbaImage;

use super::geometry::{Flow, Pose, REFLECT};

/// A warped stack cover: its picture (BGRA, cover and reflection) and where its top-left
/// sits from the pose's centre x and the flow's centre line, and its size (logical px).
pub struct Warped {
    pub img: Arc<RenderImage>,
    pub dx: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
}

/// `src` (straight RGBA, square) turned as a stack's cover at `pose` (its x ignored), at
/// `scale` device px per logical px. The reflection is under it, faded.
pub fn warp(flow: &Flow, pose: &Pose, src: &RgbaImage, scale: f32) -> Option<(RgbaImage, f32, f32, f32, f32)> {
    let (l, lh) = flow.column(pose, -0.5);
    let (r, rh) = flow.column(pose, 0.5);
    let hh = lh.max(rh);
    let (x0, x1) = (l.min(r), l.max(r));
    let wl = x1 - x0;
    let hl = 2.0 * hh * (1.0 + REFLECT);
    let (w, h) = ((wl * scale).ceil() as u32 + 1, (hl * scale).ceil() as u32 + 1);
    if w < 2 || h < 2 || w > 4096 || h > 4096 {
        return None;
    }
    let sw = src.width() as f32;
    let raw = src.as_raw();
    let sd = src.width() as usize;
    let sample = |sx: f32, sy: f32| -> [f32; 4] {
        let sx = sx.clamp(0.0, sw - 1.001);
        let sy = sy.clamp(0.0, sw - 1.001);
        let (ix, iy) = (sx as usize, sy as usize);
        let (u, v) = (sx - ix as f32, sy - iy as f32);
        let p = (iy * sd + ix) * 4;
        let q = p + sd * 4;
        let mut o = [0.0; 4];
        for k in 0..4 {
            let a = raw[p + k] as f32 + (raw[p + 4 + k] as f32 - raw[p + k] as f32) * u;
            let b = raw[q + k] as f32 + (raw[q + 4 + k] as f32 - raw[q + k] as f32) * u;
            o[k] = a + (b - a) * v;
        }
        o
    };
    let mut out = RgbaImage::new(w, h);
    let o = out.as_mut();
    for col in 0..w {
        // the column's middle, logical px from the pose's centre
        let dx = x0 + (col as f32 + 0.5) / scale;
        let u = flow.column_at(pose, dx);
        // coverage across the cover's two side edges
        let side_a = ((0.5 - u.abs()) * flow.side * 0.5 * scale + 0.5).clamp(0.0, 1.0);
        if side_a <= 0.0 {
            continue;
        }
        let (_, ch) = flow.column(pose, u.clamp(-0.5, 0.5));
        let sx = (u + 0.5) * sw - 0.5;
        // cover rows: top at hh − ch, bottom at hh + ch (logical, from the image's top)
        let top = (hh - ch) * scale;
        let bot = (hh + ch) * scale;
        let refl_end = bot + 2.0 * ch * REFLECT * scale;
        let row0 = top.floor().max(0.0) as u32;
        let row1 = (refl_end.ceil() as u32).min(h);
        for row in row0..row1 {
            let y = row as f32 + 0.5;
            let (px_, a) = if y < bot {
                let cov = ((y - top + 0.5).clamp(0.0, 1.0)).min((bot - y + 0.5).clamp(0.0, 1.0));
                let v = (y - top) / (bot - top);
                (sample(sx, v * sw - 0.5), cov)
            } else {
                // the floor: the cover upside down, fading out
                let d = (y - bot) / (refl_end - bot);
                let v = 1.0 - (y - bot) / (bot - top);
                let fade = (1.0 - d).powf(1.7) * 0.32;
                (sample(sx, v * sw - 0.5), fade)
            };
            let a = a * side_a;
            let i = ((row * w + col) * 4) as usize;
            // BGRA, straight alpha
            o[i] = px_[2] as u8;
            o[i + 1] = px_[1] as u8;
            o[i + 2] = px_[0] as u8;
            o[i + 3] = (a * 255.0 + 0.5) as u8;
        }
    }
    Some((out, x0, -hh, wl, hl))
}

pub fn warped(flow: &Flow, pose: &Pose, src: &RgbaImage, scale: f32) -> Option<Warped> {
    let (img, dx, dy, w, h) = warp(flow, pose, src, scale)?;
    Some(Warped { img: Arc::new(RenderImage::new(vec![image::Frame::new(img)])), dx, dy, w, h })
}

/// A cover at any pose as upright strips of `face` (and its reflection `refl`, already
/// upside down and faded), `o` the canvas origin.
pub fn strips(window: &mut Window, o: Point<Pixels>, flow: &Flow, p: &Pose, face: &Arc<RenderImage>, refl: Option<&Arc<RenderImage>>) {
    let (l, _) = flow.column(p, -0.5);
    let (r, _) = flow.column(p, 0.5);
    let wide = (r - l).abs();
    // about two logical px a strip, fewer when nearly flat
    let flat = p.turn.abs() < 0.002;
    let n = if flat { 1 } else { ((wide / 2.0).ceil() as usize).clamp(4, 200) };
    for i in 0..n {
        let (u0, u1) = (-0.5 + i as f32 / n as f32, -0.5 + (i + 1) as f32 / n as f32);
        let (a, ha) = flow.column(p, u0);
        let (b, hb) = flow.column(p, u1);
        let hh = (ha + hb) * 0.5;
        let (x0, x1) = (p.x + a.min(b), p.x + a.max(b));
        // a hair of overlap: no seams
        let pad = if flat { 0.0 } else { 0.35 };
        let full = (x1 - x0) / (u1 - u0);
        let img_x = x0 - (u0 + 0.5) * full;
        let clip = Bounds::new(point(o.x + px(x0 - pad), o.y + px(flow.cy - hh)), size(px(x1 - x0 + 2.0 * pad), px(2.0 * hh)));
        let whole = Bounds::new(point(o.x + px(img_x), o.y + px(flow.cy - hh)), size(px(full), px(2.0 * hh)));
        let _ = window.paint_image(clip, whole, Corners::default(), face.clone(), 0, false);
        if let Some(refl) = refl {
            let rh = 2.0 * hh * REFLECT;
            let clip = Bounds::new(point(o.x + px(x0 - pad), o.y + px(flow.cy + hh)), size(px(x1 - x0 + 2.0 * pad), px(rh)));
            let whole = Bounds::new(point(o.x + px(img_x), o.y + px(flow.cy + hh)), size(px(full), px(rh)));
            let _ = window.paint_image(clip, whole, Corners::default(), refl.clone(), 0, false);
        }
    }
}

/// The reflection picture for strips and the middle: the cover upside down, its top part
/// fading (straight RGBA in, BGRA out), small: the floor softens it anyway.
pub fn reflection(src: &RgbaImage) -> RgbaImage {
    let side = 160;
    let small = image::imageops::resize(src, side, side, image::imageops::FilterType::Triangle);
    let h = (side as f32 * REFLECT).round() as u32;
    let mut out = RgbaImage::new(side, h);
    for y in 0..h {
        let d = y as f32 / h as f32;
        let fade = (1.0 - d).powf(1.7) * 0.32;
        for x in 0..side {
            let p = small.get_pixel(x, side - 1 - y).0;
            out.put_pixel(x, y, image::Rgba([p[2], p[1], p[0], (fade * 255.0) as u8]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_cover_warps_to_its_outline() {
        let f = Flow::new(300.0, 500.0, 300.0);
        let p = f.pose(2.0, 2000.0);
        let mut src = RgbaImage::new(64, 64);
        for px in src.pixels_mut() {
            *px = image::Rgba([200, 100, 50, 255]);
        }
        let (img, dx, dy, w, h) = warp(&f, &p, &src, 1.0).unwrap();
        let o = f.outline(&p);
        assert!((dx - (o[0].0 - p.x)).abs() < 1.0 && (w - (o[1].0 - o[0].0)).abs() < 1.0);
        assert!(dy < 0.0 && h > -dy * 2.0);
        // the middle of the cover is opaque and the colour came through (BGRA)
        let c = img.get_pixel((w * 0.5) as u32, (-dy) as u32).0;
        assert_eq!((c[0], c[2], c[3]), (50, 200, 255));
        // the far (left) top corner is outside: transparent
        assert_eq!(img.get_pixel(1, 1).0[3], 0);
    }
}
