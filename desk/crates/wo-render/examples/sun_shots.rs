//! The Sun scene (shaders/show/sun.frag + wo_render::sun's ramp) drawn bare, headless, at
//! a few moments of a record — no director, no treatment, no finish — and one sheet of them.
//!   cargo run --release -p wo-render --example sun_shots -- <out dir>
use std::path::PathBuf;

use wo_render::sun::{Daylight, Sun};
use wo_render::{Gpu, Pass};

const NAMES: [&str; 35] = wo_render::stage::COMMON_NAMES;

/// A moment: its name and the common block's values that differ from a quiet bar.
type Moment = (&'static str, &'static [(&'static str, f32)]);

const MOMENTS: &[Moment] = &[
    ("still night", &[("uM2", 0.0)]),
    ("still day", &[("uM1", 1.0), ("uM2", 0.0)]),
    ("night, beat", &[("uBeatDecay", 1.0), ("uDownbeat", 1.0), ("uEnergy", 0.8), ("uBarSaw", 0.0)]),
    ("night, mid bar", &[("uBeatDecay", 0.3), ("uEnergy", 0.6), ("uBarSaw", 0.5)]),
    ("night, build", &[("uBuild", 0.8), ("uEnergy", 0.7), ("uBarSaw", 0.3)]),
    ("night, drop +2 beats", &[("uDropNear", 1.0 - 2.0 / 32.0), ("uEnergy", 1.0), ("uBeatDecay", 0.8)]),
    ("night, phrase ripple", &[("uBarIndex", 16.0), ("uBarSaw", 0.35), ("uEnergy", 0.6)]),
    ("day, build", &[("uM1", 1.0), ("uBuild", 0.7), ("uEnergy", 0.7)]),
    ("night, breakdown", &[("uIntensity", 0.2), ("uEnergy", 0.2)]),
];

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "sun-shots".into()));
    std::fs::create_dir_all(&out).unwrap();
    let gpu = Gpu::headless().expect("a GPU");
    let (w, h) = (960u32, 540u32);
    let f = wo_render::wo_shaders::fit_shipped("sun.frag").unwrap_or_else(|t| panic!("{t}"));
    let pass = Pass::new(&gpu, &f, wgpu::TextureFormat::Rgba8Unorm);
    let cols = 3u32;
    let rows = (MOMENTS.len() as u32).div_ceil(cols);
    let mut sheet = image::RgbaImage::new(w * cols, h * rows);
    for (k, (name, set)) in MOMENTS.iter().enumerate() {
        let mut common = [0.0f32; 35];
        let quiet: &[(&str, f32)] = &[("uTime", 30.0), ("uIntensity", 1.0), ("uEnergy", 0.5), ("uHue", 0.92), ("uHue2", 0.55), ("uM2", 0.5), ("uM3", 0.35), ("uExposure", 0.8), ("uBarIndex", 5.0)];
        for (n, v) in quiet.iter().chain(set.iter()) {
            common[NAMES.iter().position(|x| x == n).unwrap()] = *v;
        }
        let mut sun = Sun::default();
        let ramp = sun.view(&gpu, Daylight::of_show(&common));
        let mut values = vec![];
        for fl in &f.floats {
            if fl.name == "uResolution" {
                values.extend([w as f32, h as f32]);
            } else if let Some(p) = fl.name.strip_prefix("uP").and_then(|n| n.parse::<usize>().ok()).filter(|_| fl.comps == 4) {
                values.extend((0..4).map(|c| common[4 * p + c]));
            } else {
                values.push(common[NAMES.iter().position(|x| *x == fl.name).unwrap()]);
            }
        }
        let target = wo_render::target(&gpu, w, h);
        let view = target.create_view(&Default::default());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        pass.draw(&gpu, &mut enc, &view, &values, &[ramp]);
        gpu.queue.submit([enc.finish()]);
        let img = image::RgbaImage::from_raw(w, h, wo_render::read(&gpu, &target)).unwrap();
        img.save(out.join(format!("{}.png", name.replace([' ', ','], "_")))).unwrap();
        image::imageops::overlay(&mut sheet, &img, ((k as u32 % cols) * w) as i64, ((k as u32 / cols) * h) as i64);
        println!("{name}");
    }
    sheet.save(out.join("sheet.png")).unwrap();
}
