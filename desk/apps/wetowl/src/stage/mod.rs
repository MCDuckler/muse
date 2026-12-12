//! Now Playing's stage: the list playing as a Cover Flow on a dark stage (the record playing
//! facing us, the others turned in two stacks, all on a mirror floor), the record rising out
//! of the top of its sleeve, turning, the arm across it. Skipping flows one place (the record
//! sinks back in, the next one rises); scrolling or a click browse the flow, a
//! click on the browsed cover plays it; the arm can be picked up and put down elsewhere.
pub mod arm;
pub mod pictures;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gpui::{
    AnyElement, Bounds, BoxShadow, Context, FontWeight, ImageSource, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, RenderImage,
    ScrollDelta, ScrollEvent, Window, canvas, div, img, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, rgba, size,
};
use image::RgbaImage;
use lumen_motion::{Params, Spring};
use lumen_ui::theme::*;
use wo_deskcore::{PlayerView, Record};

use self::arm::Geo;
use crate::flow::{self, Hits, Item, geometry::Flow, pictures::Pictures};
use crate::library::heart;
use crate::{Page, WetOwl, lock};

/// The words' panel, open.
pub const PANEL_W: f32 = 380.0;
/// 33⅓ turns a minute, in radians a second.
const SPIN: f32 = 33.333 / 60.0 * std::f32::consts::TAU;
/// The record's diameter, as a part of its sleeve's.
const DISC: f32 = 0.965;
/// Room above the middle cover for the risen record and its arm, as a part of the cover.
const ABOVE: f32 = 0.74;
/// Under the cover: the words.
const FOOT: f32 = 84.0;
/// The words stand this far under the floor's edge (a part of the cover), on its reflection.
const WORDS: f32 = 0.12;
/// The stage's colours (it is dark in both looks).
const STAGE: u32 = 0x0b0b0d;
const TEXT: u32 = 0xf2f2f4;
const DIM: u32 = 0x9c9ca4;

const TRAVEL: Params = Params::new(0.42, 0.88);
const RISE: Params = Params::new(0.55, 0.9);
const SINK: Params = Params::new(0.26, 1.0);
const SWING: Params = Params::new(0.5, 0.92);
const LIFT: Params = Params::new(0.22, 1.0);
const PANEL: Params = Params::new(0.34, 0.9);
const FADE: Params = Params::new(0.5, 1.0);

/// A record on the stage (the one playing; one sinking back into its sleeve).
struct Disc {
    id: i64,
    out: Spring,
    angle: f32,
    omega: f32,
    /// The label as printed (BGRA), its size in px, and how good its pixels were (0 plain).
    label: Option<(RgbaImage, u32, u8)>,
    turned: RgbaImage,
    shown: Option<(f32, Arc<RenderImage>)>,
}

impl Disc {
    fn new(id: i64) -> Disc {
        Disc { id, out: Spring::new(0.0, RISE), angle: 0.0, omega: 0.0, label: None, turned: RgbaImage::new(1, 1), shown: None }
    }
}

/// What the stage keeps between frames.
pub struct Stage {
    /// Where the flow is: 0 the record playing in the middle, 1 the next one there.
    pos: Spring,
    /// Browsing: the place scrolled to (0 = the one playing), and the last scroll.
    browse: f32,
    wheel_at: Option<Instant>,
    /// The record in the middle and its neighbours' ids when it was put there.
    cur: Option<i64>,
    old_up: Vec<i64>,
    old_back: Vec<i64>,
    discs: Vec<Disc>,
    arm_angle: Spring,
    arm_lift: Spring,
    arm_set: bool,
    /// Held: the angle the hand puts the arm at.
    drag: Rc<Cell<Option<f32>>>,
    vinyl: Option<(u32, Arc<RenderImage>)>,
    wash: Vec<(i64, u8, Arc<RenderImage>, Spring)>,
    /// A new list arriving (fades in).
    arrive: Spring,
    pub panel: Spring,
    /// The stage's bounds, the arm and the covers as last painted (for the hand).
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    geo: Rc<Cell<Option<(Geo, f32)>>>,
    hits: Rc<RefCell<Hits>>,
    pics: Rc<RefCell<Pictures>>,
    last: Option<Instant>,
    /// Pictures let go of, for the GPU to forget.
    spent: Vec<Arc<RenderImage>>,
}

