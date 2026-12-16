//! The splat room (v1: app/native/stage/src/splat.h, on branch splat-room): a Gaussian splat
//! scan of a room — a 3DGS .ply (the INRIA layout: x y z, rot_0..3, scale_0..2, opacity,
//! f_dc_0..2, f_rest_*) read off disk on a thread of its own — drawn round the dancers by
//! their own camera (dance.rs's), every splat sorted back to front each frame.
//!
//! Each splat is drawn once into two pictures by the dancers' depth where it lands: the share
//! of it in front of a dancer into `front`, the share behind into `back` (a soft edge `soft`
//! metres deep between the two, so the line round a dancer is never a hard, misplaced cut).
//! The composite then lays the dancers' picture — as their look drew it, lines, dots or whole
//! bodies, its alpha the coverage — between the two, the way the hands chose (SplatBlend):
//! wherever a look leaves gaps in a dancer, the room behind shows through.
//!
//! The beat changes the scan's own colours and places (wo_show::splat::SplatBeat says how
//! much this frame); splats above the roof's height are left out (a camera high over the room
//! sees the floor, not the ceiling).
use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};

use wgpu::util::DeviceExt;
use wo_show::splat::{SplatBlend, SplatDraw, SplatFacts};

use crate::dance::CamU;
use crate::stage::{Own, Target, WORK};
use crate::{Arena, Gpu};

/// The most splats a scan may have.
pub const MAX_SPLATS: usize = 4_000_000;

/// A scan as read: per splat its centre and opacity, its covariance (six of eight floats),
/// its colour as spherical harmonics (half floats, two to a word, `words` a splat).
pub struct SplatData {
    pub facts: SplatFacts,
    pub center: Vec<[f32; 4]>,
    pub cov: Vec<[f32; 8]>,
    pub sh: Vec<u32>,
    pub words: u32,
}

fn half(f: f32) -> u16 {
    let x = f.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let mut e = ((x >> 23) & 0xff) as i32 - 127 + 15;
    let mut m = x & 0x7f_ffff;
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        m = (m | 0x80_0000) >> (1 - e);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    if e >= 31 {
        return sign | 0x7bff;
    }
    let mut hm = (m + 0x1000) >> 13;
    if hm & 0x400 != 0 {
        hm = 0;
        e += 1;
        if e >= 31 {
            return sign | 0x7bff;
        }
    }
    sign | ((e as u16) << 10) | hm as u16
}

/// A .ply's header: the splats' count, the harmonics' degree, whether it was trained
/// antialiased; the properties (name, bytes: negative for a double or a byte), and where its
/// body starts. An error in words.
#[allow(clippy::type_complexity)]
fn header(r: &mut impl BufRead) -> Result<(usize, u32, bool, Vec<(String, i32)>), String> {
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !line.starts_with("ply") {
        return Err("not a .ply".into());
    }
    let (mut n, mut in_vertex, mut binary_le, mut others, mut mip) = (None::<usize>, false, false, false, false);
    let mut props: Vec<(String, i32)> = vec![];
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("the header never ends".into());
        }
        let l = line.trim_end();
        let mut w = l.split_whitespace();
        match w.next() {
            Some("format") => binary_le = w.next() == Some("binary_little_endian"),
            Some("comment") => mip |= l.contains("SplatRenderMode") && l.contains("mip"),
            Some("element") => {
                let name = w.next().unwrap_or("");
                let count = w.next().and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
                in_vertex = name == "vertex";
                if in_vertex {
                    n = Some(count);
                } else if n.is_none() {
                    others = true;
                }
            }
            Some("property") if in_vertex => {
                let ty = w.next().unwrap_or("");
                let name = w.next().unwrap_or("").to_owned();
                let size = match ty {
                    "float" | "float32" => 4,
                    "double" | "float64" => -8,
                    "uchar" | "uint8" => -1,
                    _ => 0,
                };
                props.push((name, size));
            }
            Some("end_header") => break,
            _ => {}
        }
    }
    if !binary_le {
        return Err("only binary little-endian .ply files are read".into());
    }
    if others {
        return Err("a compressed .ply (export it uncompressed)".into());
    }
    let n = n.filter(|n| *n > 0).ok_or("no splats in it")?;
    let rest = (0..).take_while(|k| props.iter().any(|p| p.0 == format!("f_rest_{k}"))).count();
    let per = rest / 3;
    let degree = if per >= 15 {
        3
    } else if per >= 8 {
        2
    } else if per >= 3 {
        1
    } else {
        0
    };
    Ok((n, degree, mip, props))
}

/// Just the facts a .ply's header gives (its count, degree, mip), for a page to show.
pub fn peek(path: &Path) -> Result<(usize, u32, bool), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open it: {e}"))?;
    let (n, d, mip, _) = header(&mut BufReader::new(f))?;
    Ok((n, d, mip))
}

