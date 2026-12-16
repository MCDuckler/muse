//! A scene's page, from the Rotation: how often it comes; when it changes; its styles, each
//! a level with its knobs; the backgrounds, masks, blends and effects as every scene has
//! them or its own; its camera; the grid of its looks, style by background, each square the
//! scene in that style on that background blended the stage's way (a click: never, or back;
//! a right click: less, more, as it was, play it, each mask and blend); the 3D text's and the
//! footage's own parts; the dancers' moves, one watched. PLAY IT puts one of its looks on;
//! COPY FROM makes it like another scene. apps/wetowl-desk/src/scene.rs, ported.
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use gpui::{AnyElement, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, RenderImage, SharedString, Stateful, Window, div, prelude::*, px};
use lumen_ui::controls::tip;
use lumen_ui::input::{InputEvent, TextInput};
use lumen_ui::menu::{self, Item};
use wo_deskcore::move_player::{MoveLook, MovePlayer};
use wo_deskcore::{MovesView, ScenePage, ShowEdit, Snapshot, Square, SquareDo, level_word, share_word};

use crate::booth::{LIT, Look, button, panel, words};
use crate::paint::{MONO, c, c_a, mix};
use crate::rotation::{RowEdit, head, level_row, tune_knobs};
use crate::stills::{StillKey, Stills};
use crate::{SharedDesk, WetOwl, lock};

const RED: u32 = 0xE5202A;
const STRIP_N: usize = 6;
const STRIP_W: u32 = 24;
const STRIP_H: u32 = 44;
const VIEW: (u32, u32) = (285, 300);

type Loaded = (Option<Arc<MovePlayer>>, Vec<Option<(u32, u32, Vec<u8>)>>);

/// The page's own state.
pub struct SceneState {
    /// The grid with the off styles and backgrounds too.
    all: bool,
    /// The style whose knobs are open.
    knobs: Option<String>,
    /// One square's masks and blends open: (style, background, effect).
    variants: Option<(String, String, String)>,
    pub stills: Stills,
    shown: Option<String>,
    // the moves
    style: Option<String>,
    tier: Option<String>,
    duets: bool,
    find: Entity<TextInput>,
    player: Option<Option<Arc<MovePlayer>>>,
    job: Option<Receiver<Loaded>>,
    skins: Vec<Option<(u32, u32, Vec<u8>)>>,
    watch: Option<String>,
    beat: f64,
    last: Option<Instant>,
    paused: bool,
    speed: f64,
    look: MoveLook,
    mirror: bool,
    model: usize,
    record_tempo: bool,
    strips: HashMap<(usize, String), Arc<RenderImage>>,
    view_pic: Option<Arc<RenderImage>>,
    // the 3D text's words, the footage's posters
    pub type_lines: Entity<TextInput>,
    pub posters: HashMap<String, Option<Arc<RenderImage>>>,
}

impl SceneState {
    pub fn new(window: &mut Window, cx: &mut Context<WetOwl>) -> Self {
        let find = cx.new(|cx| TextInput::new("", "find", cx));
        cx.subscribe_in(&find, window, |_: &mut WetOwl, _, _: &InputEvent, _, cx| cx.notify()).detach();
        let type_lines = cx.new(|cx| TextInput::new("", "WETOWL | {title} | {artist}", cx));
        cx.subscribe_in(&type_lines, window, |this: &mut WetOwl, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Changed | InputEvent::Submit) {
                let lines: Vec<String> = input.read(cx).text().split('|').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
                let mut d = lock(&this.desk);
                let spec = d.show_type3d();
                if spec.lines != lines {
                    d.show_edit(ShowEdit::Type3d(wo_deskcore::type3d::TypeSpec { lines, ..spec }));
                }
                cx.notify();
            }
        })
        .detach();
        SceneState {
            all: false,
            knobs: None,
            variants: None,
            stills: Stills::default(),
            shown: None,
            style: None,
            tier: None,
            duets: false,
            find,
            player: None,
            job: None,
            skins: vec![],
            watch: None,
            beat: 0.0,
            last: None,
            paused: false,
            speed: 1.0,
            look: MoveLook::Textured,
            mirror: false,
            model: 0,
            record_tempo: false,
            strips: HashMap::new(),
            view_pic: None,
            type_lines,
            posters: HashMap::new(),
        }
    }
}

/// A menu's choice on a square (or one look).
#[derive(Clone, PartialEq, Debug)]
pub enum SceneOp {
    Square(String, String, String, SquareDo),
    Look(String, SquareDo),
    Each(String, String),
    CopyFrom(String, String),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SceneDo(pub SceneOp);

impl WetOwl {
    pub fn on_scene_do(&mut self, a: &SceneDo, _: &mut Window, cx: &mut Context<Self>) {
        let mut d = lock(&self.desk);
        match a.0.clone() {
            SceneOp::Square(scene, style, ground, x) => d.show_edit(ShowEdit::Square(scene, style, ground, x)),
            SceneOp::Look(key, x) => d.show_edit(ShowEdit::Look(key, x)),
            SceneOp::CopyFrom(scene, other) => d.show_edit(ShowEdit::CopyFrom(scene, other)),
            SceneOp::Each(style, ground) => {
                drop(d);
                self.scene.variants = Some((style, ground, "none".into()));
                return cx.notify();
            }
        }
        drop(d);
        cx.notify();
    }

    /// The page's pictures let go (another scene, or back to the rotation).
    fn scene_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for img in self.scene.stills.clear() {
            cx.drop_image(img, Some(window));
        }
        self.scene.knobs = None;
        self.scene.variants = None;
    }
}

fn edit(desk: &SharedDesk, e: ShowEdit) {
    lock(desk).show_edit(e);
}