impl Default for Stage {
    fn default() -> Stage {
        Stage {
            pos: Spring::new(0.0, TRAVEL),
            browse: 0.0,
            wheel_at: None,
            cur: None,
            old_up: vec![],
            old_back: vec![],
            discs: vec![],
            arm_angle: Spring::new(0.0, SWING),
            arm_lift: Spring::new(0.0, LIFT),
            arm_set: false,
            drag: Rc::new(Cell::new(None)),
            vinyl: None,
            wash: vec![],
            arrive: Spring::new(1.0, FADE),
            panel: Spring::new(0.0, PANEL),
            bounds: Rc::new(Cell::new(None)),
            geo: Rc::new(Cell::new(None)),
            hits: Rc::new(RefCell::new(vec![])),
            pics: Rc::new(RefCell::new(Pictures::default())),
            last: None,
            spent: vec![],
        }
    }
}

impl Stage {
    /// Open or close the words' panel.
    pub fn set_panel(&mut self, open: bool) {
        self.panel.target = if open { 1.0 } else { 0.0 };
    }

    /// Scrolled `d` places (positive: toward what comes next), within `lo..=hi`.
    fn scroll(&mut self, d: f32, lo: f32, hi: f32) {
        let mut b = self.browse + d;
        // a little give past either end, springing back once it settles
        if b < lo {
            b = lo - ((lo - b).min(0.6) * 0.5);
        }
        if b > hi {
            b = hi + ((b - hi).min(0.6) * 0.5);
        }
        self.browse = b;
        self.pos.target = b;
        self.wheel_at = Some(Instant::now());
    }

    fn browse_to(&mut self, k: f32) {
        self.browse = k;
        self.pos.target = k;
        self.wheel_at = None;
    }

    fn back_to_playing(&mut self) {
        self.browse_to(0.0);
    }

    /// A different record in the middle: the flow travels to it (or a new list fades in),
    /// the old record sinks into its sleeve and the new one waits in its own.
    fn arrived(&mut self, p: &PlayerView) {
        let id = p.record.id;
        if self.cur == Some(id) {
            return;
        }
        match self.cur.and_then(|_| step(&self.old_up, &self.old_back, id)) {
            // where the flow was, seen from the new middle
            Some(d) => self.pos.value = (self.pos.value - d as f32).clamp(-4.5, 4.5),
            None => {
                self.pos.snap();
                if self.cur.is_some() {
                    self.arrive.value = 0.0;
                    self.arrive.target = 1.0;
                }
            }
        }
        self.browse_to(0.0);
        for d in &mut self.discs {
            d.out.target = 0.0;
            d.out.params = SINK;
        }
        if let Some(i) = self.discs.iter().position(|d| d.id == id) {
            let d = self.discs.remove(i);
            self.discs.push(d);
        } else {
            self.discs.push(Disc::new(id));
        }
        if let Some(d) = self.discs.last_mut() {
            d.out.params = RISE;
        }
        self.cur = Some(id);
    }
}

/// What a change of record was, from where the last one stood: places along the flow
/// (+ forward), or None for a different list altogether (nothing to travel).
pub fn step(old_upcoming: &[i64], old_previous: &[i64], new_id: i64) -> Option<i32> {
    if let Some(k) = old_upcoming.iter().position(|&i| i == new_id) {
        return Some(k as i32 + 1);
    }
    if let Some(k) = old_previous.iter().position(|&i| i == new_id) {
        return Some(-(k as i32 + 1));
    }
    None
}

/// The covers the flow holds: (place from the middle, index in the list, record).
fn sleeves(p: &PlayerView) -> Vec<(i32, usize, Record)> {
    let mut v: Vec<(i32, usize, Record)> = p.previous.iter().enumerate().map(|(k, (i, r))| (-(k as i32) - 1, *i, r.clone())).collect();
    v.reverse();
    v.push((0, p.at, p.record.clone()));
    v.extend(p.upcoming.iter().enumerate().map(|(k, (i, r))| (k as i32 + 1, *i, r.clone())));
    v
}

fn hsla(c: u32, a: f32) -> gpui::Hsla {
    let mut h: gpui::Hsla = rgb(c).into();
    h.a = a;
    h
}