/// The .ply at `path`, read whole.
pub fn read(path: &Path) -> Result<SplatData, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open it: {e}"))?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    let (n, degree, mip, props) = header(&mut r)?;
    if n > MAX_SPLATS {
        return Err(format!("{n} splats: more than {MAX_SPLATS}"));
    }
    let idx = |name: &str| props.iter().position(|p| p.0 == name);
    let mut offs = vec![0usize; props.len()];
    let mut stride = 0usize;
    for (i, p) in props.iter().enumerate() {
        if p.1 == 0 {
            return Err(format!("a property of a type it cannot read: {}", p.0));
        }
        offs[i] = stride;
        stride += p.1.unsigned_abs() as usize;
    }
    let (Some(ix), Some(iy), Some(iz), Some(io), Some(is0), Some(ir0), Some(idc)) = (idx("x"), idx("y"), idx("z"), idx("opacity"), idx("scale_0"), idx("rot_0"), idx("f_dc_0")) else {
        return Err("not a Gaussian splat (no x/y/z, opacity, scale, rot, f_dc)".into());
    };
    if is0 + 3 > props.len() || ir0 + 4 > props.len() || idc + 3 > props.len() {
        return Err("its scale, rot or f_dc are not in order".into());
    }
    let rest = (0..).take_while(|k| props.iter().any(|p| p.0 == format!("f_rest_{k}"))).count();
    let per = rest / 3;
    let ir = idx("f_rest_0");
    let coeffs = ((degree + 1) * (degree + 1)) as usize;
    let words = (coeffs * 3).div_ceil(2) as u32;
    let get = |row: &[u8], i: usize| -> f32 {
        let q = &row[offs[i]..];
        match props[i].1 {
            4 => f32::from_le_bytes([q[0], q[1], q[2], q[3]]),
            -8 => f64::from_le_bytes(q[..8].try_into().unwrap()) as f32,
            _ => q[0] as f32 / 255.0,
        }
    };
    let mut center = Vec::with_capacity(n);
    let mut cov = Vec::with_capacity(n);
    let mut sh = vec![0u32; n * words as usize];
    let mut row = vec![0u8; stride];
    let mut halves = vec![0u16; coeffs * 3];
    for k in 0..n {
        r.read_exact(&mut row).map_err(|_| "the file ends early".to_string())?;
        let opacity = 1.0 / (1.0 + (-get(&row, io)).exp());
        center.push([get(&row, ix), get(&row, iy), get(&row, iz), opacity]);
        let s = [get(&row, is0).exp(), get(&row, is0 + 1).exp(), get(&row, is0 + 2).exp()];
        let (mut qw, mut qx, mut qy, mut qz) = (get(&row, ir0), get(&row, ir0 + 1), get(&row, ir0 + 2), get(&row, ir0 + 3));
        let ql = (qw * qw + qx * qx + qy * qy + qz * qz).sqrt();
        if ql > 1e-12 {
            (qw, qx, qy, qz) = (qw / ql, qx / ql, qy / ql, qz / ql);
        } else {
            (qw, qx, qy, qz) = (1.0, 0.0, 0.0, 0.0);
        }
        // R from the quaternion (w first), then Σ = R S Sᵀ Rᵀ
        let rm = [
            [1.0 - 2.0 * (qy * qy + qz * qz), 2.0 * (qx * qy - qw * qz), 2.0 * (qx * qz + qw * qy)],
            [2.0 * (qx * qy + qw * qz), 1.0 - 2.0 * (qx * qx + qz * qz), 2.0 * (qy * qz - qw * qx)],
            [2.0 * (qx * qz - qw * qy), 2.0 * (qy * qz + qw * qx), 1.0 - 2.0 * (qx * qx + qy * qy)],
        ];
        let s2 = [s[0] * s[0], s[1] * s[1], s[2] * s[2]];
        let sig = |a: usize, b: usize| rm[a][0] * rm[b][0] * s2[0] + rm[a][1] * rm[b][1] * s2[1] + rm[a][2] * rm[b][2] * s2[2];
        cov.push([sig(0, 0), sig(0, 1), sig(0, 2), sig(1, 1), sig(1, 2), sig(2, 2), 0.0, 0.0]);
        for ch in 0..3 {
            halves[ch] = half(get(&row, idc + ch));
        }
        for j in 1..coeffs {
            for ch in 0..3 {
                halves[j * 3 + ch] = match ir {
                    Some(ir) if j - 1 < per => half(get(&row, ir + ch * per + (j - 1))),
                    _ => 0,
                };
            }
        }
        let out = &mut sh[k * words as usize..(k + 1) * words as usize];
        for (w, pair) in out.iter_mut().zip(halves.chunks(2)) {
            *w = pair[0] as u32 | (pair.get(1).copied().unwrap_or(0) as u32) << 16;
        }
    }
    // where it lies, by the splats that are there (the faint haze left out where enough are
    // solid): 5%, 50%, 95% along each axis
    let mut keep: Vec<usize> = (0..n).filter(|&k| center[k][3] > 0.3).collect();
    if keep.len() < 1000 {
        keep = (0..n).collect();
    }
    let mut facts = SplatFacts { count: n, degree, mip, ..Default::default() };
    let mut axis = vec![0f32; keep.len()];
    for a in 0..3 {
        for (j, &k) in keep.iter().enumerate() {
            axis[j] = center[k][a];
        }
        for (q, out) in [0.05f32, 0.5, 0.95].iter().zip([&mut facts.p5, &mut facts.p50, &mut facts.p95]) {
            let at = ((q * (axis.len() - 1) as f32) as usize).min(axis.len() - 1);
            axis.select_nth_unstable_by(at, f32::total_cmp);
            out[a] = axis[at];
        }
    }
    Ok(SplatData { facts, center, cov, sh, words })
}

