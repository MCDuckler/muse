//! Record covers as PNG files in the cache, for GPUI's `img(path)` (as Lumen Files does its
//! thumbnails). The Desk fetches a cover from the house on first ask; until then there is
//! none and the caller draws the cover's colour.
use std::{collections::HashMap, path::PathBuf};

use wo_deskcore::{Desk, Record};

#[derive(Default)]
pub struct Covers {
    /// Covers written, by record.
    files: HashMap<i64, PathBuf>,
    /// Being written on a thread of their own (a PNG takes milliseconds: never in a frame).
    writing: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<i64>>>,
    /// Pictures by address (found elsewhere), fetched: the file, or None while fetching or
    /// when it could not be had.
    urls: std::sync::Arc<std::sync::Mutex<HashMap<String, Option<PathBuf>>>>,
    /// Full-size covers for the stage, by record: None while fetching or when there is none.
    big: std::sync::Arc<std::sync::Mutex<HashMap<i64, Option<std::sync::Arc<Big>>>>>,
}

/// A cover at the stage's size: a square PNG (for `img`) and its pixels (for the record's
/// label, the shelf's reflection, the room's wash).
pub struct Big {
    pub path: PathBuf,
    pub side: u32,
    pub rgba: Vec<u8>,
}

/// The stage's covers' side, px.
const BIG: u32 = 720;

fn dir() -> Option<PathBuf> {
    let d = wo_house::folders::cache()?.join("wetowl").join("covers");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

impl Covers {
    pub fn get(&mut self, desk: &mut Desk, rec: &Record) -> Option<PathBuf> {
        if let Some(p) = self.files.get(&rec.id) {
            return Some(p.clone());
        }
        if !rec.cover {
            return None;
        }
        // one found elsewhere: its cover from there (the house may have its number already,
        // and no picture yet)
        if let Some(u) = &rec.tags.cover_url {
            return self.url(desk, u);
        }
        let path = dir()?.join(format!("{}{}.png", if rec.id < 0 { "n" } else { "" }, rec.id.unsigned_abs()));
        if path.exists() {
            self.files.insert(rec.id, path.clone());
            return Some(path);
        }
        if self.writing.lock().unwrap_or_else(|e| e.into_inner()).contains(&rec.id) {
            return None;
        }
        // the Desk has it decoded (or fetches it: asked again next frame)
        let c = desk.cover(rec)?;
        self.writing.lock().unwrap_or_else(|e| e.into_inner()).insert(rec.id);
        let (writing, id) = (self.writing.clone(), rec.id);
        std::thread::spawn(move || {
            if let Some(img) = image::RgbaImage::from_raw(c.side, c.side, c.rgba.clone()) {
                // whole or not at all: img() must never read half a file
                let part = path.with_extension("part");
                if img.save_with_format(&part, image::ImageFormat::Png).is_ok() && std::fs::rename(&part, &path).is_ok() {
                    // written: the next frame finds it (one that failed is not tried again)
                    writing.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                    crate::wake::Wake.repaint();
                }
            }
        });
        None
    }
}

impl Covers {
    /// A picture by its address (a found song's cover, an album's): fetched on a thread of
    /// its own once, then the file. GPUI reads PNG, JPEG, WebP and GIF as they are.
    pub fn url(&mut self, desk: &Desk, url: &str) -> Option<PathBuf> {
        let mut urls = self.urls.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = urls.get(url) {
            return p.clone();
        }
        let name = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            url.hash(&mut h);
            format!("u{:016x}", h.finish())
        };
        let path = dir()?.join(name);
        if path.exists() {
            urls.insert(url.to_owned(), Some(path.clone()));
            return Some(path);
        }
        // asked once: one that fails is not asked again
        urls.insert(url.to_owned(), None);
        let house = desk.house_client()?;
        let (url, all) = (url.to_owned(), self.urls.clone());
        std::thread::spawn(move || {
            let Ok(bytes) = house.picture(&url) else { return };
            let part = path.with_extension("part");
            if std::fs::write(&part, &bytes).is_ok() && std::fs::rename(&part, &path).is_ok() {
                all.lock().unwrap_or_else(|e| e.into_inner()).insert(url, Some(path));
                crate::wake::Wake.repaint();
            }
        });
        None
    }
}

impl Covers {
    /// A house record's cover at full size (the house's large one, made square, at most
    /// [BIG] px): fetched and kept once on a thread of its own; meanwhile None.
    pub fn big(&mut self, desk: &Desk, rec: &Record) -> Option<std::sync::Arc<Big>> {
        let mut all = self.big.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = all.get(&rec.id) {
            return b.clone();
        }
        all.insert(rec.id, None);
        let at = match (&rec.audio, &rec.tags.cover_url) {
            (_, Some(u)) => Some(u.clone()),
            (wo_deskcore::Audio::House { .. } | wo_deskcore::Audio::Away { .. }, _) if rec.id > 0 => None,
            _ => return None,
        };
        if !rec.cover {
            return None;
        }
        let id = rec.id;
        let path = dir()?.join(if id > 0 { format!("lg{id}.png") } else { format!("lgn{}.png", id.unsigned_abs()) });
        let house = desk.house_client();
        let (all, key) = (self.big.clone(), rec.id);
        std::thread::spawn(move || {
            let made = (|| -> Option<Big> {
                if let Ok(img) = image::open(&path) {
                    let img = img.to_rgba8();
                    return Some(Big { side: img.width(), rgba: img.into_raw(), path });
                }
                let bytes = match at {
                    Some(u) => house?.picture(&u).ok()?,
                    None => house?.cover(id).ok()?,
                };
                let img = image::load_from_memory(&bytes).ok()?;
                let (w, h) = (img.width(), img.height());
                let s = w.min(h);
                let mut sq = img.crop_imm((w - s) / 2, (h - s) / 2, s, s);
                if s > BIG {
                    sq = sq.resize_exact(BIG, BIG, image::imageops::FilterType::CatmullRom);
                }
                let sq = sq.to_rgba8();
                let part = path.with_extension("part");
                sq.save_with_format(&part, image::ImageFormat::Png).ok()?;
                std::fs::rename(&part, &path).ok()?;
                Some(Big { side: sq.width(), rgba: sq.into_raw(), path })
            })();
            if let Some(b) = made {
                all.lock().unwrap_or_else(|e| e.into_inner()).insert(key, Some(std::sync::Arc::new(b)));
                crate::wake::Wake.repaint();
            }
        });
        None
    }

    /// Whether `id`'s full-size cover is here.
    pub fn has_big(&self, id: i64) -> bool {
        self.big.lock().unwrap_or_else(|e| e.into_inner()).get(&id).is_some_and(|b| b.is_some())
    }

    /// Let the stage's big covers go but those of `keep` (they are a few MB each).
    pub fn keep_big(&mut self, keep: &[i64]) {
        let mut all = self.big.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() > 16 {
            all.retain(|id, b| keep.contains(id) || b.is_none());
        }
    }
}