/// How good `rec`'s best pixels could be now: 2 full size, 1 the deck's small one.
fn quality(covers: &crate::covers::Covers, rec: &Record) -> u8 {
    if !rec.cover {
        0
    } else if covers.has_big(rec.id) {
        2
    } else {
        1
    }
}

/// A record's pixels (straight RGBA, square), the best there are yet, and how good.
fn pixels(covers: &mut crate::covers::Covers, desk: &mut wo_deskcore::Desk, rec: &Record) -> Option<(u8, u32, Vec<u8>)> {
    if !rec.cover {
        return None;
    }
    if let Some(b) = covers.big(desk, rec) {
        return Some((2, b.side, b.rgba.clone()));
    }
    desk.cover(rec).map(|c| (1, c.side, c.rgba.clone()))
}

/// The stage's measures in a `w` × `h` stage: the middle cover's side, its centre's y.
fn measure(w: f32, h: f32) -> (f32, f32) {
    let top = crate::TOP + 18.0;
    let tall = (h - top - FOOT - 14.0) / (ABOVE + 1.0 + WORDS);
    let wide = w / 3.1;
    let side = tall.min(wide).clamp(130.0, 520.0);
    let block = side * (ABOVE + 1.0 + WORDS) + FOOT;
    let y0 = top + ((h - top - block - 16.0) * 0.45).max(0.0);
    (side, y0 + side * ABOVE + side * 0.5)
}

