//! The app's own settings (not the Desk's): the booth's look. In the config folder's
//! wetowl-desk/app.json, beside the Desk's desk.json.
use std::path::PathBuf;

fn file() -> Option<PathBuf> {
    wo_house::folders::config().map(|d| d.join("wetowl-desk").join("app.json"))
}

fn read() -> serde_json::Value {
    file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!({}))
}

/// rekordbox's look (true) or Lumen's.
pub fn rekordbox_look() -> bool {
    read().get("look").and_then(|v| v.as_str()) == Some("rekordbox")
}

pub fn set_look(rekordbox: bool) {
    let Some(f) = file() else { return };
    let mut v = read();
    v["look"] = serde_json::json!(if rekordbox { "rekordbox" } else { "lumen" });
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = f.with_extension("json.new");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(&v).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, f);
    }
}

/// A word kept in app.json under `key` (the albums' view...).
pub fn word(key: &str) -> Option<String> {
    read().get(key).and_then(|v| v.as_str()).map(str::to_owned)
}

pub fn set_word(key: &str, value: &str) {
    set_value(key, serde_json::json!(value));
}

/// Anything else kept in app.json under `key`.
pub fn value(key: &str) -> Option<serde_json::Value> {
    read().get(key).cloned()
}

pub fn set_value(key: &str, value: serde_json::Value) {
    let Some(f) = file() else { return };
    let mut v = read();
    v[key] = value;
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = f.with_extension("json.new");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(&v).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, f);
    }
}
