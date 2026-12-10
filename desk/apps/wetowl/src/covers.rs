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
}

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