/// The stage, `p` playing. `panel` is the words' panel (beside it when open).
pub fn view(this: &mut WetOwl, p: &PlayerView, panel: AnyElement, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let now = Instant::now();
    let dt = this.now.stage.last.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(0.0).min(0.1);
    this.now.stage.last = Some(now);
    let sf = window.scale_factor();

    // let go of what the GPU no longer needs
    let spent: Vec<_> = this.now.stage.spent.drain(..).chain(this.now.stage.pics.borrow_mut().spent.drain(..)).collect();
    for old in spent {
        cx.drop_image(old, Some(window));
    }

    this.now.stage.arrived(p);
    let list = sleeves(p);
    this.now.stage.old_up = p.upcoming.iter().map(|(_, r)| r.id).collect();
    this.now.stage.old_back = p.previous.iter().map(|(_, r)| r.id).collect();
    let lo = -(p.previous.len() as f32);
    let hi = p.upcoming.len().min(60) as f32;

    let st = &mut this.now.stage;
    // a scroll that has stopped settles on a cover
    if st.wheel_at.is_some_and(|t| now.duration_since(t).as_secs_f32() > 0.16) {
        st.wheel_at = None;
        st.browse = st.browse.round().clamp(lo, hi);
        st.pos.target = st.browse;
    }
    st.pos.step(dt);
    st.arrive.step(dt);
    st.panel.step(dt);

    // measures, from the last frame's bounds (the first frame guesses)
    let (w, h) = st.bounds.get().map(|b| (f32::from(b.size.width), f32::from(b.size.height))).unwrap_or((1100.0, 760.0));
    let open = st.panel.value.clamp(0.0, 1.0);
    let stage_w = (w - PANEL_W * open).max(320.0);
    let (side, cy) = measure(stage_w, h);
    let fl = Flow::new(side, stage_w * 0.5, cy);
    let r = side * DISC * 0.5;
    // the record risen: its centre a little above the sleeve's top
    let lift_y = side * 0.5 + r * 0.1;
    let g = Geo::new((fl.cx, cy - lift_y), r);

    // the records: rising out of their sleeves, turning; browsing away, the one playing sinks
    let browsing = st.browse != 0.0 || st.wheel_at.is_some();
    let centred = st.pos.value.abs() < 0.03 && !browsing;
    let travel_done = (st.pos.value - st.pos.target).abs() < 0.3;
    let cur = st.cur;
    for d in &mut st.discs {
        if Some(d.id) == cur {
            if browsing {
                d.out.target = 0.0;
                d.out.params = SINK;
            } else if travel_done && st.pos.value.abs() < 0.3 {
                d.out.target = 1.0;
                d.out.params = RISE;
            }
        }
        d.out.step(dt);
        let want = if Some(d.id) == cur && p.playing && d.out.value > 0.85 { SPIN } else { 0.0 };
        // the motor brings it up quickly; let go, the platter coasts down
        let tau = if want > d.omega { 0.35 } else { 0.7 };
        d.omega += (want - d.omega) * (1.0 - (-dt / tau).exp());
        if d.omega < 0.08 && want == 0.0 {
            d.omega = 0.0;
        }
        d.angle = (d.angle + d.omega * dt) % std::f32::consts::TAU;
    }
    let mut gone = vec![];
    st.discs.retain_mut(|d| {
        let keep = Some(d.id) == cur || d.out.value > 0.005 || d.out.target > 0.0;
        if !keep && let Some((_, img)) = d.shown.take() {
            gone.push(img);
        }
        keep
    });
    st.spent.extend(gone);

    // the arm: lifted to move, lowered once there; held by a hand, where the hand puts it
    let disc_out = st.discs.iter().find(|d| Some(d.id) == cur).map(|d| d.out.value).unwrap_or(0.0);
    let progress = if p.length > 0.0 { (p.position / p.length) as f32 } else { 0.0 };
    let target = if p.playing && disc_out > 0.95 && centred { g.for_progress(progress) } else { g.rest() };
    if !st.arm_set {
        st.arm_set = true;
        st.arm_angle = Spring::new(target, SWING);
        st.arm_lift = Spring::new(0.0, LIFT);
    }
    match st.drag.get() {
        Some(a) => {
            st.arm_angle.value = a;
            st.arm_angle.target = a;
            st.arm_angle.velocity = 0.0;
            st.arm_lift.target = 1.0;
        }
        None => {
            let far = (st.arm_angle.value - target).abs() > 0.012;
            st.arm_lift.target = if far { 1.0 } else { 0.0 };
            if st.arm_lift.value > 0.6 || (st.arm_angle.value - st.arm_angle.target).abs() > 0.001 && st.arm_lift.value > 0.3 {
                st.arm_angle.target = target;
            } else if !far {
                // down in the groove: it follows the record
                st.arm_angle.value = target;
                st.arm_angle.target = target;
                st.arm_angle.velocity = 0.0;
            }
        }
    }
    st.arm_angle.step(dt);
    st.arm_lift.step(dt);
    // the deck is there while a record is: with none risen, its arm fades
    let arm_alpha = (disc_out * 1.6).clamp(0.0, 1.0).max(if st.drag.get().is_some() { 1.0 } else { 0.0 });
    st.geo.set(Some((g, arm_alpha)));

    // pictures: the vinyl at this size, each record's label turned, the covers, the wash
    let vd = ((2.0 * r * sf / 16.0).ceil() * 16.0) as u32;
    if st.vinyl.as_ref().is_none_or(|(d, _)| *d != vd) {
        let img = pictures::gpu(pictures::vinyl(vd));
        if let Some((_, old)) = st.vinyl.replace((vd, img)) {
            st.spent.push(old);
        }
    }
    let ld = ((2.0 * r * pictures::LABEL * sf / 4.0).ceil() * 4.0) as u32;
    let by_id: HashMap<i64, &Record> = list.iter().map(|(_, _, r)| (r.id, r)).collect();
    let pos_now = st.pos.value;
    let near: Vec<&Record> = list.iter().filter(|(k, _, _)| (*k as f32 - pos_now).abs() < 9.0).map(|(_, _, r)| r).collect();
    {
        let mut desk = lock(&this.desk);
        let st = &mut this.now.stage;
        for d in &mut st.discs {
            let Some(rec) = by_id.get(&d.id) else { continue };
            let have = d.label.as_ref().map(|(_, s, q)| (*s, *q));
            let best = quality(&this.covers, rec);
            if have.is_none_or(|(s, q)| s != ld || q < best) {
                let made = pixels(&mut this.covers, &mut desk, rec).and_then(|(q, side, px)| pictures::label_from_cover(side, &px, ld).map(|i| (i, q)));
                let made = made.or_else(|| have.is_none_or(|(s, _)| s != ld).then(|| (pictures::plain_label(rec.cover_rgb.unwrap_or(0x8a3b2e), ld), 0)));
                if let Some((mut img, q)) = made {
                    pictures::to_bgra(&mut img);
                    d.turned = RgbaImage::new(ld, ld);
                    d.label = Some((img, ld, q));
                    if let Some((_, old)) = d.shown.take() {
                        st.spent.push(old);
                    }
                }
            }
            let Some((src, _, _)) = &d.label else { continue };
            if d.out.value > 0.002 && d.shown.as_ref().is_none_or(|(a, _)| (a - d.angle).abs() > 0.004) {
                pictures::turn(src, d.angle, &mut d.turned);
                let img = pictures::gpu_ready(d.turned.clone());
                if let Some((_, old)) = d.shown.replace((d.angle, img)) {
                    st.spent.push(old);
                }
            }
        }
        let mut pics = st.pics.borrow_mut();
        for rec in &near {
            let key = rec.id as u64;
            if !rec.cover {
                // no cover: a plain sleeve in its colour, the label showing through its hole
                if pics.quality(key) == 0 {
                    let img = pictures::plain_sleeve(rec.cover_rgb.unwrap_or(0x8a3b2e), 256);
                    pics.put(key, 1, 256, img.as_raw());
                }
            } else if pics.quality(key) < quality(&this.covers, rec)
                && let Some((q, side, px)) = pixels(&mut this.covers, &mut desk, rec)
            {
                pics.put(key, q, side, &px);
            }
        }
        let keys: Vec<u64> = near.iter().map(|r| r.id as u64).collect();
        pics.frame(&keys);
        drop(pics);
        // the room's wash: the record playing's colours, the last one fading out
        if let Some(id) = cur
            && let Some(rec) = by_id.get(&id)
        {
            let best = quality(&this.covers, rec);
            let same = st.wash.last().is_some_and(|(w, _, _, _)| *w == id);
            let better = st.wash.last().is_some_and(|(w, q, _, _)| *w == id && *q < best);
            if (!same || better)
                && let Some((q, side, px)) = pixels(&mut this.covers, &mut desk, rec)
                && let Some(img) = pictures::wash(side, &px)
            {
                if better {
                    if let Some(last) = st.wash.last_mut() {
                        let old = std::mem::replace(&mut last.2, pictures::gpu(img));
                        last.1 = q;
                        st.spent.push(old);
                    }
                } else {
                    for (_, _, _, a) in &mut st.wash {
                        a.target = 0.0;
                    }
                    let mut a = Spring::new(0.0, FADE);
                    a.target = 1.0;
                    st.wash.push((id, q, pictures::gpu(img), a));
                }
            }
        }
        let keep: Vec<i64> = near.iter().map(|r| r.id).collect();
        this.covers.keep_big(&keep);
    }
    let st = &mut this.now.stage;
    for (_, _, _, a) in &mut st.wash {
        a.step(dt);
    }
    let mut faded = vec![];
    let n = st.wash.len();
    let mut i = 0;
    st.wash.retain(|(_, _, img, a)| {
        i += 1;
        let keep = i == n || a.value > 0.01;
        if !keep {
            faded.push(img.clone());
        }
        keep
    });
    st.spent.extend(faded);

    let moving = !st.pos.settled()
        || st.wheel_at.is_some()
        || !st.arrive.settled()
        || !st.panel.settled()
        || st.discs.iter().any(|d| !d.out.settled() || d.omega > 0.0)
        || !st.arm_angle.settled()
        || !st.arm_lift.settled()
        || st.wash.iter().any(|(_, _, _, a)| !a.settled())
        || st.pics.borrow().behind();
    if moving {
        window.request_animation_frame();
    }

    // ---- the elements ----
    let arrive = st.arrive.value.clamp(0.0, 1.0);
    let floor = cy + side * 0.5;
    let mut root = div().size_full().relative().overflow_hidden().bg(rgb(STAGE));
    // the room's wash, high up, going dark toward the floor
    for (_, _, pic, a) in &st.wash {
        root = root.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(floor + side * 0.2))
                .opacity(a.value.clamp(0.0, 1.0) * 0.42)
                .child(img(ImageSource::Render(pic.clone())).size_full().object_fit(ObjectFit::Cover)),
        );
    }
    root = root.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(floor + side * 0.2))
            .bg(linear_gradient(180., linear_color_stop(rgba((STAGE << 8) | 0x30), 0.), linear_color_stop(rgba((STAGE << 8) | 0xff), 1.))),
    );
    root = root.child(div().absolute().left_0().right_0().top(px(floor + side * 0.2)).bottom_0().bg(rgb(STAGE)));
    let bounds_cell = st.bounds.clone();
    root = root.child(canvas(move |b, _, _| bounds_cell.set(Some(b)), |_, _, _, _| {}).absolute().inset_0());

    let mut stage = div().id("stage").absolute().top_0().left_0().bottom_0().w(px(stage_w)).overflow_hidden();

    // the floor's edge, catching a little light
    stage = stage.child(
        div()
            .absolute()
            .left(px(stage_w * 0.08))
            .w(px(stage_w * 0.84))
            .top(px(floor))
            .h(px(1.))
            .bg(linear_gradient(90., linear_color_stop(hsla(0xffffff, 0.0), 0.), linear_color_stop(hsla(0xffffff, 0.09), 0.5))),
    );

    // the flow, the records and the arm, in one picture
    let items: Vec<Item> = list.iter().map(|(k, _, rec)| Item { key: rec.id as u64, t: *k as f32 - st.pos.value, color: rec.cover_rgb.unwrap_or(0x3a3a40) }).collect();
    let discs: Vec<(u64, f32, Option<Arc<RenderImage>>)> = st.discs.iter().map(|d| (d.id as u64, d.out.value, d.shown.as_ref().map(|(_, i)| i.clone()))).collect();
    let vinyl = st.vinyl.as_ref().map(|(_, i)| i.clone());
    let (aa, al) = (st.arm_angle.value, st.arm_lift.value.clamp(0.0, 1.0));
    let (pics, hits) = (st.pics.clone(), st.hits.clone());
    let room = stage_w * 0.5;
    stage = stage.child(
        canvas(|_, _, _| (), move |b, _, window, _| {
            let o = b.origin;
            let items = &items;
            let drawn = flow::paint(window, o, &fl, items, &mut pics.borrow_mut(), room, sf, |window, i, pose, nearest| {
                let key = items[i].key;
                if let Some((_, out, label)) = discs.iter().find(|(k, _, _)| *k == key)
                    && *out > 0.002
                    && let Some(vinyl) = vinyl.clone()
                {
                    // the record, as far as it has risen, the size its sleeve is seen at
                    let k = fl.camera / (fl.camera + pose.z);
                    let dr = r * k;
                    let c = point(o.x + px(pose.x), o.y + px(fl.cy - out * lift_y * k));
                    let sb = Bounds::new(point(c.x - px(dr * 0.97), c.y - px(dr * 0.97)), size(px(dr * 1.94), px(dr * 1.94)));
                    window.paint_drop_shadows(sb, gpui::Corners::all(px(dr * 0.97)), &[BoxShadow { color: hsla(0x000000, 0.6), offset: point(px(0.), px(dr * 0.03)), blur_radius: px(dr * 0.1), spread_radius: px(0.), inset: false }]);
                    let vb = Bounds::new(point(c.x - px(dr), c.y - px(dr)), size(px(2. * dr), px(2. * dr)));
                    let _ = window.paint_image(vb, vb, gpui::Corners::all(px(dr)), vinyl, 0, false);
                    if let Some(l) = label.clone() {
                        let lr = dr * pictures::LABEL;
                        let lb = Bounds::new(point(c.x - px(lr), c.y - px(lr)), size(px(2. * lr), px(2. * lr)));
                        let _ = window.paint_image(lb, lb, gpui::Corners::all(px(lr)), l, 0, false);
                    }
                    let sr = (dr * 0.02).max(2.0);
                    let s = Bounds::new(point(c.x - px(sr), c.y - px(sr)), size(px(2. * sr), px(2. * sr)));
                    window.paint_quad(gpui::fill(s, linear_gradient(135., linear_color_stop(hsla(0xf4f4f6, 1.), 0.), linear_color_stop(hsla(0x6a6a72, 1.), 1.))).corner_radii(px(sr)));
                }
                if nearest && arm_alpha > 0.01 {
                    arm::paint_base(window, o, &g, true, arm_alpha);
                    arm::paint(window, o, &g, aa, al, arm_alpha);
                }
            });
            *hits.borrow_mut() = drawn;
        })
        .absolute()
        .inset_0()
        .opacity(arrive),
    );

    // the words under the middle cover: the record there (the one playing, or browsed to)
    let at = st.browse.round() as i32;
    let shown = list.iter().find(|(k, _, _)| *k == at).cloned().unwrap_or((0, p.at, p.record.clone()));
    let (sk, sindex, rec) = shown;
    let booth = p.booth;
    let fav = this.lib.favs.contains(&rec.id);
    let id = rec.id;
    let artist = rec.artist.split(", ").next().unwrap_or_default().to_owned();
    let album = rec.tags.album.clone();
    let (a1, a2, al_) = (artist.clone(), artist.clone(), album.clone());
    let link = |id: &'static str, t: String| div().id(id).cursor_pointer().hover(|d| d.text_color(rgb(TEXT)).underline()).child(t);
    let words_top = floor + side * WORDS;
    let words = div()
        .absolute()
        .left(px(24.))
        .w(px(stage_w - 48.))
        .top(px(words_top))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(3.))
        .text_color(rgb(TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .max_w(px(stage_w * 0.7))
                .child(div().min_w_0().truncate().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(rec.title.clone()))
                .child(div().id("np-heart").flex_none().cursor_pointer().child(heart(fav, 17.)).on_click(cx.listener(move |this, _, _, cx| this.toggle_fav(id, cx)))),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .max_w(px(stage_w * 0.7))
                .text_size(px(14.))
                .text_color(rgb(DIM))
                .child(link("np-artist", artist.clone()).truncate().on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Artist { name: a1.clone() }, cx))))
                .when(!album.is_empty(), |d| {
                    d.child("—").child(link("np-album", album.clone()).truncate().on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Album { name: al_.clone(), artist: a2.clone() }, cx))))
                }),
        )
        .when(sk != 0, |d| {
            d.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .pt(px(4.))
                    .text_size(px(12.))
                    .when(!booth, |d| d.child(
                        div()
                            .id("stage-play")
                            .px(px(12.))
                            .py(px(3.))
                            .rounded_full()
                            .bg(hsla(0xffffff, 0.14))
                            .cursor_pointer()
                            .hover(|d| d.bg(hsla(0xffffff, 0.22)))
                            .child("Play")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                lock(&this.desk).play_at(sindex);
                                cx.notify();
                            })),
                    ))
                    .child(
                        div()
                            .id("stage-back")
                            .px(px(12.))
                            .py(px(3.))
                            .rounded_full()
                            .text_color(rgb(DIM))
                            .cursor_pointer()
                            .hover(|d| d.bg(hsla(0xffffff, 0.08)))
                            .child("Back to Now Playing")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.now.stage.back_to_playing();
                                cx.notify();
                            })),
                    ),
            )
        });
    stage = stage.child(words);

    // the hand: scrolling browses; the arm picked up, moved, put down; covers clicked
    let (geo_cell, drag_cell, bounds_cell, hits_cell) = (st.geo.clone(), st.drag.clone(), st.bounds.clone(), st.hits.clone());
    let local = move |p: gpui::Point<Pixels>| -> Option<(f32, f32)> {
        let b = bounds_cell.get()?;
        Some((f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y)))
    };
    let (l1, l2) = (local.clone(), local);
    let (g1, g2) = (geo_cell.clone(), geo_cell);
    let (d1, d2, d3, d4) = (drag_cell.clone(), drag_cell.clone(), drag_cell.clone(), drag_cell);
    let length = p.length;
    let playing = p.playing;
    let index_of: Vec<(i32, usize)> = list.iter().map(|(k, i, _)| (*k, *i)).collect();
    stage = stage
        .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
            let spacing = this.now.stage.geo.get().map(|(g, _)| g.r * 0.45).unwrap_or(90.0);
            let d = match e.delta {
                ScrollDelta::Lines(l) => {
                    let v = if l.x.abs() > l.y.abs() { l.x } else { l.y };
                    -v.signum() * (v.abs() > 0.01) as i32 as f32
                }
                ScrollDelta::Pixels(p) => {
                    let v = if p.x.abs() > p.y.abs() { p.x } else { p.y };
                    -f32::from(v) / spacing
                }
            };
            if d != 0.0 {
                this.now.stage.scroll(d, lo, hi);
                cx.notify();
            }
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
            let Some(at) = l1(e.position) else { return };
            if let Some((g, alpha)) = g1.get()
                && alpha > 0.5
                && g.distance(this.now.stage.arm_angle.value, at) < (g.r * 0.07).max(10.0)
            {
                d1.set(Some(this.now.stage.arm_angle.value));
                cx.stop_propagation();
                return cx.notify();
            }
            let Some(i) = flow::hit(&hits_cell.borrow(), at) else { return };
            let Some(&(k, index)) = index_of.get(i) else { return };
            if (k as f32 - this.now.stage.browse).abs() < 0.5 {
                if k == 0 {
                    // the record playing: its album
                    let rec = { let d = lock(&this.desk); d.player().or_else(|| d.booth_view()).map(|p| p.record) };
                    if let Some(rec) = rec
                        && !rec.tags.album.is_empty()
                    {
                        let artist = rec.artist.split(", ").next().unwrap_or_default().to_owned();
                        this.set_page(Page::Album { name: rec.tags.album.clone(), artist }, cx);
                    }
                } else {
                    lock(&this.desk).play_at(index);
                }
            } else {
                this.now.stage.browse_to(k as f32);
            }
            cx.notify();
        }))
        .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
            if d2.get().is_none() {
                return;
            }
            let (Some((g, _)), Some(at)) = (g2.get(), l2(e.position)) else { return };
            let a = g.angle_to(at).clamp(g.angle_for(arm::INNER - 0.02), g.rest() + 0.05);
            d2.set(Some(a));
            cx.notify();
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(move |this, _: &MouseUpEvent, _, cx| {
            let g = this.now.stage.geo.clone();
            put_down(this, &g, &d3, length, playing, cx);
            cx.notify();
        }))
        .on_mouse_up_out(MouseButton::Left, cx.listener(move |this, _: &MouseUpEvent, _, cx| {
            let g = this.now.stage.geo.clone();
            put_down(this, &g, &d4, length, playing, cx);
            cx.notify();
        }));

    root = root.child(stage);
    // the words' panel, sliding in from the right
    if open > 0.002 {
        root = root.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(w - PANEL_W * open))
                .w(px(PANEL_W))
                .opacity(open)
                .bg(rgb(pal().window_bg))
                .text_color(rgb(pal().text))
                .border_l_1()
                .border_color(rgba(pal().hairline))
                .child(panel),
        );
    }
    root.into_any_element()
}