fn seg(id: &str, names: &[&str], chosen: Option<usize>, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&mut WetOwl, usize) + Clone + 'static) -> Div {
    div().flex().flex_wrap().gap(px(2.)).children(names.iter().enumerate().map(|(i, n)| {
        let pick = pick.clone();
        button(SharedString::from(format!("{id}-{i}")), n.to_string(), chosen == Some(i), LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            pick(this, i);
            cx.notify();
        }))
    }))
}

fn label(w: &str, t: &str, l: Look) -> Stateful<Div> {
    div().id(SharedString::from(format!("lbl-{w}"))).w(px(130.)).flex_none().tooltip(tip(t.to_owned())).child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))
}

fn ask_frame(cx: &mut Context<WetOwl>, ms: u64) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

pub fn room(this: &mut WetOwl, snap: &Snapshot, id: &str, l: Look, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let desk = this.desk.clone();
    let Some(page) = lock(&desk).show_scene(id, this.scene.all) else {
        this.show_scene = None;
        return div().into_any_element();
    };
    if this.scene.shown.as_deref() != Some(id) {
        this.scene_left(window, cx);
        this.scene.shown = Some(id.to_owned());
    }
    this.scene.stills.frame();
    let strength = lock(&desk).show_finish().strength;
    let pid = page.id.clone();
    let others = page.others.clone();
    let head_row = div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(button("scene-back", "‹ ROTATION", false, LIT, l).w(px(104.)).h(px(28.)).tooltip(tip("Back to every scene")).on_click(cx.listener(|this, _, window, cx| {
            this.show_scene = None;
            this.scene.shown = None;
            this.scene_left(window, cx);
            cx.notify();
        })))
        .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(page.name.clone()))
        .when(page.live, |d| d.child(div().flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded_full().bg(c(RED))).child(words("On now", 11., l.text))))
        .child(div().flex_1())
        .when(!page.world && !others.is_empty(), |d| {
            let pid = pid.clone();
            d.child(button("scene-copy", "COPY FROM ▾", false, LIT, l).w(px(124.)).h(px(28.)).tooltip(tip("Make it like another scene: its styles, its own backgrounds, masks and blends, the looks judged")).on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                let items = others.iter().map(|(oid, name)| Item::new(format!("Like {name}"), SceneDo(SceneOp::CopyFrom(pid.clone(), oid.clone())))).collect();
                menu::open(window, e.position, items, cx);
            }))
        })
        .child(button("scene-play", "▶ PLAY IT", true, LIT, l).w(px(96.)).h(px(28.)).tooltip(tip("One of its looks on the stage, held until you let go (on the LAND ON)")).on_click(cx.listener(move |this, _, _, cx| {
            edit(&this.desk, ShowEdit::PlayScene(pid.clone()));
            cx.notify();
        })));
    let mut body = div().flex().flex_col().gap(px(18.)).child(div().flex().flex_wrap().gap(px(28.)).child(styles(this, &page, l, cx)).child(rows(this, &page, l, cx)));
    if page.figure == "type3d" {
        body = body.child(crate::type3d::editor(this, l, cx));
    }
    if page.figure == "video" {
        body = body.child(crate::video::editor(this, l, cx));
    }
    if page.id == wo_deskcore::splat::SCENE {
        body = body.child(crate::splat::editor(this, l, cx));
    }
    if page.id == "sun" || page.id == "sun-day" {
        body = body.child(crate::splat::sun_editor(this, &page.id, l, cx));
    }
    body = body.child(looks_grid(this, &page, strength, l, cx));
    if page.dancers {
        let moves = lock(&desk).show_moves();
        let v = lock(&desk).stage();
        body = body
            .child(div().flex().flex_col().child(head("Who dances", "a name dances alone · one kept out of the mix never leads it", l)).child(crate::show::dancers_tab(&v, l, cx).max_w(px(620.))))
            .child(moves_list(this, snap, &moves, l, window, cx));
    }
    if page.working || this.scene.stills.waiting {
        ask_frame(cx, 40);
    }
    let modal = this.scene.variants.clone().and_then(|(s, g, f)| variants_modal(this, &page, &s, &g, &f, strength, l, cx));
    panel(l)
        .flex_1()
        .min_h_0()
        .relative()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .child(head_row)
        .children(page.said.clone().map(|s| div().text_size(px(12.)).text_color(c(l.muted)).child(s)))
        .child(div().id(SharedString::from(format!("scene-{id}"))).flex_1().min_h_0().overflow_y_scroll().child(body))
        .children(modal)
        .into_any_element()
}

