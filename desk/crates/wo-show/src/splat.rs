//! The splat room's say (v1: state/show/show_splat.dart's SplatSpec, on branch splat-room):
//! a Gaussian splat scan of a room (a 3DGS .ply on this computer) round the dancers, drawn by
//! the dancers' own camera, so the room follows every cut and sweep. The Desk keeps it in the
//! show document's pool (`pool.splat`) and sends it on the cue's macros while the scene is on;
//! the stage reads the scan (wo-render's splat.rs) and keeps the beat ([SplatBeat]).
//!
//! The beat changes the scan's own colours and places, never paints over them: a splat's
//! colour brightened, turned round the hue circle or pulled toward a tint by its own light; its
//! place pushed away from the camera, scattered, swollen or lifted. How much a splat is touched
//! goes by its distance from the camera ([SplatReach]): the near ones, the far ones, all alike,
//! or a ring running out from the camera on each hit.
//!
//! How the room and the dancers meet is [SplatBlend]: the room round them by depth (a splat in
//! front of a dancer lies over them, one behind is hidden only as much as the dancer is drawn
//! there, so a line drawing lets the room through), the dancers over the room, added, screened,
//! as ghosts, or as windows onto it. A ceiling over the dancers is left out when the camera is
//! above it ([SplatRoof]): the camera looking down sees the floor, not the roof.
use serde_json::{Map, Value, json};

/// The scene the room is.
pub const SCENE: &str = "splat-room";

macro_rules! named {
    ($(#[$m:meta])* $name:ident { $($v:ident = $s:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($v),* }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),*];
            pub fn name(self) -> &'static str {
                match self { $($name::$v => $s),* }
            }
            pub fn by_name(s: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|x| x.name() == s)
            }
            /// Its place in the list (the shader's numbering).
            pub fn index(self) -> u32 {
                self as u32
            }
        }
    };
}

named!(
    /// Which way the scan stands: the axis that is up in its file (COLMAP's, and most
    /// trainers', is y down).
    SplatUp { YDown = "yDown", YUp = "yUp", ZUp = "zUp", ZDown = "zDown" }
);
named!(
    /// What sets the beat off.
    SplatSource { Kick = "kick", Snare = "snare", Bass = "bass", Beat = "beat", Energy = "energy" }
);
named!(
    /// Which splats the beat touches, by their distance from the camera.
    SplatReach { Near = "near", Far = "far", Ring = "ring", All = "all" }
);
named!(
    /// What the beat does to a splat's colour.
    SplatColour { None = "none", Glow = "glow", Hue = "hue", Tint = "tint" }
);
named!(
    /// What the beat does to a splat's place.
    SplatMove { None = "none", Push = "push", Scatter = "scatter", Swell = "swell", Lift = "lift" }
);
named!(
    /// How the room and the dancers meet (wo-render splat.rs's composite, by index).
    SplatBlend { Depth = "depth", Over = "over", Add = "add", Screen = "screen", Ghost = "ghost", Window = "window" }
);
named!(
    /// When the room's ceiling is left out: when the camera is above it, always, never.
    SplatRoof { Auto = "auto", Always = "always", Never = "never" }
);

impl SplatBlend {
    pub fn label(self) -> &'static str {
        match self {
            SplatBlend::Depth => "In the room",
            SplatBlend::Over => "Over",
            SplatBlend::Add => "Add",
            SplatBlend::Screen => "Screen",
            SplatBlend::Ghost => "Ghost",
            SplatBlend::Window => "Window",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            SplatBlend::Depth => "The room round the dancers by depth: what is in front of them lies over them, what is behind shows through wherever their look leaves a gap",
            SplatBlend::Over => "The dancers over the whole room, nothing in front of them",
            SplatBlend::Add => "The dancers' light added onto the room",
            SplatBlend::Screen => "The dancers screened over the room: neither blows the other out",
            SplatBlend::Ghost => "The dancers half see-through in the room",
            SplatBlend::Window => "The room seen only through the dancers: they are windows onto it",
        }
    }
}

