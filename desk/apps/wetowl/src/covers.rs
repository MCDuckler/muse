//! Record covers as PNG files in the cache, for GPUI's `img(path)` (as Lumen Files does its
//! thumbnails). The Desk fetches a cover from the house on first ask; until then there is
//! none and the caller draws the cover's colour.
use std::{collections::HashMap, path::PathBuf};

use wo_deskcore::{Desk, Record};

#[derive(Default)]
pub struct Covers {
    /// Some(path) written; None asked and not there yet (asked again later).
    files: HashMap<i64, PathBuf>,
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
        if !path.exists() {
            let c = desk.cover(rec)?;
            let img = image::RgbaImage::from_raw(c.side, c.side, c.rgba.clone())?;
            img.save(&path).ok()?;
        }
        self.files.insert(rec.id, path.clone());
        Some(path)
    }
}