/// How often; when it changes; its styles, with their knobs.
fn styles(this: &mut WetOwl, page: &ScenePage, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let pid = page.id.clone();
    let (d0, p0, p1) = (desk.clone(), pid.clone(), pid.clone());
    let mut col = div().flex_1().min_w(px(470.)).flex().flex_col().child(head("How often", "against the other scenes · the music says when", l)).child(level_row(2000, &page.level, false, l, cx, move |v| edit(&d0, ShowEdit::SceneLevel(p0.clone(), v)), move |this, e| {
        if let RowEdit::On(on) = e {
            edit(&this.desk, ShowEdit::SceneOn(p1.clone(), on));
        }
    }));
    if let Some(n) = &page.level.note {
        col = col.child(div().pl(px(18.)).text_size(px(11.5)).text_color(c(l.muted)).child(n.clone()));
    }
    let stays = [Some(4), None, Some(16), Some(32)];
    let turns = [2.0, 1.0, 0.5, 0.0];
    let (p2, p3) = (pid.clone(), pid.clone());
    col = col
        .child(head("When it changes", "a drop may still cut to another", l))
        .child(div().flex().items_center().h(px(32.)).child(label("Stays at least", "The bars it stays on before a new phrase may change it (the director's own: 8, a long one outlasts half a section too)", l)).child(seg("stay", &["4 bars", "8 · as ever", "16 bars", "32 bars"], stays.iter().position(|s| *s == page.stay).or(Some(1)), l, cx, move |this, i| edit(&this.desk, ShowEdit::Stay(p2.clone(), stays[i])))))
        .child(div().flex().items_center().h(px(32.)).child(label("Its look changes", "How often its style, background and blend change while it is on: never keeps the look it came on with", l)).child(seg("turn", &["Often", "As ever", "Seldom", "Never"], turns.iter().position(|k| (k - page.turn).abs() < 1e-6), l, cx, move |this, i| edit(&this.desk, ShowEdit::Turn(p3.clone(), turns[i])))));
    if page.styles.is_empty() {
        return col;
    }
    col = col.child(head("Styles", "how it is drawn · of its time", l));
    for (i, s) in page.styles.iter().enumerate() {
        let (d, p, k) = (desk.clone(), pid.clone(), s.row.key.clone());
        let (p2, k2) = (pid.clone(), s.row.key.clone());
        let open = this.scene.knobs.as_deref() == Some(s.row.key.as_str());
        let k3 = s.row.key.clone();
        col = col.child(
            div()
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().flex().child(level_row(2010 + i as u32, &s.row, false, l, cx, move |v| edit(&d, ShowEdit::InLevel(p.clone(), "style".into(), k.clone(), v)), move |this, e| {
                    if let RowEdit::On(on) = e {
                        edit(&this.desk, ShowEdit::InOn(p2.clone(), "style".into(), k2.clone(), on));
                    }
                }).flex_1()))
                .when(s.knobs.is_empty(), |d| d.child(div().w(px(28.)).flex_none()))
                .when(!s.knobs.is_empty(), |d| {
                    d.child(button(("knobs", i), "⚙", open, LIT, l).w(px(28.)).h(px(24.)).tooltip(tip("Its knobs")).on_click(cx.listener(move |this, _, _, cx| {
                        this.scene.knobs = if open { None } else { Some(k3.clone()) };
                        cx.notify();
                    })))
                }),
        );
        if open && !s.knobs.is_empty() {
            col = col.child(div().pl(px(40.)).py(px(4.)).child(tune_knobs(&desk, &s.knobs, 2100 + i as u32 * 10, l)));
        }
    }
    col
}

/// The backgrounds, masks, blends and effects, as every scene's or its own; the camera.
fn rows(this: &mut WetOwl, page: &ScenePage, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let desk = this.desk.clone();
    let mut col = div().flex_1().min_w(px(470.)).flex().flex_col();
    for (k, o) in page.shared.iter().enumerate() {
        let (pid, axis) = (page.id.clone(), o.axis.clone());
        col = col.child(head(&o.title, &o.hint, l).child(div().flex_1()).child(seg(&format!("own-{k}"), &["As everywhere", "Its own"], Some(o.own as usize), l, cx, move |this, i| edit(&this.desk, ShowEdit::Own(pid.clone(), axis.clone(), i == 1))).flex_none().flex_nowrap()));
        if !o.own {
            col = col.child(div().pb(px(10.)).text_size(px(12.)).text_color(c(mix(l.text, l.panel, 0.2))).child(o.summary.clone()));
            continue;
        }
        for (i, row) in o.rows.iter().enumerate() {
            let (d, p, a, key) = (desk.clone(), page.id.clone(), o.axis.clone(), row.key.clone());
            let (p2, a2, key2) = (page.id.clone(), o.axis.clone(), row.key.clone());
            col = col.child(level_row(2200 + (k * 50 + i) as u32, row, false, l, cx, move |v| edit(&d, ShowEdit::InLevel(p.clone(), a.clone(), key.clone(), v)), move |this, e| {
                if let RowEdit::On(on) = e {
                    edit(&this.desk, ShowEdit::InOn(p2.clone(), a2.clone(), key2.clone(), on));
                }
            }));
        }
    }
    if !page.shots.is_empty() {
        col = col.child(head("Camera", "how it is framed at each cut, while it is on", l));
        for (i, row) in page.shots.iter().enumerate() {
            let (d, p, key) = (desk.clone(), page.id.clone(), row.key.clone());
            let (p2, key2) = (page.id.clone(), row.key.clone());
            col = col.child(level_row(2500 + i as u32, row, false, l, cx, move |v| edit(&d, ShowEdit::InLevel(p.clone(), "shot".into(), key.clone(), v)), move |this, e| {
                if let RowEdit::On(on) = e {
                    edit(&this.desk, ShowEdit::InOn(p2.clone(), "shot".into(), key2.clone(), on));
                }
            }));
        }
    }
    col
}

/// A square's right-click menu: play it, less, more, never, as it was, let it come however it
/// measured, measured again, each mask and blend (not for one look).
fn square_menu(sq: &Square, one: bool, op: impl Fn(SquareDo) -> SceneOp, each: Option<SceneOp>) -> Vec<Item> {
    let mut items = vec![Item::new(format!("Play it now — {}", sq.words), SceneDo(op(SquareDo::Play))), Item::Separator];
    let now = sq.cell.map(|c| format!(" — now {}", level_word(c))).unwrap_or_default();
    items.push(Item::new(format!("Less (×½){now}"), SceneDo(op(SquareDo::Less))).enabled(!sq.levels_off));
    items.push(Item::new("More (×2)", SceneDo(op(SquareDo::More))).enabled(!sq.levels_off));
    items.push(Item::new("Never", SceneDo(op(SquareDo::Never))).enabled(!sq.levels_off && !sq.never));
    if sq.cell.is_some() || sq.never || sq.some_never || sq.allowed {
        items.push(Item::new("As it was: the levels alone", SceneDo(op(SquareDo::Back))));
    }
    if !sq.allowed && (sq.cut || sq.some_cut) {
        items.push(Item::new("Let it come however it measured", SceneDo(op(SquareDo::Allow))));
    }
    if sq.allowed {
        items.push(Item::new("Measured again: the ugly ones out", SceneDo(op(SquareDo::Measure))));
    }
    if let (false, Some(e)) = (one, each) {
        items.push(Item::Separator);
        items.push(Item::new(if sq.ground == "own" { "Each effect…" } else { "Each mask, blend and effect…" }, SceneDo(e)));
    }
    items
}

