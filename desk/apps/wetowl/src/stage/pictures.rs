//! The stage's pictures, made on the CPU: GPUI draws pictures but never turns one.
//!
//! The vinyl looks the same at any angle (its grooves are circles and its light stays where
//! the room's lamp is), so it is drawn once per size and never turned. Only the label shows
//! a record turning, and it is small: it is turned here each frame into one picture, the
//! last one let go. Reflections and the room's wash are made once per cover.
use std::sync::Arc;

use gpui::RenderImage;
use image::{RgbaImage, imageops};

/// The label's radius, as a part of the record's.
pub const LABEL: f32 = 0.335;

/// RGBA (straight) to a GPU picture (GPUI keeps BGRA).
pub fn gpu(img: RgbaImage) -> Arc<RenderImage> {
    let (w, h) = img.dimensions();
    let mut px = img.into_raw();
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, px).expect("sized");
    Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A cheap hash to a number in 0..1 (the pressing's grain, ring by ring).
fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}

/// The record without its label, `d` px across: black vinyl, the grooves of a side with the
/// quiet bands between its songs, a glossy lead-in and run-out, the rim; and the room's light
/// on it (two soft sheens opposite each other, where grooves catch a lamp up and to the left).
pub fn vinyl(d: u32) -> RgbaImage {
    let mut img = RgbaImage::new(d, d);
    let r = d as f32 * 0.5;
    // the songs' gaps, as parts of the radius (a side of five or six)
    let gaps = [0.47, 0.565, 0.655, 0.742, 0.83];
    let light = -2.25_f32; // up and to the left
    for y in 0..d {
        for x in 0..d {
            let fx = x as f32 + 0.5 - r;
            let fy = y as f32 + 0.5 - r;
            let dist = (fx * fx + fy * fy).sqrt();
            let rr = dist / r;
            // edge, soft over one pixel
            let a = (r - dist + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let theta = fy.atan2(fx);
            // the lamp in the grooves: two lobes, the second (opposite) a little weaker
            let c = (theta - light).cos();
            let lobe = c.abs().powf(26.0) * if c > 0.0 { 1.0 } else { 0.7 };
            let broad = c.abs().powf(5.0) * 0.32;
            let mut v: f32;
            let mut sheen: f32;
            if rr < LABEL + 0.012 {
                // under the label
                v = 0.05;
                sheen = 0.0;
            } else if rr < 0.37 {
                // run-out: smooth and shiny
                v = 0.055;
                sheen = (lobe * 0.55 + broad * 0.35) * 0.9;
            } else if rr < 0.958 {
                // grooves: a fine ring every ~1.3 px, a little grain from ring to ring
                let ring = dist / 1.3;
                let grain = hash(ring as u32) * 0.012;
                let fine = (ring * std::f32::consts::TAU).sin() * 0.006;
                v = 0.043 + grain + fine;
                let mut s = lobe * 0.42 + broad * 0.22;
                for g in gaps {
                    // a quiet band: smooth, so it shines a little more and reads as a line
                    let k = 1.0 - smooth(0.0, 0.0055, (rr - g).abs());
                    v += k * 0.012;
                    s += k * lobe * 0.35;
                }
                sheen = s;
            } else if rr < 0.986 {
                // lead-in
                v = 0.06;
                sheen = lobe * 0.5 + broad * 0.3;
            } else {
                // the rim, catching the light a little all round
                v = 0.11 - (rr - 0.986) * 2.5;
                sheen = broad * 0.5;
            }
            // a touch of the room over the whole face
            v += (1.0 - rr) * 0.02;
            sheen = sheen.min(1.0);
            let base = v + sheen * 0.5;
            // the lamp is a shade cool
            let rgb = [base * 0.97, base * 0.985, base * 1.04 + sheen * 0.01];
            let px = img.get_pixel_mut(x, y);
            *px = image::Rgba([to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), to8(a)]);
        }
    }
    img
}

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The label as printed: the cover (a square) cut to the label's circle at `d` px, its edge
/// a little darker, the hole in the middle. Turned per frame by [`turn`].
pub fn label_from_cover(side: u32, rgba: &[u8], d: u32) -> Option<RgbaImage> {
    let src = RgbaImage::from_raw(side, side, rgba.to_vec())?;
    // the middle of the cover, as most labels print it: a little in from the edges
    let inset = side / 14;
    let crop = imageops::crop_imm(&src, inset, inset, side - 2 * inset, side - 2 * inset).to_image();
    let mut img = imageops::resize(&crop, d, d, imageops::FilterType::Triangle);
    finish_label(&mut img);
    Some(img)
}