/// The splat room's say.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "Value", into = "Value")]
pub struct SplatSpec {
    /// The .ply on this computer, or empty for none.
    pub path: String,
    pub up: SplatUp,
    /// × the fit's own size (which makes the room's height, its middle 90%, 2.6 m).
    pub scale: f64,
    /// Turned round the dancers, degrees.
    pub turn: f64,
    /// Where the dancers stand in the room, metres from its middle; the floor raised or
    /// lowered under them.
    pub x: f64,
    pub y: f64,
    pub lift: f64,
    /// The dancers in the room, or the room alone (the camera dances on either way).
    pub dancers: bool,
    /// The faintest splat drawn (its opacity, 0..1): higher clears the haze.
    pub cut: f64,
    /// The scan's colours as they change with the angle (its harmonics); off, flat and quicker.
    pub shine: bool,
    pub source: SplatSource,
    pub reach: SplatReach,
    /// Where `near` fades out and `far` fades in, metres from the camera.
    pub near: f64,
    pub far: f64,
    /// The ring's speed (metres a beat) and its width (metres).
    pub speed: f64,
    pub width: f64,
    pub colour: SplatColour,
    /// How hard the beat changes the colours, 0..2.
    pub colour_amount: f64,
    #[allow(clippy::struct_field_names)]
    pub move_: SplatMove,
    /// How hard the beat moves the splats, 0..2.
    pub move_amount: f64,
    /// How long a hit lasts, in beats.
    pub decay: f64,
    /// How the room and the dancers meet, and how much of it (0: the dancers over the room).
    pub blend: SplatBlend,
    pub blend_amount: f64,
    /// How soft the edge where a dancer meets the room is, metres of depth.
    pub soft: f64,
    /// The ceiling: when it is left out, and from how high (metres over the dancers' floor).
    pub roof: SplatRoof,
    pub roof_height: f64,
    /// The room's light and colour, × (1 as scanned).
    pub bright: f64,
    pub saturation: f64,
}

impl Default for SplatSpec {
    fn default() -> Self {
        SplatSpec {
            path: String::new(),
            up: SplatUp::YDown,
            scale: 1.0,
            turn: 0.0,
            x: 0.0,
            y: 0.0,
            lift: 0.0,
            dancers: true,
            cut: 0.03,
            shine: true,
            source: SplatSource::Kick,
            reach: SplatReach::Ring,
            near: 1.0,
            far: 8.0,
            speed: 4.0,
            width: 0.8,
            colour: SplatColour::Glow,
            colour_amount: 0.8,
            move_: SplatMove::Push,
            move_amount: 0.3,
            decay: 0.5,
            blend: SplatBlend::Depth,
            blend_amount: 1.0,
            soft: 0.15,
            roof: SplatRoof::Auto,
            roof_height: 2.3,
            bright: 1.0,
            saturation: 1.0,
        }
    }
}

/// The knobs' reach, by their key in the document.
pub const RANGES: &[(&str, f64, f64)] = &[
    ("scale", 0.1, 5.0),
    ("turn", -180.0, 180.0),
    ("x", -10.0, 10.0),
    ("y", -10.0, 10.0),
    ("lift", -3.0, 3.0),
    ("cut", 0.0, 0.6),
    ("near", 0.0, 30.0),
    ("far", 0.5, 60.0),
    ("speed", 0.5, 20.0),
    ("width", 0.1, 5.0),
    ("colourAmount", 0.0, 2.0),
    ("moveAmount", 0.0, 2.0),
    ("decay", 0.05, 4.0),
    ("blendAmount", 0.0, 1.0),
    ("soft", 0.0, 1.0),
    ("roofHeight", 0.5, 8.0),
    ("bright", 0.2, 3.0),
    ("saturation", 0.0, 2.0),
];

