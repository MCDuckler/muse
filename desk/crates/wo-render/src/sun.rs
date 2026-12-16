//! The Sun scene's ramp (shaders/show/sun.frag): Lumen's live wallpaper, GNOME's "Dithered
//! Sun" drawn from code (lumen-comp src/wallpaper: the ramp, the stops fitted to the picture,
//! the dither), here moved by the show instead of the clock. The shader does the rings, the
//! dither and the beat; this makes the colour by radius (a 1024 x 1 picture) for a light
//! between the night picture and the day picture, golden hour and blue hour, and sends it
//! again only when it changes to the eye.
#[path = "sun_stops.rs"]
mod stops;

use crate::Gpu;

/// Texels over px of radius (of the picture's 4096 square).
pub const RAMP_N: usize = 1024;
pub const RAMP_PX: f32 = 4096.0;

/// What the light does to the picture (lumen-comp wallpaper/clock.rs Daylight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// 0 = the night picture, 1 = the day picture.
    pub day: f32,
    /// Golden hour, 0..1: a sunset's colours in the outer rings.
    pub golden: f32,
    /// Blue hour, 0..1: the field deep blue-violet.
    pub blue: f32,
}

impl Daylight {
    pub const NIGHT: Daylight = Daylight { day: 0.0, golden: 0.0, blue: 0.0 };
    pub const DAY: Daylight = Daylight { day: 1.0, golden: 0.0, blue: 0.0 };

    /// The light for the scene's knobs and the show now (the common block): uM1 the day,
    /// uM2 how much the music moves it; a build is golden hour (the shader sinks the sun the
    /// same way: keep the two in step), a quiet stretch blue hour at night.
    pub fn of_show(common: &[f32; 35]) -> Daylight {
        let (intensity, build, m1, m2) = (common[5], common[15], common[18], common[19]);
        let s = (m2 * 2.0).clamp(0.0, 1.0);
        let day = m1.clamp(0.0, 1.0);
        let golden = (s * build).clamp(0.0, 1.0);
        let blue = (s * 0.7 * (1.0 - intensity).clamp(0.0, 1.0) * (1.0 - day)).clamp(0.0, 1.0);
        Daylight { day, golden, blue }
    }

    /// The light for a layer: [of_show], with the colours held where the hands hold them
    /// (uLook.z: no golden hour, no blue hour).
    pub fn of_layer(common: &[f32; 35], look: &[f32; 4]) -> Daylight {
        let d = Daylight::of_show(common);
        if look[2] > 0.5 { Daylight { golden: 0.0, blue: 0.0, ..d } } else { d }
    }