/// How far a scan has got.
#[derive(Clone, Debug, PartialEq)]
pub enum SplatState {
    None,
    Reading,
    Ready(SplatFacts),
    Failed(String),
}

#[derive(Default)]
struct Shared {
    generation: u64,
    pending: Option<SplatData>,
    state: Option<SplatState>,
}

struct OnGpu {
    center: wgpu::Buffer,
    cov: wgpu::Buffer,
    sh: wgpu::Buffer,
    words: u32,
    n: usize,
    /// The centres, kept for the sort.
    cpu: Vec<[f32; 4]>,
}

const SHADER: &str = r#"
struct U {
    view_proj: mat4x4<f32>,
    rot0: vec4<f32>, rot1: vec4<f32>, rot2: vec4<f32>,
    eye: vec4<f32>,      // xyz, the scan's scale
    right: vec4<f32>,    // xyz, focal x (pixels)
    up: vec4<f32>,       // xyz, focal y
    fwd: vec4<f32>,      // xyz, the haze cut
    offset: vec4<f32>,   // xyz, the roof's height
    viewport: vec4<f32>, // w, h, the depth's a and b (ndc z = a + b / view z)
    beat: vec4<f32>,     // near, far, ring radius, ring width
    k: vec4<f32>,        // colour, move, light ×, colour ×
    tint: vec4<f32>,     // rgb, time
    misc: vec4<f32>,     // soft edge (metres)
    modes: vec4<u32>,    // degree, reach, colour mode, move mode
    modes2: vec4<u32>,   // words a splat, mip
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> centers: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> covs: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> sh: array<u32>;
@group(0) @binding(4) var depth_t: texture_depth_2d;

struct VO {
    @builtin(position) pos: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) local: vec2<f32>,
    @location(2) @interpolate(flat) z: f32,
};

fn hash3(n0: u32) -> vec3<f32> {
    var n = (n0 << 13u) ^ n0;
    n = n * (n * n * 15731u + 789221u) + 1376312589u;
    let k = vec3<u32>(n, n * 16807u, n * 48271u) * n;
    return vec3<f32>(k & vec3<u32>(0x7fffffffu)) / f32(0x7fffffff) * 2.0 - 1.0;
}

fn off() -> VO {
    var o: VO;
    o.pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    o.colour = vec4<f32>(0.0);
    o.local = vec2<f32>(0.0);
    o.z = 0.0;
    return o;
}

// coefficient n's rgb of splat i
fn coef(i: u32, n: u32) -> vec3<f32> {
    let base = i * u.modes2.x;
    var c = vec3<f32>(0.0);
    for (var ch = 0u; ch < 3u; ch++) {
        let at = n * 3u + ch;
        let v = unpack2x16float(sh[base + at / 2u]);
        c[ch] = select(v.x, v.y, (at & 1u) == 1u);
    }
    return c;
}