/// What a .ply's header says of it: its splats, its harmonics' degree, whether it was trained
/// antialiased (mip); in words why not where it is no splat scan that can be read.
pub fn peek(path: &std::path::Path) -> Result<(usize, u32, bool), String> {
    use std::io::BufRead;
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open it: {e}"))?;
    let mut r = std::io::BufReader::new(f);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !line.starts_with("ply") {
        return Err("not a .ply".into());
    }
    let (mut n, mut in_vertex, mut binary, mut mip, mut rest) = (None, false, false, false, 0usize);
    let mut has = [false; 3];
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 || line.len() > 4096 {
            return Err("the header never ends".into());
        }
        let mut w = line.split_whitespace();
        match w.next() {
            Some("format") => binary = w.next() == Some("binary_little_endian"),
            Some("comment") => mip |= line.contains("SplatRenderMode") && line.contains("mip"),
            Some("element") => {
                in_vertex = w.next() == Some("vertex");
                if in_vertex {
                    n = w.next().and_then(|c| c.parse::<usize>().ok());
                }
            }
            Some("property") if in_vertex => {
                let name = w.nth(1).unwrap_or("");
                rest += usize::from(name.starts_with("f_rest_"));
                for (k, want) in ["opacity", "scale_0", "f_dc_0"].iter().enumerate() {
                    has[k] |= name == *want;
                }
            }
            Some("end_header") => break,
            _ => {}
        }
    }
    if !binary {
        return Err("only binary little-endian .ply files are read".into());
    }
    if !has.iter().all(|h| *h) {
        return Err("not a Gaussian splat (a point cloud?)".into());
    }
    let n = n.filter(|n| *n > 0).ok_or("no splats in it")?;
    let per = rest / 3;
    let degree = if per >= 15 { 3 } else if per >= 8 { 2 } else { u32::from(per >= 3) };
    Ok((n, degree, mip))
}

/// A knob's reach.
pub fn range(key: &str) -> (f64, f64) {
    RANGES.iter().find(|r| r.0 == key).map_or((0.0, 1.0), |r| (r.1, r.2))
}

impl SplatSpec {
    /// Whether there is a scan to draw.
    pub fn on(&self) -> bool {
        !self.path.is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "up": self.up.name(),
            "scale": self.scale,
            "turn": self.turn,
            "x": self.x,
            "y": self.y,
            "lift": self.lift,
            "dancers": self.dancers,
            "cut": self.cut,
            "shine": self.shine,
            "source": self.source.name(),
            "reach": self.reach.name(),
            "near": self.near,
            "far": self.far,
            "speed": self.speed,
            "width": self.width,
            "colour": self.colour.name(),
            "colourAmount": self.colour_amount,
            "move": self.move_.name(),
            "moveAmount": self.move_amount,
            "decay": self.decay,
            "blend": self.blend.name(),
            "blendAmount": self.blend_amount,
            "soft": self.soft,
            "roof": self.roof.name(),
            "roofHeight": self.roof_height,
            "bright": self.bright,
            "saturation": self.saturation,
        })
    }

    /// Read as v1 reads it: what is missing or not understood is the standard's, a knob clamped
    /// to its reach.
    pub fn from_json(j: &Value) -> SplatSpec {
        let s = SplatSpec::default();
        let Some(j) = j.as_object() else { return s };
        let k = |key: &str, rest: f64| {
            let (lo, hi) = range(key);
            j.get(key).and_then(Value::as_f64).map_or(rest, |v| v.clamp(lo, hi))
        };
        let one = |key: &str| j.get(key).and_then(Value::as_str).unwrap_or("");
        let b = |j: &Map<String, Value>, key: &str, rest: bool| j.get(key).and_then(Value::as_bool).unwrap_or(rest);
        SplatSpec {
            path: j.get("path").and_then(Value::as_str).map_or(s.path.clone(), str::to_owned),
            up: SplatUp::by_name(one("up")).unwrap_or(s.up),
            scale: k("scale", s.scale),
            turn: k("turn", s.turn),
            x: k("x", s.x),
            y: k("y", s.y),
            lift: k("lift", s.lift),
            dancers: b(j, "dancers", s.dancers),
            cut: k("cut", s.cut),
            shine: b(j, "shine", s.shine),
            source: SplatSource::by_name(one("source")).unwrap_or(s.source),
            reach: SplatReach::by_name(one("reach")).unwrap_or(s.reach),
            near: k("near", s.near),
            far: k("far", s.far),
            speed: k("speed", s.speed),
            width: k("width", s.width),
            colour: SplatColour::by_name(one("colour")).unwrap_or(s.colour),
            colour_amount: k("colourAmount", s.colour_amount),
            move_: SplatMove::by_name(one("move")).unwrap_or(s.move_),
            move_amount: k("moveAmount", s.move_amount),
            decay: k("decay", s.decay),
            blend: SplatBlend::by_name(one("blend")).unwrap_or(s.blend),
            blend_amount: k("blendAmount", s.blend_amount),
            soft: k("soft", s.soft),
            roof: SplatRoof::by_name(one("roof")).unwrap_or(s.roof),
            roof_height: k("roofHeight", s.roof_height),
            bright: k("bright", s.bright),
            saturation: k("saturation", s.saturation),
        }
    }
}