/// One square: its picture, its share, its marks; a click does `tap`, a right click its menu.
#[allow(clippy::too_many_arguments)]
fn square(this: &mut WetOwl, id: SharedString, figure: &str, sq: &Square, strength: f64, w: f32, l: Look, tap: SceneOp, items: impl Fn() -> Vec<Item> + 'static, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let h = w * 9.0 / 16.0;
    let pic = Stills::has(figure, &sq.style).then(|| {
        let key = StillKey { figure: figure.to_owned(), style: sq.style.clone(), ground: sq.ground.clone(), mask: sq.mask.clone(), mix: sq.mix.clone(), strength: (strength * 100.0).round().clamp(0.0, 100.0) as u8 };
        this.scene.stills.get(&key)
    });
    let k = if sq.dead() { 0.18 } else if sq.cut { 0.45 } else { 1.0 };
    let badge = |s: String, lit: bool| div().px(px(3.)).rounded(px(3.)).bg(c_a(0, 0.75)).text_size(px(9.5)).text_color(c(if lit { RED } else { l.text })).child(s);
    let mut t = vec![sq.words.clone()];
    t.extend(sq.note.clone());
    if sq.levels_off {
        t.push("off by its levels (the style or the background)".into());
    }
    if sq.never {
        t.push("never: yours — a click lets it come".into());
    }
    if sq.some_never {
        t.push("some of its masks and blends never".into());
    }
    if sq.cut {
        t.push("cut by the measuring — a click lets it come however it measured".into());
    }
    if sq.some_cut {
        t.push("some of its masks and blends cut by the measuring".into());
    }
    if let Some(cl) = sq.cell {
        t.push(format!("{} by your hand", level_word(cl)));
    }
    if sq.allowed {
        t.push("comes however it measured".into());
    }
    if sq.skipped > 0 {
        t.push(format!("skipped with NEXT {}×", sq.skipped));
    }
    if !sq.here {
        t.push("not here now (no MilkDrop, no cover): nothing of it comes now".into());
    } else if !sq.dead() {
        t.push(format!("{} of the scene's time", share_word(sq.share)));
    }
    t.push(format!("a click: {} · a right click: more", if sq.dead() || sq.cut { "let it come" } else { "never" }));
    let dim = sq.dead() || sq.cut || !sq.here;
    let ticks = (sq.skipped > 0).then(|| format!("{}{}", "ı".repeat(sq.skipped.min(5) as usize), if sq.skipped > 5 { "+" } else { "" }));
    div()
        .id(id)
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .p(px(2.))
        .rounded(px(5.))
        .bg(c_a(0xffffff, 0.03))
        .border(px(if sq.live { 1.5 } else { 1. }))
        .border_color(if sq.live { c(RED) } else { c_a(0xffffff, 0.07) })
        .cursor_pointer()
        .hover(|s| s.bg(c_a(0xffffff, 0.06)))
        .tooltip(tip(t.join("\n")))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(h - 4.))
                .rounded(px(3.))
                .overflow_hidden()
                .bg(c(0))
                .flex()
                .items_center()
                .justify_center()
                .child(match pic {
                    Some(Some(p)) => gpui::img(p).size_full().opacity(k).into_any_element(),
                    Some(None) => div().into_any_element(),
                    None => words("on the stage only", 10., l.muted).into_any_element(),
                })
                .when(sq.cut, |d| d.child(div().absolute().inset_0().bg(c_a(0xffffff, 0.06))))
                .when(sq.never, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().text_size(px(24.)).text_color(c(RED)).child("✕")))
                .when_some(sq.cell.filter(|cl| (cl - 1.0).abs() > 1e-6), |d, cl| d.child(div().absolute().right(px(2.)).top(px(2.)).child(badge(level_word(cl), true))))
                .when(sq.some_never, |d| d.child(div().absolute().left(px(2.)).top(px(2.)).child(badge("part ✕".into(), false))))
                .when(sq.allowed, |d| d.child(div().absolute().left(px(2.)).bottom(px(2.)).child(badge("allowed".into(), false))))
                .when(sq.live, |d| d.child(div().absolute().right(px(5.)).bottom(px(5.)).size(px(8.)).rounded_full().bg(c(RED)))),
        )
        .child(div().h(px(16.)).flex().items_center().px(px(2.)).child(words(sq.word(), 10.5, if dim { l.muted } else { l.text }).font_family(MONO)).child(div().flex_1()).children(ticks.map(|t| words(t, 10.5, l.muted))))
        .on_click(cx.listener(move |this, _, window, cx| this.on_scene_do(&SceneDo(tap.clone()), window, cx)))
        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| menu::open(window, e.position, items(), cx))
}