/// A label for a record without a cover: two inks (its colour and a pale one), a ring and a
/// band, so it still shows turning.
pub fn plain_label(rgb: u32, d: u32) -> RgbaImage {
    let ink = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let pale = [232u8, 226, 214];
    let mut img = RgbaImage::new(d, d);
    let r = d as f32 * 0.5;
    for y in 0..d {
        for x in 0..d {
            let fx = x as f32 + 0.5 - r;
            let fy = y as f32 + 0.5 - r;
            let rr = (fx * fx + fy * fy).sqrt() / r;
            let theta = fy.atan2(fx);
            // a band across the upper half, a fine ring near the edge
            let band = fy < -r * 0.18 && fy > -r * 0.5;
            let ring = (rr - 0.82).abs() < 0.025;
            let tick = rr > 0.6 && rr < 0.72 && (theta - 0.4).abs() < 0.08;
            let c = if band || ring || tick { pale } else { ink };
            img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
        }
    }
    finish_label(&mut img);
    img
}

/// A sleeve without a cover: card in the record's colour, a little darker toward its foot,
/// the round hole a record's label shows through.
pub fn plain_sleeve(rgb: u32, d: u32) -> RgbaImage {
    let c = [((rgb >> 16) & 0xff) as f32, ((rgb >> 8) & 0xff) as f32, (rgb & 0xff) as f32];
    let pale = [232.0, 226.0, 214.0];
    let mut img = RgbaImage::new(d, d);
    let r = d as f32 * 0.5;
    for y in 0..d {
        for x in 0..d {
            let fx = x as f32 + 0.5 - r;
            let fy = y as f32 + 0.5 - r;
            let rr = (fx * fx + fy * fy).sqrt() / r;
            let shade = 1.0 - 0.22 * (y as f32 / d as f32);
            let mut px = [c[0] * shade, c[1] * shade, c[2] * shade];
            // the hole: the dark record, the label in it, a soft edge
            let hole = 1.0 - smooth(0.34, 0.36, rr);
            if hole > 0.0 {
                let inner = if rr < 0.21 { [pale[0] * 0.8 + c[0] * 0.2, pale[1] * 0.8 + c[1] * 0.2, pale[2] * 0.8 + c[2] * 0.2] } else { [16.0, 16.0, 18.0] };
                for k in 0..3 {
                    px[k] = px[k] * (1.0 - hole) + inner[k] * hole;
                }
            }
            img.put_pixel(x, y, image::Rgba([px[0] as u8, px[1] as u8, px[2] as u8, 255]));
        }
    }
    img
}

/// The label's darker edge (pressed into the vinyl) and the spindle hole.
fn finish_label(img: &mut RgbaImage) {
    let d = img.width();
    let r = d as f32 * 0.5;
    for y in 0..d {
        for x in 0..d {
            let fx = x as f32 + 0.5 - r;
            let fy = y as f32 + 0.5 - r;
            let rr = (fx * fx + fy * fy).sqrt() / r;
            let edge = 1.0 - smooth(0.9, 1.0, rr) * 0.35;
            let hole = smooth(0.045, 0.06, rr);
            let p = img.get_pixel_mut(x, y);
            for c in 0..3 {
                p.0[c] = (p.0[c] as f32 * edge * hole + 18.0 * (1.0 - hole)) as u8;
            }
            p.0[3] = 255;
        }
    }
}