impl From<Value> for SplatSpec {
    fn from(v: Value) -> Self {
        SplatSpec::from_json(&v)
    }
}

impl From<SplatSpec> for Value {
    fn from(s: SplatSpec) -> Self {
        s.to_json()
    }
}

/// Where a scan lies, as the stage read it: for the fit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SplatFacts {
    pub count: usize,
    /// The harmonics' degree (0..3).
    pub degree: u32,
    /// Trained antialiased ("mip").
    pub mip: bool,
    /// x, y, z of the solid splats at 5%, 50% and 95%.
    pub p5: [f32; 3],
    pub p50: [f32; 3],
    pub p95: [f32; 3],
}

/// The room fitted round the dancers: the scan's point p stands at rot · (p · scale) + offset,
/// in the stage's metres (z up, the dancers on the floor at the origin). `rot` column-major.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplatFit {
    pub rot: [f32; 9],
    pub scale: f32,
    pub offset: [f32; 3],
}

impl SplatFit {
    /// The scan's up axis into z, then turned `spec.turn` round it.
    pub fn of(s: &SplatSpec, f: &SplatFacts) -> SplatFit {
        // columns: where the scan's x, y and z go
        let axes: [[f32; 3]; 3] = match s.up {
            SplatUp::YDown => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
            SplatUp::YUp => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            SplatUp::ZUp => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            SplatUp::ZDown => [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
        };
        let a = (s.turn as f32).to_radians();
        let (c, sn) = (a.cos(), a.sin());
        let mut rot = [0f32; 9];
        for (i, col) in axes.iter().enumerate() {
            rot[i * 3] = c * col[0] - sn * col[1];
            rot[i * 3 + 1] = sn * col[0] + c * col[1];
            rot[i * 3 + 2] = col[2];
        }
        let up_axis = if matches!(s.up, SplatUp::YDown | SplatUp::YUp) { 1 } else { 2 };
        let down = matches!(s.up, SplatUp::YDown | SplatUp::ZDown);
        let height = (f.p95[up_axis] - f.p5[up_axis]).abs();
        let scale = (if height > 1e-6 { 2.6 / height } else { 1.0 }) * s.scale as f32;
        // the anchor: the middle of the room across, its floor (the low 5% of the solid
        // splats) under it
        let mut anchor = f.p50;
        anchor[up_axis] = if down { f.p95[up_axis] } else { f.p5[up_axis] };
        let mut offset = [0f32; 3];
        for (r, o) in offset.iter_mut().enumerate() {
            *o = -(rot[r] * anchor[0] + rot[3 + r] * anchor[1] + rot[6 + r] * anchor[2]) * scale;
        }
        // the dancers stand at x, y in the room: the room moves the other way
        offset[0] -= s.x as f32;
        offset[1] -= s.y as f32;
        offset[2] -= s.lift as f32;
        SplatFit { rot, scale, offset }
    }
}

/// What the stage draws of the room this frame (wo-render splat.rs's uniforms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplatDraw {
    pub fit: SplatFit,
    pub cut: f32,
    /// The harmonics' degree to use (0: flat).
    pub degree: u32,
    pub reach: u32,
    pub near: f32,
    pub far: f32,
    pub ring_r: f32,
    pub ring_w: f32,
    pub k_colour: f32,
    pub k_move: f32,
    pub colour_mode: u32,
    pub move_mode: u32,
    pub tint: [f32; 3],
    pub time: f32,
    /// Splats above this height (stage metres) left out; f32::MAX: none.
    pub roof: f32,
    pub bright: f32,
    pub saturation: f32,
    /// The composite's: how the room meets the dancers, how much, the soft edge (metres).
    pub blend: SplatBlend,
    pub blend_amount: f32,
    pub soft: f32,
    pub dancers: bool,
}