/// The grid of its looks: its styles down, the backgrounds across.
fn looks_grid(this: &mut WetOwl, page: &ScenePage, strength: f64, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let g = &page.grid;
    let hint = if page.world { "each style a world of its own · a click: never, or back" } else { "style × background, blended the stage's way · a click: never, or back · a right click: less, more, each mask and blend" };
    let cw = 150.0;
    let mut grid = div().flex().flex_col().gap(px(4.)).child(div().flex().gap(px(4.)).child(div().w(px(96.)).flex_none()).children(g.grounds.iter().map(|(_, name, on, here)| {
        div().w(px(cw)).flex_none().truncate().text_size(px(11.)).text_color(c(if !on { mix(l.muted, l.panel, 0.4) } else if *here { l.text } else { l.muted })).child(name.clone())
    })));
    for (si, ((style, name, on), row)) in g.styles.iter().zip(&g.rows).enumerate() {
        let mut line = div().flex().items_center().gap(px(4.)).child(div().w(px(96.)).flex_none().truncate().text_size(px(12.5)).text_color(c(if *on { l.text } else { l.muted })).child(name.clone()));
        for (gi, sq) in row.iter().enumerate() {
            let (pid, st, gr) = (page.id.clone(), style.clone(), sq.ground.clone());
            let tap = SceneOp::Square(pid.clone(), st.clone(), gr.clone(), SquareDo::Tap);
            let (sq2, world) = (sq.clone(), page.world);
            let items = move || square_menu(&sq2, world, |d| SceneOp::Square(pid.clone(), st.clone(), gr.clone(), d), Some(SceneOp::Each(st.clone(), gr.clone())));
            line = line.child(square(this, SharedString::from(format!("sq-{si}-{gi}")), &page.figure, sq, strength, cw, l, tap, items, cx));
        }
        grid = grid.child(line);
    }
    let all_btn = (g.hidden > 0 || g.all).then(|| {
        let w = if g.all { "Only the styles and backgrounds that are on".to_owned() } else { format!("The {} styles and backgrounds that are off too", g.hidden) };
        let all = g.all;
        button("grid-all", w, false, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            this.scene.all = !all;
            cx.notify();
        }))
    });
    let legend = div().flex().flex_wrap().gap(px(16.)).children([("✕", "never (yours)"), ("▨", "cut by the measuring"), ("×½", "less / more (yours)"), ("ııı", "skipped with NEXT"), ("●", "on the stage now")].map(|(m, w)| {
        div().flex().gap(px(5.)).child(words(m, 11., if m == "●" || m == "✕" { RED } else { l.muted })).child(words(w, 11., mix(l.muted, l.panel, 0.3)))
    }));
    div().flex().flex_col().gap(px(8.)).child(head("Its looks", hint, l)).child(div().id("looks-grid").overflow_x_scroll().child(grid)).children(all_btn).child(legend)
}

/// One square's masks and blends under an effect (a world's: its effects), each judged alone.
#[allow(clippy::too_many_arguments)]
fn variants_modal(this: &mut WetOwl, page: &ScenePage, style: &str, ground: &str, fx: &str, strength: f64, l: Look, cx: &mut Context<WetOwl>) -> Option<Stateful<Div>> {
    let Some(v) = lock(&this.desk).show_variants(&page.id, style, ground, fx) else {
        this.scene.variants = None;
        return None;
    };
    let cw = 132.0;
    let fxs = (!v.world).then(|| {
        div().flex().items_start().child(div().w(px(90.)).flex_none().pt(px(4.)).child(words("EFFECT", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))).child(div().flex_1().flex().flex_wrap().gap(px(6.)).children(v.fxs.iter().enumerate().map(|(i, (key, name, share, on))| {
            let key = key.clone();
            button(("vfx", i), format!("{name} {}", share_word(*share)), key == fx, LIT, l).px(px(8.)).h(px(22.)).when(!on && key != fx, |b| b.opacity(0.5)).tooltip(tip("The masks and blends under this effect (its share of the scene's time with this style on this background)")).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(s) = &mut this.scene.variants {
                    s.2 = key.clone();
                }
                cx.notify();
            }))
        })))
    });
    let mut grid = div().flex().flex_col().gap(px(6.));
    if !v.world {
        grid = grid.child(div().flex().gap(px(6.)).child(div().w(px(84.)).flex_none()).children(v.mixes.iter().map(|(_, n)| div().w(px(cw)).truncate().text_size(px(11.)).child(n.clone()))));
    }
    for (ri, row) in v.rows.iter().enumerate() {
        let lab = if v.world { String::new() } else { v.masks.get(ri).map(|m| m.1.clone()).unwrap_or_default() };
        let mut line = div().flex().items_center().gap(px(6.)).child(div().w(px(84.)).flex_none().truncate().text_size(px(11.5)).child(lab));
        for (ci, sq) in row.iter().enumerate() {
            let key = sq.key.clone();
            let sq2 = sq.clone();
            let items = move || square_menu(&sq2, true, |d| SceneOp::Look(key.clone(), d), None);
            let cell = square(this, SharedString::from(format!("var-{ri}-{ci}")), &page.figure, sq, strength, cw, l, SceneOp::Look(sq.key.clone(), SquareDo::Tap), items, cx);
            line = line.child(if v.world { div().flex().flex_col().child(words(v.fxs.get(ci).map(|f| f.1.clone()).unwrap_or_default(), 10.5, l.muted)).child(cell).into_any_element() } else { cell.into_any_element() });
        }
        grid = grid.child(line);
    }
    Some(
        div()
            .id("variants-scrim")
            // over the controls: their glass (drawn above the app) left out meanwhile
            .child(lumen_ui::glass::occluder())
            .absolute()
            .inset_0()
            .bg(c_a(0, 0.6))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.scene.variants = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("variants")
                    .occlude()
                    .max_w(gpui::relative(0.95))
                    .max_h(gpui::relative(0.95))
                    .overflow_y_scroll()
                    .p(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(10.))
                    .bg(c(l.panel))
                    .border_1()
                    .border_color(c(l.line))
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(v.title.clone()))
                    .child(words(if v.world { "each effect · a click: never, or back · a right click: less, more, play it" } else { "each mask and blend under the effect picked · a click: never, or back · a right click: less, more, play it" }, 12., l.muted))
                    .children(fxs)
                    .child(grid)
                    .child(div().flex().justify_end().child(button("variants-done", "DONE", false, LIT, l).w(px(90.)).h(px(28.)).on_click(cx.listener(|this, _, _, cx| {
                        this.scene.variants = None;
                        cx.notify();
                    })))),
            ),
    )
}