/// The hand lets go of the arm: on the record it plays from there, on its rest it stops.
fn put_down(this: &mut WetOwl, geo: &Rc<Cell<Option<(Geo, f32)>>>, drag: &Rc<Cell<Option<f32>>>, length: f64, playing: bool, cx: &mut Context<WetOwl>) {
    let Some(a) = drag.take() else { return };
    let Some((g, _)) = geo.get() else { return };
    let mut d = lock(&this.desk);
    match g.progress_of(g.groove_at(a)) {
        Some(p) if length > 0.0 => {
            d.list_seek(p as f64 * length);
            if !playing {
                d.list_set_playing(true);
            }
        }
        _ => {
            if playing {
                d.list_set_playing(false);
            }
        }
    }
    drop(d);
    cx.notify();
}

#[cfg(test)]
mod tests {
    #[test]
    fn steps_are_read_from_the_old_neighbours() {
        let up = [11, 12, 13];
        let back = [9, 8];
        assert_eq!(super::step(&up, &back, 11), Some(1));
        assert_eq!(super::step(&up, &back, 13), Some(3));
        assert_eq!(super::step(&up, &back, 9), Some(-1));
        assert_eq!(super::step(&up, &back, 99), None);
    }

    #[test]
    fn the_stage_fits_its_window() {
        for (w, h) in [(1300.0, 900.0), (900.0, 640.0), (2400.0, 1400.0)] {
            let (side, cy) = super::measure(w, h);
            assert!(cy - side * (0.5 + super::ABOVE) >= crate::TOP, "room above at {w}x{h}");
            assert!(cy + side * (0.5 + super::WORDS) + super::FOOT <= h + 1.0, "room below at {w}x{h}");
        }
    }
}