/// The beat on the room (v1's SplatStage): what sets it off, a hit held for `decay` beats, and
/// the ring — born on each hit at `near` metres and running out at `speed` metres a beat.
#[derive(Clone, Debug)]
pub struct SplatBeat {
    env: f64,
    ring_age: f64,
    src_was: f64,
    beat_was: Option<i64>,
}

impl Default for SplatBeat {
    fn default() -> Self {
        SplatBeat { env: 0.0, ring_age: 99.0, src_was: 0.0, beat_was: None }
    }
}

/// The hit, 0..1, from the source in `st`.
pub fn source_of(s: &SplatSpec, st: &crate::state::ShowState, beats: f64) -> f64 {
    let m = st.master();
    match s.source {
        SplatSource::Kick => st.num("dyn.hit.kick").clamp(0.0, 1.0),
        SplatSource::Snare => st.num("dyn.hit.snare").clamp(0.0, 1.0),
        SplatSource::Bass => st.num("dyn.band.low").clamp(0.0, 1.0),
        SplatSource::Beat => {
            if m.playing {
                (-(beats - beats.floor()) * 6.0).exp()
            } else {
                0.0
            }
        }
        SplatSource::Energy => st.num("dyn.energy").clamp(0.0, 1.0),
    }
}

impl SplatBeat {
    /// The frame's draw for `s` (fitted by `facts`), `dt` seconds on, at `beats` of the record;
    /// `eye_z` the camera's height (the roof's rule), `tint` the colour a tint pulls toward.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, s: &SplatSpec, facts: &SplatFacts, st: &crate::state::ShowState, dt: f64, beats: f64, eye_z: f32, tint: [f32; 3], time: f64) -> SplatDraw {
        let m = st.master();
        let bpm = m.bpm.filter(|b| *b > 1.0).unwrap_or(120.0).clamp(40.0, 220.0);
        let beat_sec = 60.0 / bpm;
        let src = source_of(s, st, beats);
        // the hit: up at once, down over its decay
        let fall = (-dt / (s.decay * beat_sec).max(0.02)).exp();
        self.env = src.max(self.env * fall);
        // the ring: a new one on each hit (the source up past a half from under a third, or each
        // beat where the beat is the source)
        let bi = beats.floor() as i64;
        let hit = if s.source == SplatSource::Beat { m.playing && self.beat_was.is_some_and(|b| b != bi) } else { src > 0.5 && self.src_was < 0.35 };
        self.beat_was = Some(bi);
        if !(0.35..=0.5).contains(&src) {
            self.src_was = src;
        }
        self.ring_age = if hit { 0.0 } else { self.ring_age + dt / beat_sec };
        let ring_fade = (-self.ring_age / (s.decay * 2.0).max(0.05)).exp();
        let k = if s.reach == SplatReach::Ring { ring_fade } else { self.env };
        let move_scale = match s.move_ {
            SplatMove::Push => 0.3,
            SplatMove::Scatter => 0.06,
            SplatMove::Swell => 0.5,
            SplatMove::Lift => 0.25,
            SplatMove::None => 0.0,
        };
        let (near, far) = (s.near.min(s.far - 0.1), s.far.max(s.near + 0.1));
        let roof_h = s.roof_height as f32;
        let roof = match s.roof {
            SplatRoof::Always => roof_h,
            SplatRoof::Never => f32::MAX,
            // the camera above the ceiling (a shot from high up): the ceiling out
            SplatRoof::Auto if eye_z > roof_h - 0.2 => roof_h,
            SplatRoof::Auto => f32::MAX,
        };
        SplatDraw {
            fit: SplatFit::of(s, facts),
            cut: s.cut as f32,
            degree: if s.shine { facts.degree } else { 0 },
            reach: s.reach.index(),
            near: near as f32,
            far: far as f32,
            ring_r: (s.near + self.ring_age * s.speed) as f32,
            ring_w: s.width as f32,
            k_colour: if s.colour == SplatColour::None { 0.0 } else { (s.colour_amount * k) as f32 },
            k_move: if s.move_ == SplatMove::None { 0.0 } else { (s.move_amount * move_scale * k) as f32 },
            colour_mode: s.colour.index(),
            move_mode: s.move_.index(),
            tint,
            time: (time % 10_000.0) as f32,
            roof,
            bright: s.bright as f32,
            saturation: s.saturation as f32,
            blend: s.blend,
            blend_amount: s.blend_amount as f32,
            soft: s.soft as f32,
            dancers: s.dancers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes_and_clamps() {
        let s = SplatSpec { path: "/a/room.ply".into(), blend: SplatBlend::Ghost, roof: SplatRoof::Always, roof_height: 3.0, move_: SplatMove::Lift, ..Default::default() };
        assert_eq!(SplatSpec::from_json(&s.to_json()), s);
        let c = SplatSpec::from_json(&json!({"scale": 99, "blend": "nope", "move": "swell"}));
        assert_eq!(c.scale, 5.0);
        assert_eq!(c.blend, SplatBlend::Depth);
        assert_eq!(c.move_, SplatMove::Swell);
        assert_eq!(SplatSpec::from_json(&Value::Null), SplatSpec::default());
        assert!(!SplatSpec::default().on());
    }

    #[test]
    fn the_fit_stands_the_floor_at_the_dancers_feet() {
        // a y-down scan 5 units tall, floor at y = 4 (down), middle at (1, 2, 3)
        let f = SplatFacts { count: 10, degree: 3, mip: false, p5: [0.0, -1.0, 0.0], p50: [1.0, 2.0, 3.0], p95: [2.0, 4.0, 6.0] };
        let fit = SplatFit::of(&SplatSpec::default(), &f);
        let at = |p: [f32; 3]| [0, 1, 2].map(|r| fit.rot[r] * p[0] * fit.scale + fit.rot[3 + r] * p[1] * fit.scale + fit.rot[6 + r] * p[2] * fit.scale + fit.offset[r]);
        let floor = at([1.0, 4.0, 3.0]);
        assert!(floor.iter().all(|v| v.abs() < 1e-4), "{floor:?}");
        let top = at([1.0, -1.0, 3.0]);
        assert!((top[2] - 2.6).abs() < 1e-4, "the room 2.6 m tall, up: {top:?}");
    }

    #[test]
    fn the_ceiling_goes_when_the_camera_is_above_it() {
        let f = SplatFacts { count: 10, degree: 3, ..Default::default() };
        let st = crate::state::ShowState::default();
        let mut b = SplatBeat::default();
        let s = SplatSpec { path: "x".into(), ..Default::default() };
        assert_eq!(b.frame(&s, &f, &st, 0.016, 0.0, 1.6, [1.0; 3], 0.0).roof, f32::MAX);
        assert_eq!(b.frame(&s, &f, &st, 0.016, 0.0, 6.0, [1.0; 3], 0.0).roof, 2.3);
        let never = SplatSpec { roof: SplatRoof::Never, ..s.clone() };
        assert_eq!(b.frame(&never, &f, &st, 0.016, 0.0, 6.0, [1.0; 3], 0.0).roof, f32::MAX);
        assert_eq!(b.frame(&s, &f, &st, 0.016, 0.0, 6.0, [1.0; 3], 0.0).degree, 3);
    }
}