@vertex fn vs(@builtin(vertex_index) vi: u32, @location(0) idx: u32) -> VO {
    let c = centers[idx];
    if (c.w < u.fwd.w) { return off(); }
    let rot = mat3x3<f32>(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
    let scale = u.eye.w;
    let base = rot * (c.xyz * scale) + u.offset.xyz;
    // the ceiling, where the camera is above it
    if (base.z > u.offset.w) { return off(); }
    var world = base;
    // how much the beat touches this one: by its distance from the camera
    let d = length(base - u.eye.xyz);
    var w = 1.0;
    let reach = u.modes.y;
    if (reach == 0u) { w = 1.0 - smoothstep(u.beat.x, u.beat.y, d); }
    else if (reach == 1u) { w = smoothstep(u.beat.x, u.beat.y, d); }
    else if (reach == 2u) { let x = (d - u.beat.z) / max(u.beat.w, 1e-3); w = exp(-x * x); }
    let kc = u.k.x * w;
    let km = u.k.y * w;
    var swell = 1.0;
    let mm = u.modes.w;
    if (mm == 1u) { world += normalize(base - u.eye.xyz) * km; }
    else if (mm == 2u) { world += hash3(idx) * km; }
    else if (mm == 3u) { swell = (1.0 + km) * (1.0 + km); }
    else if (mm == 4u) { world.z += km * (0.6 + 0.4 * hash3(idx * 7u + 3u).x); }

    let rel = world - u.eye.xyz;
    let t = vec3<f32>(dot(rel, u.right.xyz), dot(rel, u.up.xyz), dot(rel, u.fwd.xyz));
    if (t.z < 0.05) { return off(); }
    let c0 = covs[idx * 2u];
    let c1 = covs[idx * 2u + 1u];
    let S = mat3x3<f32>(vec3<f32>(c0.x, c0.y, c0.z), vec3<f32>(c0.y, c0.w, c1.x), vec3<f32>(c0.z, c1.x, c1.y));
    let M = rot * scale;
    let Sw = M * S * transpose(M) * swell;
    let W = transpose(mat3x3<f32>(u.right.xyz, u.up.xyz, u.fwd.xyz));
    let iz = 1.0 / t.z;
    let fx = u.right.w;
    let fy = u.up.w;
    let J = mat3x3<f32>(vec3<f32>(fx * iz, 0.0, 0.0), vec3<f32>(0.0, fy * iz, 0.0), vec3<f32>(-fx * t.x * iz * iz, -fy * t.y * iz * iz, 0.0));
    let T = J * W;
    let cv = T * Sw * transpose(T);
    var a = cv[0][0];
    let b = cv[0][1];
    var cc = cv[1][1];
    // the low pass every splat gets (a pixel's footprint); a scan trained with it keeps its
    // opacity by the share of the area it gained
    let det0 = a * cc - b * b;
    a += 0.3;
    cc += 0.3;
    let det1 = a * cc - b * b;
    let alpha = c.w * select(1.0, sqrt(max(det0, 0.0) / det1), u.modes2.y == 1u);
    if (alpha < 1.0 / 255.0) { return off(); }
    let mid = 0.5 * (a + cc);
    let rad = length(vec2<f32>(0.5 * (a - cc), b));
    let l1 = mid + rad;
    let l2 = max(mid - rad, 0.1);
    let dv = vec2<f32>(b, l1 - a);
    var v1 = vec2<f32>(1.0, 0.0);
    if (dot(dv, dv) >= 1e-12) { v1 = normalize(dv); }
    let major = min(sqrt(2.0 * l1), 1024.0) * v1;
    let minor = min(sqrt(2.0 * l2), 1024.0) * vec2<f32>(v1.y, -v1.x);

    // the colour as scanned: the harmonics seen from here (in the scan's own axes)
    let dir = transpose(rot) * normalize(base - u.eye.xyz);
    var col = 0.28209479177387814 * coef(idx, 0u);
    let deg = u.modes.x;
    if (deg > 0u) {
        let x = dir.x;
        let y = dir.y;
        let z = dir.z;
        col += 0.4886025119029199 * (-y * coef(idx, 1u) + z * coef(idx, 2u) - x * coef(idx, 3u));
        if (deg > 1u) {
            let xx = x * x;
            let yy = y * y;
            let zz = z * z;
            col += 1.0925484305920792 * x * y * coef(idx, 4u) - 1.0925484305920792 * y * z * coef(idx, 5u)
                + 0.31539156525252005 * (2.0 * zz - xx - yy) * coef(idx, 6u) - 1.0925484305920792 * x * z * coef(idx, 7u)
                + 0.5462742152960396 * (xx - yy) * coef(idx, 8u);
            if (deg > 2u) {
                col += -0.5900435899266435 * y * (3.0 * xx - yy) * coef(idx, 9u) + 2.890611442640554 * x * y * z * coef(idx, 10u)
                    - 0.4570457994644658 * y * (4.0 * zz - xx - yy) * coef(idx, 11u)
                    + 0.3731763325901154 * z * (2.0 * zz - 3.0 * xx - 3.0 * yy) * coef(idx, 12u)
                    - 0.4570457994644658 * x * (4.0 * zz - xx - yy) * coef(idx, 13u) + 1.445305721320277 * z * (xx - yy) * coef(idx, 14u)
                    - 0.5900435899266435 * x * (xx - 3.0 * yy) * coef(idx, 15u);
            }
        }
    }
    col = max(col + 0.5, vec3<f32>(0.0));

    // the beat on it: the scan's colour changed, never replaced
    let cm = u.modes.z;
    if (cm == 1u) {
        col *= 1.0 + 2.0 * kc;
    } else if (cm == 2u) {
        let th = kc * 3.14159265;
        let kk = vec3<f32>(0.57735);
        let cs = cos(th);
        let sn = sin(th);
        col = max(col * cs + cross(kk, col) * sn + kk * dot(kk, col) * (1.0 - cs), vec3<f32>(0.0));
    } else if (cm == 3u) {
        let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
        col = mix(col, lum * u.tint.rgb * 1.6, clamp(kc, 0.0, 1.0)) * (1.0 + 0.5 * max(kc - 1.0, 0.0));
    }
    // the hands' light and colour
    let l = dot(col, vec3<f32>(0.299, 0.587, 0.114));
    col = max(mix(vec3<f32>(l), col, u.k.w), vec3<f32>(0.0)) * u.k.z;

    let clip = u.view_proj * vec4<f32>(world, 1.0);
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u)) * 4.0 - 2.0;
    let ndc = clip.xy / clip.w + (corner.x * major + corner.y * minor) * 2.0 / u.viewport.xy;
    var o: VO;
    o.pos = vec4<f32>(ndc, 0.5, 1.0);
    o.colour = vec4<f32>(col, alpha);
    o.local = corner;
    o.z = t.z;
    return o;
}