/// `src` turned by `angle` radians (clockwise on screen), into `out` (same size), bilinear in
/// fixed point. Only the label's circle is written (it is drawn cut round); channels are
/// copied as they are (keep the source BGRA for [`gpu_ready`]).
pub fn turn(src: &RgbaImage, angle: f32, out: &mut RgbaImage) {
    let d = src.width() as i32;
    let r = d as f32 * 0.5;
    let (s, c) = (-angle).sin_cos();
    let raw = src.as_raw();
    let o = out.as_mut();
    let lim = (d - 2) as i64;
    // 16.16 fixed point
    let fx16 = |v: f32| (v * 65536.0) as i64;
    let (dc, ds) = (fx16(c), fx16(s));
    for y in 0..d {
        let fy = y as f32 + 0.5 - r;
        // the row's span inside the circle
        let half = (r * r - fy * fy).max(0.0).sqrt();
        let x0 = ((r - half).floor() as i32).clamp(0, d);
        let x1 = ((r + half).ceil() as i32).clamp(0, d);
        let fx = x0 as f32 + 0.5 - r;
        let mut sx = fx16(c * fx - s * fy + r - 0.5);
        let mut sy = fx16(s * fx + c * fy + r - 0.5);
        let mut i = ((y * d + x0) * 4) as usize;
        for _ in x0..x1 {
            let (ix, iy) = ((sx >> 16).clamp(0, lim), (sy >> 16).clamp(0, lim));
            let u = ((sx >> 8) & 0xff) as u32;
            let v = ((sy >> 8) & 0xff) as u32;
            let p = ((iy * d as i64 + ix) * 4) as usize;
            let q = p + (d as usize) * 4;
            let w00 = (256 - u) * (256 - v);
            let w10 = u * (256 - v);
            let w01 = (256 - u) * v;
            let w11 = u * v;
            for k in 0..3 {
                let t = raw[p + k] as u32 * w00 + raw[p + 4 + k] as u32 * w10 + raw[q + k] as u32 * w01 + raw[q + 4 + k] as u32 * w11;
                o[i + k] = (t >> 16) as u8;
            }
            o[i + 3] = 255;
            sx += dc;
            sy += ds;
            i += 4;
        }
    }
}

/// An image already in GPUI's BGRA to a GPU picture.
pub fn gpu_ready(img: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}

/// RGBA to BGRA in place.
pub fn to_bgra(img: &mut RgbaImage) {
    for p in img.as_mut().chunks_exact_mut(4) {
        p.swap(0, 2);
    }
}

/// The room's wash: the cover blurred to its colours (made tiny, drawn the size of the stage).
pub fn wash(side: u32, rgba: &[u8]) -> Option<RgbaImage> {
    let src = RgbaImage::from_raw(side, side, rgba.to_vec())?;
    let tiny = imageops::resize(&src, 10, 10, imageops::FilterType::Triangle);
    Some(imageops::resize(&tiny, 64, 64, imageops::FilterType::CatmullRom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_moves_a_corner_clockwise() {
        // a mark at the top: a quarter turn clockwise puts it on the right
        let mut src = RgbaImage::new(32, 32);
        for y in 2..6 {
            for x in 14..18 {
                src.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        let mut out = RgbaImage::new(32, 32);
        turn(&src, std::f32::consts::FRAC_PI_2, &mut out);
        assert!(out.get_pixel(28, 16).0[0] > 200, "top went right");
        assert!(out.get_pixel(16, 3).0[0] < 50);
    }

    #[test]
    fn vinyl_is_round_and_dark() {
        let v = vinyl(64);
        assert_eq!(v.get_pixel(0, 0).0[3], 0);
        let mid = v.get_pixel(32, 50).0;
        assert_eq!(mid[3], 255);
        assert!(mid[0] < 90);
    }
}

#[cfg(test)]
mod bench {
    #[test]
    #[ignore]
    fn turn_speed() {
        let src = super::plain_label(0x884422, 432);
        let mut out = image::RgbaImage::new(432, 432);
        let t = std::time::Instant::now();
        for i in 0..100 {
            super::turn(&src, i as f32 * 0.01, &mut out);
        }
        let a = t.elapsed().as_secs_f64() * 10.0;
        eprintln!("turn {a:.2} ms");
    }
}
