//! The Sun's say (the scenes `sun` and `sun-day`, and the backgrounds `field.sun` and
//! `field.sun-day`): the hands' own light for Lumen's Dithered Sun, kept in the show document's
//! pool (`pool.sun`, one for the night and one for the day) and sent on the cue's macros.
//!
//!   day       0 the night picture .. 1 the day picture;
//!   music     how much the music moves it (the rings, the breath, the colours: 0.5 as Lumen);
//!   tint      the record's colour in the mid rings;
//!   cell      bigger dither cells;
//!   bright    its light, × (1 as Lumen draws it);
//!   saturation  its colour, × (1 as Lumen draws it);
//!   background  how much of it shows as the background under another scene;
//!   locked    the colours held as set: no golden hour in a build, no blue hour or greying in a
//!             quiet stretch, no slow wander of the hue, no record's colour — the music still
//!             moves the rings.
use serde_json::{Value, json};

/// One Sun's light (the night's, or the day's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunLook {
    pub day: f64,
    pub music: f64,
    pub tint: f64,
    pub cell: f64,
    pub bright: f64,
    pub saturation: f64,
    pub background: f64,
    pub locked: bool,
}

impl SunLook {
    pub const NIGHT: SunLook = SunLook { day: 0.0, music: 0.5, tint: 0.0, cell: 0.0, bright: 1.0, saturation: 1.0, background: 0.6, locked: false };
    pub const DAY: SunLook = SunLook { day: 1.0, music: 0.5, tint: 0.0, cell: 0.0, bright: 1.0, saturation: 1.0, background: 0.55, locked: false };

    /// The knobs' reach, by key.
    pub const RANGES: &'static [(&'static str, f64, f64)] =
        &[("day", 0.0, 1.0), ("music", 0.0, 1.0), ("tint", 0.0, 1.0), ("cell", 0.0, 1.0), ("bright", 0.3, 2.5), ("saturation", 0.0, 2.5), ("background", 0.0, 1.0)];

    pub fn range(key: &str) -> (f64, f64) {
        Self::RANGES.iter().find(|r| r.0 == key).map_or((0.0, 1.0), |r| (r.1, r.2))
    }

    /// The standard for the scene `id` (`sun` or `sun-day`).
    pub fn standard(day: bool) -> SunLook {
        if day { Self::DAY } else { Self::NIGHT }
    }

    /// sun.frag's uM1..uM4.
    pub fn knobs(&self) -> [f32; 4] {
        [self.day, self.music, if self.locked { 0.0 } else { self.tint }, self.cell].map(|v| v as f32)
    }

    /// sun.frag's uLook: the light and the colour × (as offsets from 1, so a stage that sends
    /// none draws as before), the lock.
    pub fn look(&self) -> [f32; 4] {
        [(self.bright - 1.0) as f32, (self.saturation - 1.0) as f32, if self.locked { 1.0 } else { 0.0 }, 0.0]
    }

    fn to_json(self) -> Value {
        json!({"day": self.day, "music": self.music, "tint": self.tint, "cell": self.cell, "bright": self.bright, "saturation": self.saturation, "background": self.background, "locked": self.locked})
    }

    fn from_json(j: Option<&Value>, rest: SunLook) -> SunLook {
        let Some(j) = j.and_then(Value::as_object) else { return rest };
        let k = |key: &str, or: f64| {
            let (lo, hi) = Self::range(key);
            j.get(key).and_then(Value::as_f64).map_or(or, |v| v.clamp(lo, hi))
        };
        SunLook {
            day: k("day", rest.day),
            music: k("music", rest.music),
            tint: k("tint", rest.tint),
            cell: k("cell", rest.cell),
            bright: k("bright", rest.bright),
            saturation: k("saturation", rest.saturation),
            background: k("background", rest.background),
            locked: j.get("locked").and_then(Value::as_bool).unwrap_or(rest.locked),
        }
    }
}

/// Both Suns.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "Value", into = "Value")]
pub struct SunSpec {
    pub night: SunLook,
    pub day: SunLook,
}

impl Default for SunSpec {
    fn default() -> Self {
        SunSpec { night: SunLook::NIGHT, day: SunLook::DAY }
    }
}

impl SunSpec {
    /// The look for a scene or a field by its id (`sun`, `sun-day`), else None.
    pub fn of(&self, id: &str) -> Option<&SunLook> {
        match id {
            "sun" => Some(&self.night),
            "sun-day" => Some(&self.day),
            _ => None,
        }
    }

    pub fn of_mut(&mut self, id: &str) -> Option<&mut SunLook> {
        match id {
            "sun" => Some(&mut self.night),
            "sun-day" => Some(&mut self.day),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"night": self.night.to_json(), "day": self.day.to_json()})
    }

    pub fn from_json(j: &Value) -> SunSpec {
        SunSpec { night: SunLook::from_json(j.get("night"), SunLook::NIGHT), day: SunLook::from_json(j.get("day"), SunLook::DAY) }
    }
}

impl From<Value> for SunSpec {
    fn from(v: Value) -> Self {
        SunSpec::from_json(&v)
    }
}

impl From<SunSpec> for Value {
    fn from(s: SunSpec) -> Self {
        s.to_json()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let mut s = SunSpec::default();
        s.day.locked = true;
        s.night.saturation = 9.0;
        let back = SunSpec::from_json(&s.to_json());
        assert!(back.day.locked);
        assert_eq!(back.night.saturation, 2.5, "clamped");
        assert_eq!(SunSpec::from_json(&Value::Null), SunSpec::default());
        assert_eq!(s.of("sun-day").unwrap().knobs()[2], 0.0, "locked: no record's colour");
    }
}