/// RGBA (straight) to a GPU picture.
fn image_of(w: u32, h: u32, mut px: Vec<u8>) -> Option<Arc<RenderImage>> {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(w, h, px)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// The dancers' moves: every one of the bank — switched off, starred, asked for.
fn moves_list(this: &mut WetOwl, snap: &Snapshot, m: &MovesView, l: Look, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let mut col = div().flex().flex_col().gap(px(8.)).child(head("The moves", "the switch keeps one out of the dancing · the star: danced more · ▷: the lead on the stage dances it next", l));
    if !m.found {
        return col.child(words("The dancers are not here (their folder beside the Desk)", 12., l.muted));
    }
    // the dancers read once, on a thread (a few megabytes and their skins)
    if this.scene.player.is_none() && this.scene.job.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let pl = MovePlayer::load().map(Arc::new);
            let skins = pl.as_ref().map(|p| (0..p.models().len()).map(|k| p.skin(k)).collect()).unwrap_or_default();
            let _ = tx.send((pl, skins));
        });
        this.scene.job = Some(rx);
    }
    if let Some(rx) = &this.scene.job {
        match rx.try_recv() {
            Ok((pl, skins)) => {
                this.scene.player = Some(pl);
                this.scene.skins = skins;
                this.scene.job = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ask_frame(cx, 50),
            Err(_) => this.scene.job = None,
        }
    }
    let player = this.scene.player.clone().flatten();
    if player.is_none() && this.scene.job.is_some() {
        col = col.child(words("Reading the dancers…", 12., l.muted));
    }
    if let Some(pl) = &player {
        col = col.child(viewer(this, snap, m, pl, l, window, cx));
    }
    // the filters
    let mut styles: Vec<String> = m.moves.iter().map(|mv| mv.style.clone()).collect();
    styles.sort_unstable();
    styles.dedup();
    let su = &this.scene;
    let filt = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .child(button("mv-style-all", "All", su.style.is_none(), LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
            this.scene.style = None;
            cx.notify();
        })))
        .children(styles.iter().enumerate().map(|(i, s)| {
            let s = s.clone();
            button(("mv-style", i), s.clone(), su.style.as_deref() == Some(&s), LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                this.scene.style = if this.scene.style.as_deref() == Some(&s) { None } else { Some(s.clone()) };
                cx.notify();
            }))
        }))
        .child(div().w(px(10.)))
        .children(["low", "mid", "high"].into_iter().map(|t| {
            button(SharedString::from(format!("mv-tier-{t}")), t, su.tier.as_deref() == Some(t), LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                this.scene.tier = if this.scene.tier.as_deref() == Some(t) { None } else { Some(t.into()) };
                cx.notify();
            }))
        }))
        .child(div().w(px(10.)))
        .child(button("mv-duets", "duets", su.duets, LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
            this.scene.duets = !this.scene.duets;
            cx.notify();
        })))
        .child(div().w(px(150.)).h(px(26.)).child(su.find.clone()));
    let off = m.moves.iter().filter(|mv| !mv.on).count();
    let stars = m.moves.iter().filter(|mv| mv.star).count();
    let find = su.find.read(cx).text().trim().to_string();
    let shown: Vec<&wo_deskcore::MoveRow> = m
        .moves
        .iter()
        .filter(|mv| su.style.as_deref().is_none_or(|s| mv.style == s))
        .filter(|mv| su.tier.as_deref().is_none_or(|t| mv.tier == t))
        .filter(|mv| !su.duets || mv.duo.is_some())
        .filter(|mv| find.is_empty() || mv.id.contains(&find))
        .collect();
    col = col.child(filt).child(words(format!("{} moves · {off} off · {stars} starred", m.moves.len()), 12., l.muted));
    // the strips: a few made a frame
    let mut made = 0;
    let model = this.scene.model;
    if let Some(pl) = &player {
        for mv in &shown {
            let key = (model, mv.id.clone());
            if made >= 3 {
                break;
            }
            if !this.scene.strips.contains_key(&key) {
                made += 1;
                let px = pl.strip(model, &mv.id, STRIP_N, STRIP_W, STRIP_H);
                if let Some(img) = image_of(STRIP_N as u32 * STRIP_W, STRIP_H, px) {
                    this.scene.strips.insert(key, img);
                }
            }
        }
        if made >= 3 {
            ask_frame(cx, 16);
        }
    }
    let watch = this.scene.watch.clone();
    let asked = m.asked.clone();
    let list = div().flex().flex_wrap().gap_x(px(24.)).children(shown.iter().map(|mv| {
        let strip = this.scene.strips.get(&(model, mv.id.clone())).cloned();
        let (id1, id2, id3, id4) = (mv.id.clone(), mv.id.clone(), mv.id.clone(), mv.id.clone());
        let (on, star) = (mv.on, mv.star);
        let is_asked = asked.as_deref() == Some(mv.id.as_str());
        let meta = format!("{} · {} · {:.0} bpm · {} beats · {:.1}{}", mv.style, mv.tier, mv.bpm, mv.beats, mv.energy, mv.duo.as_ref().map(|d| format!(" · duet {d} {}", if mv.lead { "lead" } else { "partner" })).unwrap_or_default());
        div()
            .id(SharedString::from(format!("mv-{}", mv.id)))
            .w(px(520.))
            .h(px(50.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(4.))
            .rounded(px(4.))
            .when(watch.as_deref() == Some(mv.id.as_str()), |d| d.bg(c_a(0xffffff, 0.05)))
            .child(div().w(px(STRIP_N as f32 * STRIP_W as f32)).h(px(STRIP_H as f32)).flex_none().children(strip.map(|s| gpui::img(s).size_full().opacity(if on { 1.0 } else { 0.35 }))))
            .child(
                div()
                    .id(SharedString::from(format!("mv-watch-{}", mv.id)))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .tooltip(tip("Watch it above"))
                    .child(div().truncate().font_family(MONO).text_size(px(12.5)).text_color(c(if on { l.text } else { l.muted })).child(mv.id.clone()))
                    .child(div().truncate().text_size(px(11.)).text_color(c(mix(l.muted, l.panel, 0.2))).child(meta))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scene.watch = Some(id1.clone());
                        this.scene.beat = 0.0;
                        cx.notify();
                    })),
            )
            .child(button(SharedString::from(format!("mv-ask-{}", mv.id)), "▷", is_asked, LIT, l).w(px(28.)).h(px(24.)).tooltip(tip(if is_asked { "Asked for: the lead dances it at the next slot" } else { "The lead on the stage dances it at the next slot" })).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::Audition(id2.clone()));
                cx.notify();
            })))
            .child(button(SharedString::from(format!("mv-star-{}", mv.id)), if star { "♥" } else { "♡" }, star, LIT, l).w(px(28.)).h(px(24.)).tooltip(tip(if star { "A favourite — plain again" } else { "A favourite: danced more" })).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::MoveStar(id3.clone(), !star));
                cx.notify();
            })))
            .child(button(SharedString::from(format!("mv-on-{}", mv.id)), if on { "On" } else { "Off" }, on, LIT, l).w(px(46.)).h(px(20.)).tooltip(tip(if on { "On: may be danced — click: never" } else { "Off: never danced — click: back" })).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::MoveOn(id4.clone(), !on));
                cx.notify();
            })))
    }));
    col.child(list)
}