    /// Equal to the eye (the ramp's 8 bits): no new ramp needed.
    fn key(&self) -> [i32; 3] {
        [(self.day * 400.0) as i32, (self.golden * 200.0) as i32, (self.blue * 200.0) as i32]
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ramp for `l`: RAMP_N RGBA texels over RAMP_PX px of radius. Alpha: how much the mid
/// rings take the palette's colour. (lumen-comp wallpaper::ramp, line for line.)
pub fn ramp(l: &Daylight) -> Vec<u8> {
    let mut out = Vec::with_capacity(RAMP_N * 4);
    for i in 0..RAMP_N {
        let r = i as f32 / (RAMP_N - 1) as f32 * RAMP_PX;
        let n = oklab(sample(stops::NIGHT, r));
        let d = oklab(sample(stops::DAY, r));
        // Night comes in from the outside: the sky darkens first, the sun last (an even
        // blend would pass every ring through brown).
        let w = (r / 3000.0).min(1.0);
        let local = smoothstep(0.0, 1.0, (l.day - 0.55 * w) / 0.45);
        let mut lab = [0, 1, 2].map(|j| n[j] + (d[j] - n[j]) * local);
        let mut c = linear_srgb(lab);
        // the sun itself sets through ember red, not through grey
        let ember_k = (1.0 - (2.0 * local - 1.0).powi(2)).max(0.0).sqrt() * (1.0 - smoothstep(0.08, 0.4, w));
        if ember_k > 0.0 {
            let ember = [1.0, 0.16, 0.035];
            let bright = (c[0] + c[1] + c[2]) / 3.0;
            let e = ember.map(|v| v * (0.35 + 0.65 * bright).min(1.0));
            c = [0, 1, 2].map(|j| c[j] + (e[j] - c[j]) * 0.75 * ember_k);
        }
        // golden hour: gold at the sun, coral, rose at the edge
        if l.golden > 0.0 {
            let gold = [1.0, 0.64, 0.19];
            let coral = [1.0, 0.21, 0.16];
            let violet = [0.62, 0.12, 0.30];
            let sunset: [f32; 3] = if w < 0.5 {
                let t = w / 0.5;
                [0, 1, 2].map(|j| gold[j] + (coral[j] - gold[j]) * t)
            } else {
                let t = (w - 0.5) / 0.5;
                [0, 1, 2].map(|j| coral[j] + (violet[j] - coral[j]) * t)
            };
            let g = 0.38 * l.golden * smoothstep(0.15, 0.45, w);
            c = [0, 1, 2].map(|j| c[j] + (sunset[j] - c[j]) * g);
        }
        // blue hour: the field goes deep blue-violet
        if l.blue > 0.0 {
            let w = 0.5 * l.blue * smoothstep(1500.0, 2600.0, r);
            let indigo = [0.022, 0.014, 0.10];
            c = [0, 1, 2].map(|j| c[j] + (indigo[j] - c[j]) * w);
        }
        lab = oklab_from_linear(c);
        let s = linear_srgb(lab).map(to_srgb);
        let mid = smoothstep(400.0, 900.0, r) * (1.0 - smoothstep(1800.0, 2600.0, r));
        out.extend_from_slice(&[s[0], s[1], s[2], (mid * 255.0) as u8]);
    }
    out
}

fn sample(stops: &[(f32, [f32; 3])], r: f32) -> [f32; 3] {
    let i = stops.partition_point(|s| s.0 <= r);
    if i == 0 {
        return stops[0].1;
    }
    if i >= stops.len() {
        return stops[stops.len() - 1].1;
    }
    let (a, b) = (stops[i - 1], stops[i]);
    let t = (r - a.0) / (b.0 - a.0).max(1e-3);
    [0, 1, 2].map(|j| a.1[j] + (b.1[j] - a.1[j]) * t)
}

fn to_linear(v: f32) -> f32 {
    let v = (v / 255.0).clamp(0.0, 1.0);
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

fn oklab_from_linear(c: [f32; 3]) -> [f32; 3] {
    let l = 0.412_221_47 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2];
    let m = 0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2];
    let s = 0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2];
    let (l, m, s) = (l.max(0.0).cbrt(), m.max(0.0).cbrt(), s.max(0.0).cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn oklab(srgb: [f32; 3]) -> [f32; 3] {
    oklab_from_linear(srgb.map(to_linear))
}

fn linear_srgb(lab: [f32; 3]) -> [f32; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// The ramp on the GPU: made at the first Sun frame, sent again when the light changes.
#[derive(Default)]
pub struct Sun {
    tex: Option<(wgpu::Texture, wgpu::TextureView)>,
    key: Option<[i32; 3]>,
}

impl Sun {
    /// The ramp for `light`, current.
    pub fn view(&mut self, gpu: &Gpu, light: Daylight) -> &wgpu::TextureView {
        if self.key != Some(light.key()) {
            let bytes = ramp(&light);
            match &self.tex {
                Some((t, _)) => gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &bytes,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(RAMP_N as u32 * 4), rows_per_image: Some(1) },
                    wgpu::Extent3d { width: RAMP_N as u32, height: 1, depth_or_array_layers: 1 },
                ),
                None => {
                    let t = crate::upload(gpu, RAMP_N as u32, 1, &bytes);
                    let v = t.create_view(&Default::default());
                    self.tex = Some((t, v));
                }
            }
            self.key = Some(light.key());
        }
        &self.tex.as_ref().unwrap().1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_ends_are_the_pictures() {
        // the night picture's field at the far end, the day picture's white core
        let r = ramp(&Daylight::NIGHT);
        let field = &r[(RAMP_N - 1) * 4..RAMP_N * 4 - 1];
        let want = sample(stops::NIGHT, RAMP_PX);
        for j in 0..3 {
            assert!((field[j] as f32 - want[j]).abs() <= 1.5, "{field:?} {want:?}");
        }
        let d = ramp(&Daylight::DAY);
        assert!(d[0..3].iter().all(|&v| v > 240), "{:?}", &d[0..3]);
    }

    #[test]
    fn a_build_is_golden() {
        let mut c = [0.0f32; 35];
        c[5] = 1.0;
        c[19] = 0.5;
        assert_eq!(Daylight::of_show(&c), Daylight::NIGHT);
        c[15] = 0.5;
        assert!((Daylight::of_show(&c).golden - 0.5).abs() < 1e-6);
    }
}
