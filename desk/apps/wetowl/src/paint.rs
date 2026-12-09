//! Drawing in a canvas: colours, text, triangles, lines (the booth and its waveforms).
use gpui::{App, Bounds, Font, FontWeight, Hsla, PathBuilder, Pixels, Point, SharedString, TextAlign, TextRun, Window, fill, point, px, rgb, size};

pub fn c(v: u32) -> Hsla {
    rgb(v).into()
}

pub fn c_a(v: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(v).into();
    h.a = a.clamp(0., 1.);
    h
}

/// `a` towards `b` by `k` (0xRRGGBB).
pub fn mix(a: u32, b: u32, k: f32) -> u32 {
    let ch = |v: u32, s: u32| ((v >> s) & 0xff) as f32;
    let m = |s: u32| ((ch(a, s) + (ch(b, s) - ch(a, s)) * k.clamp(0., 1.)).round().clamp(0., 255.) as u32) << s;
    m(16) | m(8) | m(0)
}

pub fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub const MONO: &str = "monospace";

/// Text at `at`: `h` 0 left / 0.5 centre / 1 right of it, `v` likewise top to bottom. The
/// width it took.
#[allow(clippy::too_many_arguments)]
pub fn text(window: &mut Window, cx: &mut App, at: Point<Pixels>, h: f32, v: f32, s: &str, sz: f32, color: Hsla, weight: FontWeight, mono: bool) -> f32 {
    if s.is_empty() {
        return 0.;
    }
    let mut font: Font = gpui::font(if mono { MONO } else { lumen_ui::theme::FONT });
    font.weight = weight;
    let run = TextRun { len: s.len(), font, color, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(SharedString::from(s.to_string()), px(sz), &[run], None);
    let w = f32::from(line.width);
    let lh = sz * 1.25;
    let origin = point(at.x - px(w * h), at.y - px(lh * v));
    let _ = line.paint(origin, px(lh), TextAlign::Left, None, window, cx);
    w
}

/// How wide `s` is.
pub fn text_width(window: &Window, s: &str, sz: f32, weight: FontWeight) -> f32 {
    let mut font: Font = gpui::font(lumen_ui::theme::FONT);
    font.weight = weight;
    let run = TextRun { len: s.len(), font, color: c(0), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(SharedString::from(s.to_string()), px(sz), &[run], None).width)
}

pub fn rect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
    if w <= 0. || h <= 0. {
        return;
    }
    window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), color));
}

pub fn rect_r(window: &mut Window, x: f32, y: f32, w: f32, h: f32, r: f32, color: Hsla) {
    if w <= 0. || h <= 0. {
        return;
    }
    window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), color).corner_radii(px(r)));
}

/// A vertical line `w` wide centred on `x`.
pub fn vline(window: &mut Window, x: f32, top: f32, bottom: f32, w: f32, color: Hsla) {
    rect(window, x - w / 2., top, w, bottom - top, color);
}

/// A filled polygon.
pub fn poly(window: &mut Window, pts: &[(f32, f32)], color: Hsla) {
    let mut pb = PathBuilder::fill();
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(point(px(x), px(y)));
        } else {
            pb.line_to(point(px(x), px(y)));
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// A polyline `w` wide.
pub fn line(window: &mut Window, pts: &[(f32, f32)], w: f32, color: Hsla) {
    let mut pb = PathBuilder::stroke(px(w));
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(point(px(x), px(y)));
        } else {
            pb.line_to(point(px(x), px(y)));
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

pub fn fx(b: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
}