/// One body's triangles drawn into `px` (`w`×`h` RGBA): its skin (or chrome, or white), lit.
fn raster(px: &mut [u8], w: u32, h: u32, b: &wo_deskcore::move_player::Body, look: MoveLook, skin: Option<&(u32, u32, Vec<u8>)>) {
    let edge = |a: [f32; 2], b: [f32; 2], x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    for t in b.tris.chunks_exact(3) {
        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let p = [b.at[i0], b.at[i1], b.at[i2]];
        let area = edge(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-6 {
            continue;
        }
        let min_x = p.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as i64;
        let max_x = p.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().min(w as f32 - 1.0) as i64;
        let min_y = p.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as i64;
        let max_y = p.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().min(h as f32 - 1.0) as i64;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let (e0, e1, e2) = (edge(p[1], p[2], fx, fy) / area, edge(p[2], p[0], fx, fy) / area, edge(p[0], p[1], fx, fy) / area);
                if e0 < 0.0 || e1 < 0.0 || e2 < 0.0 {
                    continue;
                }
                let li = b.light[i0] * e0 + b.light[i1] * e1 + b.light[i2] * e2;
                let col: [f32; 3] = match look {
                    MoveLook::Textured => {
                        let k = (0.4 + 0.6 * li).min(1.0);
                        match skin {
                            Some((sw, sh, s)) => {
                                let u = b.uv[i0][0] * e0 + b.uv[i1][0] * e1 + b.uv[i2][0] * e2;
                                let v = b.uv[i0][1] * e0 + b.uv[i1][1] * e1 + b.uv[i2][1] * e2;
                                let sx = ((u.clamp(0.0, 1.0) * *sw as f32) as u32).min(sw - 1);
                                let sy = ((v.clamp(0.0, 1.0) * *sh as f32) as u32).min(sh - 1);
                                let j = ((sy * sw + sx) * 4) as usize;
                                [s[j] as f32 * k, s[j + 1] as f32 * k, s[j + 2] as f32 * k]
                            }
                            None => [255.0 * k; 3],
                        }
                    }
                    MoveLook::Chrome => {
                        let k = 0.12 + 0.88 * li.powi(3);
                        [k * 215.0, k * 228.0, k * 255.0]
                    }
                    MoveLook::Silhouette => [225.0; 3],
                };
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                px[i] = col[0] as u8;
                px[i + 1] = col[1] as u8;
                px[i + 2] = col[2] as u8;
                px[i + 3] = 255;
            }
        }
    }
}

