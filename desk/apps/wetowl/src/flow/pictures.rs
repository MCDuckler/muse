//! The flow's pictures by key (a record's id, an album's name): its face on the GPU, its
//! reflection, and its stack warps (made a few a frame, at the flow's size). Let go of when
//! they leave the flow.
use std::{collections::HashMap, sync::Arc};

use gpui::RenderImage;
use image::RgbaImage;

use super::geometry::{Flow, Pose};
use super::warp::{self, Warped};

/// Pixels kept for warping (a stack cover is never shown big).
const WARP_SRC: u32 = 384;

pub struct Entry {
    /// How good the source was (bigger wins).
    pub quality: u8,
    pub face: Arc<RenderImage>,
    pub refl: Arc<RenderImage>,
    src: RgbaImage,
    /// The two stacks' warps (left, right) and the flow side and scale they were made for.
    warps: [Option<Warped>; 2],
    made_for: (u32, u32),
}

#[derive(Default)]
pub struct Pictures {
    all: HashMap<u64, Entry>,
    /// Pictures let go of, for the GPU to forget.
    pub spent: Vec<Arc<RenderImage>>,
    /// Warps made this frame (kept to a few).
    budget: u32,
}

fn bgra(mut img: RgbaImage) -> RgbaImage {
    for p in img.as_mut().chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    img
}

fn gpu(img: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}

pub fn key_of(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish() | 1 << 63
}

impl Pictures {
    pub fn get(&self, key: u64) -> Option<&Entry> {
        self.all.get(&key)
    }

    pub fn quality(&self, key: u64) -> u8 {
        self.all.get(&key).map(|e| e.quality).unwrap_or(0)
    }

    /// `key`'s picture from straight RGBA pixels (square), if better than the one there is.
    pub fn put(&mut self, key: u64, quality: u8, side: u32, rgba: &[u8]) {
        if self.quality(key) >= quality {
            return;
        }
        let Some(img) = RgbaImage::from_raw(side, side, rgba.to_vec()) else { return };
        self.put_image(key, quality, img);
    }

    fn put_image(&mut self, key: u64, quality: u8, img: RgbaImage) {
        let src = if img.width() > WARP_SRC { image::imageops::resize(&img, WARP_SRC, WARP_SRC, image::imageops::FilterType::Triangle) } else { img.clone() };
        let refl = gpu(warp::reflection(&img));
        let face = gpu(bgra(img));
        let e = Entry { quality, face, refl, src, warps: [None, None], made_for: (0, 0) };
        if let Some(old) = self.all.insert(key, e) {
            self.let_go(old);
        }
    }

    /// Once a frame: let go of what is not `near`.
    pub fn frame(&mut self, near: &[u64]) {
        self.budget = 0;
        if self.all.len() > 64 {
            let gone: Vec<u64> = self.all.keys().copied().filter(|k| !near.contains(k)).collect();
            for k in gone {
                if let Some(e) = self.all.remove(&k) {
                    self.let_go(e);
                }
            }
        }
    }

    fn let_go(&mut self, e: Entry) {
        self.spent.push(e.face);
        self.spent.push(e.refl);
        for w in e.warps.into_iter().flatten() {
            self.spent.push(w.img);
        }
    }

    /// `key`'s stack warp for `pose` (right stack or left), made now if the frame has room.
    pub fn warp(&mut self, key: u64, flow: &Flow, pose: &Pose, scale: f32) -> Option<&Warped> {
        let made_for = ((flow.side * 4.0).round() as u32, (scale * 100.0) as u32);
        let side = usize::from(pose.turn > 0.0);
        let budget = &mut self.budget;
        let spent = &mut self.spent;
        let e = self.all.get_mut(&key)?;
        if e.made_for != made_for {
            for w in e.warps.iter_mut() {
                if let Some(w) = w.take() {
                    spent.push(w.img);
                }
            }
            e.made_for = made_for;
        }
        if e.warps[side].is_none() {
            if *budget >= 3 {
                return None;
            }
            *budget += 1;
            e.warps[side] = warp::warped(flow, pose, &e.src, scale);
        }
        e.warps[side].as_ref()
    }

    /// Whether warps are still to make (another frame is wanted).
    pub fn behind(&self) -> bool {
        self.budget >= 3
    }
}