struct FO { @location(0) front: vec4<f32>, @location(1) back: vec4<f32> };

@fragment fn fs(v: VO) -> FO {
    let A = -dot(v.local, v.local);
    if (A < -4.0) { discard; }
    let a = exp(A) * v.colour.a;
    if (a < 1.0 / 255.0) { discard; }
    // the dancer here, how far off (the far plane where there is none)
    let dims = vec2<i32>(textureDimensions(depth_t));
    let p = clamp(vec2<i32>(v.pos.xy), vec2<i32>(0), dims - 1);
    let dd = textureLoad(depth_t, p, 0);
    let zd = u.viewport.w / max(dd - u.viewport.z, 1e-6);
    let soft = max(u.misc.x, 0.002);
    let front = clamp((zd - v.z) / soft + 0.5, 0.0, 1.0);
    let c = vec4<f32>(v.colour.rgb * a, a);
    var o: FO;
    o.front = c * front;
    o.back = c * (1.0 - front);
    return o;
}
"#;

/// The room and the dancers put together (the dancers' picture `d`: colour over black, alpha
/// their coverage; the room's `f` in front of them and `b` behind, premultiplied).
const COMPOSITE: &str = "
struct U { mode: f32, amount: f32, dancers: f32, pad: f32 };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var dt: texture_2d<f32>;
@group(0) @binding(2) var s0: sampler;
@group(0) @binding(3) var ft: texture_2d<f32>;
@group(0) @binding(4) var s1: sampler;
@group(0) @binding(5) var bt: texture_2d<f32>;
@group(0) @binding(6) var s2: sampler;
fn over(top: vec4<f32>, under: vec4<f32>) -> vec4<f32> { return top + under * (1.0 - top.a); }
@fragment fn fs(v: VOut) -> @location(0) vec4<f32> {
    let d0 = textureSampleLevel(dt, s0, v.uv, 0.0);
    let f = textureSampleLevel(ft, s1, v.uv, 0.0);
    let b = textureSampleLevel(bt, s2, v.uv, 0.0);
    // the dancers' coverage (a body at 254/255 counts whole) and their light over black
    let da = select(clamp(d0.a, 0.0, 1.0), 1.0, d0.a >= 0.98) * u.dancers;
    // their light where they are (an art's paper round them dropped, as under.frag drops it)
    let d = vec4<f32>(min(d0.rgb, vec3<f32>(64.0)) * da, da);
    let room = over(f, b);
    // the dancers simply over the room: where the blend's amount takes it from
    let plain = over(d, room);
    let m = i32(u.mode + 0.5);
    var out = plain;
    if (m == 0) {
        // in the room by depth: the room in front over them, behind them where they are not drawn
        out = over(f, over(d, b));
    } else if (m == 2) {
        out = vec4<f32>(room.rgb + d.rgb, max(room.a, d.a));
    } else if (m == 3) {
        out = vec4<f32>(1.0 - (1.0 - room.rgb) * (1.0 - clamp(d.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), max(room.a, d.a));
    } else if (m == 4) {
        out = over(f, over(d * 0.5, b));
    } else if (m == 5) {
        // the room only through the dancers, their edges a little lit
        out = vec4<f32>(room.rgb * da + d.rgb * 0.15 * da, da * max(room.a, 0.15));
    }
    return mix(plain, out, clamp(u.amount, 0.0, 1.0));
}
";

/// The splat room: its scan (read on a thread of its own), on the GPU once ready, drawn and
/// put together with the dancers.
pub struct SplatRoom {
    path: String,
    shared: Arc<Mutex<Shared>>,
    data: Option<OnGpu>,
    pipeline: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    composite: Option<Own>,
    order: Option<wgpu::Buffer>,
    depth: Vec<f32>,
    ids: Vec<u32>,
    keys: Vec<u16>,
    counts: Vec<u32>,
    sorted: Vec<u32>,
    pub front: Option<Target>,
    pub back: Option<Target>,
    /// The splats drawn last frame.
    pub drawn: usize,
}

impl Default for SplatRoom {
    fn default() -> Self {
        SplatRoom {
            path: String::new(),
            shared: Default::default(),
            data: None,
            pipeline: None,
            composite: None,
            order: None,
            depth: vec![],
            ids: vec![],
            keys: vec![],
            counts: vec![],
            sorted: vec![],
            front: None,
            back: None,
            drawn: 0,
        }
    }
}

impl SplatRoom {
    /// The scan at `path` (empty: none), read on a thread of its own; asking again is nothing.
    pub fn want(&mut self, path: &str) {
        if path == self.path && !matches!(self.state(), SplatState::Failed(_)) {
            return;
        }
        self.path = path.to_owned();
        self.data = None;
        let wanted = {
            let mut s = self.shared.lock().unwrap();
            s.generation += 1;
            s.pending = None;
            s.state = Some(if path.is_empty() { SplatState::None } else { SplatState::Reading });
            s.generation
        };
        if path.is_empty() {
            return;
        }
        let (shared, p) = (self.shared.clone(), path.to_owned());
        std::thread::Builder::new()
            .name("splat".into())
            .spawn(move || {
                let r = read(Path::new(&p));
                let mut s = shared.lock().unwrap();
                if s.generation != wanted {
                    return;
                }
                match r {
                    Ok(d) => {
                        eprintln!("stage: the splat {p}: {} splats, degree {}{}", d.facts.count, d.facts.degree, if d.facts.mip { ", mip" } else { "" });
                        s.state = Some(SplatState::Ready(d.facts));
                        s.pending = Some(d);
                    }
                    Err(e) => {
                        eprintln!("stage: the splat {p}: {e}");
                        s.state = Some(SplatState::Failed(e));
                    }
                }
            })
            .ok();
    }

    pub fn state(&self) -> SplatState {
        self.shared.lock().unwrap().state.clone().unwrap_or(SplatState::None)
    }

    /// The scan's facts once it is ready.
    pub fn facts(&self) -> Option<SplatFacts> {
        match self.state() {
            SplatState::Ready(f) => Some(f),
            _ => None,
        }
    }

    fn take_pending(&mut self, gpu: &Gpu) {
        let Some(d) = self.shared.lock().unwrap().pending.take() else { return };
        let limit = gpu.device.limits().max_storage_buffer_binding_size as u64;
        let need = (d.sh.len() * 4).max(d.cov.len() * 32) as u64;
        if need > limit {
            let e = format!("{} MB of splats: more than this GPU takes in one buffer ({} MB)", need >> 20, limit >> 20);
            eprintln!("stage: the splat {}: {e}", self.path);
            self.shared.lock().unwrap().state = Some(SplatState::Failed(e));
            return;
        }
        let buf = |label: &str, bytes: &[u8]| gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytes, usage: wgpu::BufferUsages::STORAGE });
        let center = buf("splat centres", bytemuck_f32(d.center.as_flattened()));
        let cov = buf("splat shapes", bytemuck_f32(d.cov.as_flattened()));
        let sh: Vec<u8> = d.sh.iter().flat_map(|w| w.to_le_bytes()).collect();
        let sh = buf("splat colours", &sh);
        self.data = Some(OnGpu { center, cov, sh, words: d.words, n: d.facts.count, cpu: d.center });
    }

    fn set_up(&mut self, gpu: &Gpu) {
        if self.pipeline.is_some() {
            return;
        }
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("splats"), source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)) });
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("splats"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                storage(1),
                storage(2),
                storage(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("splats"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let premul = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let target = Some(wgpu::ColorTargetState { format: WORK, blend: Some(premul), write_mask: wgpu::ColorWrites::ALL });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("splats"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![0 => Uint32] })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), targets: &[target.clone(), target], compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        self.pipeline = Some((pipeline, layout));
        self.composite = Some(Own::new(gpu, "room and dancers", COMPOSITE, 3, WORK, None));
    }

    /// Every splat in view, far to near, into `sorted` (by the depth of its centre where it
    /// rests — the beat's moves are small beside the room). The count.
    fn sort(&mut self, s: &SplatDraw, cam: &CamU) -> usize {
        let Some(data) = &self.data else { return 0 };
        let n = data.n;
        self.depth.resize(n, 0.0);
        self.ids.resize(n, 0);
        let (rot, scale, off) = (&s.fit.rot, s.fit.scale, &s.fit.offset);
        // world = rot·(p·scale) + off; its depth fwd·(world − eye), its side and height the same
        let dot3 = |a: &[f32], b: &[f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let axis = |v: &[f32; 3]| [0, 1, 2].map(|k| scale * dot3(&rot[k * 3..k * 3 + 3], v));
        let (fa, ra, ua) = (axis(&cam.fwd), axis(&cam.right), axis(&cam.up));
        let o = [off[0] - cam.eye[0], off[1] - cam.eye[1], off[2] - cam.eye[2]];
        let (f0, r0, u0) = (dot3(&o, &cam.fwd), dot3(&o, &cam.right), dot3(&o, &cam.up));
        // a little past the picture's edges: a splat's middle can be out and its body in
        let tx = cam.ref_w / 2.0 / cam.focal * 1.4 + 0.1;
        let ty = cam.ref_h / 2.0 / cam.focal * 1.4 + 0.1;
        let up_k = [rot[2] * scale, rot[5] * scale, rot[8] * scale];
        let mut m = 0usize;
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (k, c) in data.cpu.iter().enumerate() {
            if c[3] < s.cut {
                continue;
            }
            if s.roof < f32::MAX && up_k[0] * c[0] + up_k[1] * c[1] + up_k[2] * c[2] + off[2] > s.roof {
                continue;
            }
            let z = f0 + fa[0] * c[0] + fa[1] * c[1] + fa[2] * c[2];
            if !(0.05..=400.0).contains(&z) {
                continue;
            }
            let x = r0 + ra[0] * c[0] + ra[1] * c[1] + ra[2] * c[2];
            let y = u0 + ua[0] * c[0] + ua[1] * c[1] + ua[2] * c[2];
            if x.abs() > z * tx + 0.5 || y.abs() > z * ty + 0.5 {
                continue;
            }
            self.depth[m] = z;
            self.ids[m] = k as u32;
            lo = lo.min(z);
            hi = hi.max(z);
            m += 1;
        }
        self.sorted.resize(m.max(1), 0);
        if m == 0 {
            return 0;
        }
        // a counting sort on 16 bits of depth, far first
        self.counts.clear();
        self.counts.resize(65536, 0);
        self.keys.resize(m, 0);
        let k = if hi > lo { 65535.0 / (hi - lo) } else { 0.0 };
        for j in 0..m {
            let key = 65535 - ((self.depth[j] - lo) * k) as u32;
            self.keys[j] = key as u16;
            self.counts[key as usize] += 1;
        }
        let mut sum = 0u32;
        for c in self.counts.iter_mut() {
            let v = *c;
            *c = sum;
            sum += v;
        }
        for j in 0..m {
            let at = &mut self.counts[self.keys[j] as usize];
            self.sorted[*at as usize] = self.ids[j];
            *at += 1;
        }
        m
    }

    /// The room for `s` by the dancers' camera `cam`, split by their depth `depth` into
    /// `front` and `back` (made here at `w`×`h`). Whether it drew.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gpu: &Gpu, enc: &mut wgpu::CommandEncoder, arena: &mut Arena, s: &SplatDraw, cam: &CamU, depth: &wgpu::TextureView, w: u32, h: u32) -> bool {
        self.drawn = 0;
        self.take_pending(gpu);
        if self.data.is_none() {
            return false;
        }
        self.set_up(gpu);
        crate::stage::sized(gpu, &mut self.front, w, h, "the room in front");
        crate::stage::sized(gpu, &mut self.back, w, h, "the room behind");
        let n = self.sort(s, cam);
        self.drawn = n;
        let (front, back) = (self.front.as_ref().unwrap(), self.back.as_ref().unwrap());
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("the room"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment { view: &front.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }),
                Some(wgpu::RenderPassColorAttachment { view: &back.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }),
            ],
            ..Default::default()
        });
        if n == 0 {
            return true;
        }
        let bytes: Vec<u8> = self.sorted[..n].iter().flat_map(|i| i.to_le_bytes()).collect();
        if self.order.as_ref().is_none_or(|b| (b.size() as usize) < bytes.len()) {
            self.order = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("splat order"),
                size: bytes.len().next_power_of_two().max(4096) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let order = self.order.as_ref().unwrap();
        gpu.queue.write_buffer(order, 0, &bytes);
        let data = self.data.as_ref().unwrap();
        let (fx, fy) = (cam.focal * w as f32 / cam.ref_w, cam.focal * h as f32 / cam.ref_h);
        let (near, far) = (0.05f32, 200.0f32);
        let (az, bz) = (far / (far - near), -far * near / (far - near));
        let r = &s.fit.rot;
        let mut fl: Vec<f32> = cam.view_proj.to_vec();
        fl.extend([r[0], r[1], r[2], 0.0, r[3], r[4], r[5], 0.0, r[6], r[7], r[8], 0.0]);
        fl.extend([cam.eye[0], cam.eye[1], cam.eye[2], s.fit.scale]);
        fl.extend([cam.right[0], cam.right[1], cam.right[2], fx]);
        fl.extend([cam.up[0], cam.up[1], cam.up[2], fy]);
        fl.extend([cam.fwd[0], cam.fwd[1], cam.fwd[2], s.cut]);
        fl.extend([s.fit.offset[0], s.fit.offset[1], s.fit.offset[2], s.roof.min(1e30)]);
        fl.extend([w as f32, h as f32, az, bz]);
        fl.extend([s.near, s.far, s.ring_r, s.ring_w]);
        fl.extend([s.k_colour, s.k_move, s.bright, s.saturation]);
        fl.extend([s.tint[0], s.tint[1], s.tint[2], s.time]);
        fl.extend([s.soft, 0.0, 0.0, 0.0]);
        let mut u: Vec<u8> = fl.iter().flat_map(|v| v.to_le_bytes()).collect();
        let deg = s.degree.min(degree_of(data.words));
        for v in [deg, s.reach, s.colour_mode, s.move_mode, data.words, u32::from(self.facts().is_some_and(|f| f.mip)), 0, 0] {
            u.extend(v.to_le_bytes());
        }
        let Some(binding) = arena.push(&u) else { return false };
        let (pipeline, layout) = self.pipeline.as_ref().unwrap();
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("splats"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(binding) },
                wgpu::BindGroupEntry { binding: 1, resource: data.center.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: data.cov.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: data.sh.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(depth) },
            ],
        });
        rp.set_pipeline(pipeline);
        rp.set_bind_group(0, &group, &[]);
        rp.set_vertex_buffer(0, order.slice(..bytes.len() as u64));
        rp.draw(0..4, 0..n as u32);
        true
    }

    /// The dancers' picture `dancers` and the room drawn this frame into `out`.
    #[allow(clippy::too_many_arguments)]
    pub fn compose(&self, gpu: &Gpu, enc: &mut wgpu::CommandEncoder, arena: &mut Arena, smp: &wgpu::Sampler, s: &SplatDraw, dancers: &Target, out: &Target) {
        let (Some(c), Some(f), Some(b)) = (&self.composite, &self.front, &self.back) else { return };
        let mode = match s.blend {
            SplatBlend::Depth => 0.0,
            SplatBlend::Over => 1.0,
            SplatBlend::Add => 2.0,
            SplatBlend::Screen => 3.0,
            SplatBlend::Ghost => 4.0,
            SplatBlend::Window => 5.0,
        };
        c.draw(gpu, enc, arena, smp, &out.view, &[mode, s.blend_amount, if s.dancers { 1.0 } else { 0.0 }, 0.0], &[&dancers.view, &f.view, &b.view], false);
    }
}