/// The move watched: played on its own, square on, as the controls say; its facts and its
/// say beside.
fn viewer(this: &mut WetOwl, snap: &Snapshot, m: &MovesView, pl: &MovePlayer, l: Look, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let su = &mut this.scene;
    let id = su.watch.clone().filter(|w| m.moves.iter().any(|mv| mv.id == *w)).or_else(|| m.moves.iter().find(|mv| mv.on).map(|mv| mv.id.clone()));
    let Some(id) = id else { return div() };
    let Some(facts) = pl.facts(&id) else { return div() };
    let mv = m.moves.iter().find(|x| x.id == id).cloned();
    let tempo = snap.decks.iter().any(|d| d.playing).then_some(snap.master_bpm);
    let bpm = match tempo.filter(|_| su.record_tempo) {
        Some(mut b) => {
            while b > facts.bpm * 1.45 {
                b /= 2.0;
            }
            while b < facts.bpm / 1.45 {
                b *= 2.0;
            }
            b
        }
        None => facts.bpm,
    };
    let now = Instant::now();
    let dt = su.last.map_or(0.0, |t| now.duration_since(t).as_secs_f64().min(0.1));
    su.last = Some(now);
    if !su.paused {
        su.beat = (su.beat + dt * bpm / 60.0 * su.speed) % facts.beats.max(1) as f64;
        ask_frame(cx, 16);
    }
    // the picture, drawn here
    let (w, h) = VIEW;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for p in buf.chunks_exact_mut(4) {
        p.copy_from_slice(&[12, 12, 16, 255]);
    }
    for b in pl.bodies(su.model, &id, su.beat, su.mirror, w as f32, h as f32) {
        raster(&mut buf, w, h, &b, su.look, su.skins.get(b.model).and_then(Option::as_ref));
    }
    if let Some(img) = image_of(w, h, buf)
        && let Some(old) = su.view_pic.replace(img)
    {
        cx.drop_image(old, Some(window));
    }
    let pic = su.view_pic.clone();
    let names: Vec<String> = pl.models().into_iter().map(|(_, n)| n).collect();
    let speeds = [0.5, 1.0, 2.0];
    let looks = [MoveLook::Textured, MoveLook::Chrome, MoveLook::Silhouette];
    let (paused, speed, look, mirror, model, rt) = (su.paused, su.speed, su.look, su.mirror, su.model, su.record_tempo);
    let lab = |w: &str| div().w(px(70.)).flex_none().child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD));
    let say = mv.map(|mv| {
        let is_asked = m.asked.as_deref() == Some(mv.id.as_str());
        let (i1, i2, i3) = (mv.id.clone(), mv.id.clone(), mv.id.clone());
        let (star, on) = (mv.star, mv.on);
        div()
            .flex()
            .gap(px(8.))
            .child(button("mv-view-ask", if is_asked { "▶ ASKED FOR" } else { "▶ ON THE STAGE" }, is_asked, LIT, l).w(px(150.)).h(px(28.)).tooltip(tip("The lead on the stage dances it at the next slot")).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::Audition(i1.clone()));
                cx.notify();
            })))
            .child(button("mv-view-star", if star { "♥ A FAVOURITE" } else { "♡ FAVOURITE" }, star, LIT, l).w(px(130.)).h(px(28.)).tooltip(tip("A favourite is danced more")).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::MoveStar(i2.clone(), !star));
                cx.notify();
            })))
            .child(button("mv-view-on", if on { "DANCED" } else { "NEVER" }, on, if on { LIT } else { RED }, l).w(px(80.)).h(px(28.)).tooltip(tip("Whether the dancers may dance it")).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::MoveOn(i3.clone(), !on));
                cx.notify();
            })))
    });
    let meta = m.moves.iter().find(|x| x.id == id).map(|mv| format!("{} · {} tier · {:.0} bpm · {} beats · energy {:.1}{}", mv.style, mv.tier, mv.bpm, mv.beats, mv.energy, mv.duo.as_ref().map(|d| format!(" · duet {d}, the {}", if mv.lead { "lead" } else { "partner" })).unwrap_or_default()));
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    div()
        .flex()
        .gap(px(18.))
        .child(div().relative().w(px(w as f32)).h(px(h as f32)).flex_none().rounded(px(6.)).overflow_hidden().children(pic.map(|p| gpui::img(p).size_full())).child(div().absolute().left(px(10.)).bottom(px(6.)).child(words(format!("beat {:.1} / {}", su.beat + 1.0, facts.beats), 10.5, l.muted).font_family(MONO))))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_size(px(16.)).font_family(MONO).child(id.clone()))
                .children(meta.map(|w| words(w, 11.5, mix(l.text, l.panel, 0.2))))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(lab("Play"))
                        .child(button("mv-pause", if paused { "▶" } else { "❚❚" }, false, LIT, l).w(px(34.)).h(px(26.)).on_click(cx.listener(|this, _, _, cx| {
                            this.scene.paused = !this.scene.paused;
                            cx.notify();
                        })))
                        .child(seg("mv-speed", &["×½", "×1", "×2"], speeds.iter().position(|s| *s == speed), l, cx, move |this, i| this.scene.speed = speeds[i]))
                        .child(button("mv-tempo", "Record's tempo", rt && tempo.is_some(), LIT, l).px(px(10.)).h(px(24.)).when(tempo.is_none(), |b| b.opacity(0.5)).tooltip(tip(if tempo.is_some() { "Danced at the record's tempo (half or double time where far off)" } else { "Nothing plays: the move's own tempo" })).on_click(cx.listener(|this, _, _, cx| {
                            this.scene.record_tempo = !this.scene.record_tempo;
                            cx.notify();
                        }))),
                )
                .child(div().flex().items_center().gap(px(8.)).child(lab("Drawn")).child(seg("mv-look", &["Skin", "Chrome", "Silhouette"], looks.iter().position(|x| *x == look), l, cx, move |this, i| this.scene.look = looks[i])).child(button("mv-mirror", "Mirrored", mirror, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
                    this.scene.mirror = !this.scene.mirror;
                    cx.notify();
                }))))
                .child(div().flex().items_center().gap(px(8.)).child(lab("Dancer")).child(seg("mv-model", &name_refs, Some(model), l, cx, |this, i| {
                    this.scene.model = i;
                })))
                .children(say)
                .child(words("A strip below: a click watches that move here", 11., mix(l.muted, l.panel, 0.3))),
        )
}