/// The harmonics' degree a splat's words hold.
fn degree_of(words: u32) -> u32 {
    match words {
        0..=2 => 0,
        3..=6 => 1,
        7..=14 => 2,
        _ => 3,
    }
}

fn bytemuck_f32(v: &[f32]) -> &[u8] {
    // f32 has no padding and any byte pattern is valid to read as u8
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small .ply as a trainer writes it: degree 1, `n` splats on a line.
    fn ply(n: usize) -> Vec<u8> {
        let mut props = vec!["x", "y", "z", "nx", "ny", "nz", "f_dc_0", "f_dc_1", "f_dc_2"].into_iter().map(str::to_owned).collect::<Vec<_>>();
        props.extend((0..9).map(|k| format!("f_rest_{k}")));
        props.extend(["opacity", "scale_0", "scale_1", "scale_2", "rot_0", "rot_1", "rot_2", "rot_3"].map(str::to_owned));
        let mut out = format!("ply\nformat binary_little_endian 1.0\nelement vertex {n}\n").into_bytes();
        for p in &props {
            out.extend(format!("property float {p}\n").bytes());
        }
        out.extend(b"end_header\n");
        for k in 0..n {
            for p in &props {
                let v: f32 = match p.as_str() {
                    "x" => k as f32,
                    "y" => -(k as f32) * 0.5,
                    "opacity" => 2.0,
                    "rot_0" => 1.0,
                    "scale_0" | "scale_1" | "scale_2" => -3.0,
                    "f_dc_0" => 1.0,
                    "f_rest_0" => 0.25,
                    _ => 0.0,
                };
                out.extend(v.to_le_bytes());
            }
        }
        out
    }

    #[test]
    fn reads_a_trainers_ply() {
        let dir = std::env::temp_dir().join(format!("wo-splat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("room.ply");
        std::fs::write(&p, ply(2000)).unwrap();
        assert_eq!(peek(&p).unwrap(), (2000, 1, false));
        let d = read(&p).unwrap();
        assert_eq!(d.facts.count, 2000);
        assert_eq!(d.facts.degree, 1);
        assert_eq!(d.words, 6, "four coefficients' rgb in halves, two to a word");
        assert!((d.center[0][3] - 1.0 / (1.0 + (-2.0f32).exp())).abs() < 1e-6, "opacity through the sigmoid");
        assert!((d.cov[0][0] - (-6.0f32).exp()).abs() < 1e-9, "scale squared on the diagonal");
        assert!((d.facts.p50[0] - 999.0).abs() < 2.0);
        // the first rest coefficient of the red channel is coefficient 1's red
        let w = d.sh[0..6].to_vec();
        let halves: Vec<u16> = w.iter().flat_map(|w| [(*w & 0xffff) as u16, (*w >> 16) as u16]).collect();
        assert_eq!(halves[0], half(1.0));
        assert_eq!(halves[3], half(0.25));
        std::fs::write(&p, b"ply\nformat ascii 1.0\nelement vertex 1\nend_header\n").unwrap();
        assert!(read(&p).err().unwrap().contains("binary"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
