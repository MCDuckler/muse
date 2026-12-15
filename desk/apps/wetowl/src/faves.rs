//! The SHOW room's favourites and sets: the favourites as a grid of their pictures (newest
//! or best first, the fewest stars to show, one scene's); a click puts one on the stage,
//! held (again: let go), ◀ ▶ step through them, the stars under each rate it, a right click
//! names or forgets it; the sets as chips, this Desk's and the shared ones, with SAVE, SAVE
//! AS and their menu; a name asked for in a small window of its own.
//! apps/wetowl-desk/src/faves.rs, ported.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Context, Focusable, Div, Entity, FontWeight, MouseButton, MouseDownEvent, RenderImage, SharedString, Stateful, Window, div, prelude::*, px};
use lumen_ui::controls::tip;
use lumen_ui::input::{InputEvent, TextInput};
use lumen_ui::menu::{self, Item};
use wo_deskcore::{FaveEdit, FaveRow, SetEdit, ShowEdit, ShowHand};

use crate::booth::{LIT, Look, button, panel, words};
use crate::paint::{MONO, c, c_a, mix};
use crate::{WetOwl, lock};

const HOT: u32 = 0xFF5A4E;
const STAR: u32 = 0xF5C44A;

/// What a name is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptFor {
    SaveAs,
    RenameSet(String),
    RenameFave(String),
}

/// The favourites room's own state, and the name asked for.
pub struct FavesState {
    /// The most stars first (else the newest).
    best: bool,
    /// The fewest stars shown (0: all, the unrated too).
    least: u8,
    scene: Option<String>,
    /// The pictures read so far (None: none there).
    pics: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    pub prompt: Option<(PromptFor, String, String)>,
    pub field: Entity<TextInput>,
}

impl FavesState {
    pub fn new(window: &mut Window, cx: &mut Context<WetOwl>) -> Self {
        let field = cx.new(|cx| TextInput::new("", "Name", cx));
        cx.subscribe_in(&field, window, |this: &mut WetOwl, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Submit => this.prompt_done(true, cx),
            InputEvent::Cancel => this.prompt_done(false, cx),
            _ => cx.notify(),
        })
        .detach();
        FavesState { best: false, least: 0, scene: None, pics: HashMap::new(), prompt: None, field }
    }
}

/// A menu's choice on the favourites and the sets.
#[derive(Clone, PartialEq, Debug)]
pub enum FaveOp {
    NameFave(String, String),
    ForgetFave(String),
    RenameSet(String, String),
    Share(String),
    Unshare(String),
    ForgetSet(String),
    Reload,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct FaveDo(pub FaveOp);

impl WetOwl {
    pub fn on_fave_do(&mut self, a: &FaveDo, window: &mut Window, cx: &mut Context<Self>) {
        let edit = |this: &mut WetOwl, e: ShowEdit| lock(&this.desk).show_edit(e);
        match a.0.clone() {
            FaveOp::NameFave(id, title) => self.ask(PromptFor::RenameFave(id), "Name it", "A name of your own for this favourite", &title, window, cx),
            FaveOp::ForgetFave(id) => edit(self, ShowEdit::Fave(FaveEdit::Forget(id))),
            FaveOp::RenameSet(id, name) => self.ask(PromptFor::RenameSet(id), "Rename", "", &name, window, cx),
            FaveOp::Share(id) => edit(self, ShowEdit::Set(SetEdit::Share(id))),
            FaveOp::Unshare(id) => edit(self, ShowEdit::Set(SetEdit::Unshare(id))),
            FaveOp::ForgetSet(id) => edit(self, ShowEdit::Set(SetEdit::Forget(id))),
            FaveOp::Reload => edit(self, ShowEdit::Set(SetEdit::Reload)),
        }
        cx.notify();
    }

    fn ask(&mut self, what: PromptFor, title: &str, hint: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.faves.prompt = Some((what, title.to_owned(), hint.to_owned()));
        let text = text.to_owned();
        self.faves.field.update(cx, |f, cx| f.set_text(text, cx));
        let fh = self.faves.field.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
        cx.notify();
    }

    fn prompt_done(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some((what, _, _)) = self.faves.prompt.take() else { return };
        let name = self.faves.field.read(cx).text().trim().to_owned();
        if keep && !name.is_empty() {
            lock(&self.desk).show_edit(match what {
                PromptFor::SaveAs => ShowEdit::Set(SetEdit::SaveAs(name)),
                PromptFor::RenameSet(id) => ShowEdit::Set(SetEdit::Rename(id, name)),
                PromptFor::RenameFave(id) => ShowEdit::Fave(FaveEdit::Rename(id, name)),
            });
        }
        cx.notify();
    }
}

/// Five stars, `n` lit: a click on one rates it so (on the one lit last: none).
pub fn stars(id: &str, n: u8, size: f32, cx: &mut Context<WetOwl>, rate: impl Fn(&mut WetOwl, u8) + Clone + 'static) -> Div {
    div().flex().gap(px(1.)).children((1..=5u8).map(|k| {
        let rate = rate.clone();
        div()
            .id(SharedString::from(format!("star-{id}-{k}")))
            .cursor_pointer()
            .text_size(px(size))
            .text_color(if k <= n { c(STAR) } else { c_a(0xffffff, 0.3) })
            .hover(|s| s.text_color(c(0xFFD87A)))
            .child(if k <= n { "★" } else { "☆" })
            .on_click(cx.listener(move |this, _, _, cx| {
                rate(this, if k == n { 0 } else { k });
                cx.stop_propagation();
                cx.notify();
            }))
    }))
}

/// A kept picture, small, on the GPU (read once).
fn picture(this: &mut WetOwl, path: &PathBuf) -> Option<Arc<RenderImage>> {
    this.faves
        .pics
        .entry(path.clone())
        .or_insert_with(|| {
            let img = image::open(path).ok()?.thumbnail(384, 216).to_rgba8();
            let (w, h) = (img.width(), img.height());
            let mut raw = img.into_raw();
            for px in raw.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
            let buf = image::RgbaImage::from_raw(w, h, raw)?;
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
        })
        .clone()
}

/// The favourites: a grid of their pictures, filtered and stepped through.
pub fn room(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let view = lock(&this.desk).show_faves();
    let (best, least, scene) = (this.faves.best, this.faves.least, this.faves.scene.clone());
    let mut shown: Vec<FaveRow> = view.faves.iter().filter(|f| f.stars >= least && scene.as_ref().is_none_or(|s| *s == f.scene)).cloned().collect();
    if best {
        shown.sort_by(|a, b| b.stars.cmp(&a.stars).then(b.at.cmp(&a.at)));
    }
    let count = if shown.len() == view.faves.len() { format!("{}", view.faves.len()) } else { format!("{} of {}", shown.len(), view.faves.len()) };
    let ids: Vec<String> = shown.iter().map(|f| f.id.clone()).collect();
    let on_id = view.on.clone();
    let step = move |by: i32| -> Option<String> {
        if ids.is_empty() {
            return None;
        }
        let n = ids.len() as i32;
        let k = match ids.iter().position(|f| Some(f) == on_id.as_ref()) {
            None if by > 0 => 0,
            None => n - 1,
            Some(i) => (i as i32 + by).rem_euclid(n),
        };
        Some(ids[k as usize].clone())
    };
    let (s1, s2) = (step.clone(), step);
    let any = !shown.is_empty();
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(words("FAVOURITES", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))
        .child(words(count, 11., l.muted).font_family(MONO))
        .child(div().w(px(30.)))
        .children(["Newest", "Best"].into_iter().enumerate().map(|(i, w)| {
            button(("faves-order", i), w, best as usize == i, LIT, l).w(px(70.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
                this.faves.best = i == 1;
                cx.notify();
            }))
        }))
        .child(div().w(px(10.)))
        .children((0..=5u8).map(|n| {
            let w = if n == 0 { "All".to_owned() } else { format!("{}{}", "★".repeat(n as usize), if n < 5 { "+" } else { "" }) };
            let t = if n == 0 { "Every one, the unrated too".to_owned() } else { format!("Only those with {n} star{} or more", if n == 1 { "" } else { "s" }) };
            button(("least", n as usize), w, least == n, LIT, l).px(px(8.)).h(px(22.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
                this.faves.least = n;
                cx.notify();
            }))
        }))
        .child(div().flex_1())
        .child(button("fave-prev", "‹", false, LIT, l).w(px(30.)).h(px(26.)).when(!any, |b| b.opacity(0.4)).tooltip(tip("The one before, on the stage")).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(id) = s1(-1) {
                lock(&this.desk).show(ShowHand::Fave(id));
            }
            cx.notify();
        })))
        .child(button("fave-next", "›", false, LIT, l).w(px(30.)).h(px(26.)).when(!any, |b| b.opacity(0.4)).tooltip(tip("The next one, on the stage")).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(id) = s2(1) {
                lock(&this.desk).show(ShowHand::Fave(id));
            }
            cx.notify();
        })));
    let scenes = (view.scenes.len() > 1).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .child(button("fave-scene-any", "Any scene", scene.is_none(), LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
                this.faves.scene = None;
                cx.notify();
            })))
            .children(view.scenes.iter().enumerate().map(|(i, (id, name))| {
                let id = id.clone();
                button(("fave-scene", i), name.clone(), scene.as_ref() == Some(&id), LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    this.faves.scene = if this.faves.scene.as_ref() == Some(&id) { None } else { Some(id.clone()) };
                    cx.notify();
                }))
            }))
    });
    let held = view.on.as_ref().and_then(|id| view.faves.iter().find(|f| &f.id == id)).map(|on| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(8.)).rounded_full().bg(c(0xE5202A)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(format!("On the stage, held: {}", on.title)))
            .child(button("fave-let-go", "LET GO", true, HOT, l).w(px(100.)).h(px(24.)).tooltip(tip("Back to the rotation")).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).show(ShowHand::LetGo);
                cx.notify();
            })))
    });
    let undo = view.undo.clone().map(|u| {
        div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(c(l.muted)).child(u)).child(button("fave-undo", "UNDO", false, LIT, l).w(px(84.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).show_edit(ShowEdit::Fave(FaveEdit::Undo));
            cx.notify();
        })))
    });
    let centre = |a: &str, b: &str| div().flex_1().flex().flex_col().items_center().justify_center().gap(px(4.)).child(words(a.to_owned(), 12., l.muted)).child(words(b.to_owned(), 12., l.muted));
    this.scene.stills.frame();
    let body = if view.faves.is_empty() {
        centre("Nothing kept yet. KEEP (Judge the look) keeps what is on the stage as it is —", "the combination, the MilkDrop preset, the camera")
    } else if shown.is_empty() {
        centre("None with these stars", "")
    } else {
        let on = view.on.clone();
        let tiles: Vec<_> = shown.iter().map(|f| tile(this, f, on.as_deref() == Some(f.id.as_str()), l, cx)).collect();
        div().flex().flex_wrap().gap(px(10.)).children(tiles)
    };
    if this.scene.stills.waiting {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    panel(l).id("faves").flex_1().min_h_0().overflow_y_scroll().p(px(14.)).flex().flex_col().gap(px(10.)).child(head).children(scenes).children(held).children(undo).child(body)
}

fn tile(this: &mut WetOwl, f: &FaveRow, on: bool, l: Look, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let pic = match &f.picture {
        Some(p) => picture(this, p),
        // no picture kept: the look's still
        None if crate::stills::Stills::has(&f.figure, &f.style) => {
            let strength = lock(&this.desk).show_finish().strength;
            let key = crate::stills::StillKey { figure: f.figure.clone(), style: f.style.clone(), ground: f.ground.clone(), mask: f.mask.clone(), mix: f.mix.clone(), strength: (strength * 100.0).round().clamp(0.0, 100.0) as u8 };
            this.scene.stills.get(&key)
        }
        None => None,
    };
    let (id, id2, id3, title) = (f.id.clone(), f.id.clone(), f.id.clone(), f.title.clone());
    div()
        .id(SharedString::from(format!("fave-tile-{}", f.id)))
        .w(px(200.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(3.))
        .pb(px(8.))
        .rounded(px(6.))
        .bg(c_a(0xffffff, 0.03))
        .border(px(if on { 1.5 } else { 1. }))
        .border_color(if on { c(0xE5202A) } else { c_a(0xffffff, 0.07) })
        .cursor_pointer()
        .hover(|s| s.bg(c_a(0xffffff, 0.06)))
        .tooltip(tip(format!("{}\n{}", f.words, if on { "A click: let go" } else { "A click: on the stage, held · a right click: name it, forget it" })))
        .child(
            div()
                .w_full()
                .h(px(194. * 9. / 16.))
                .rounded(px(4.))
                .overflow_hidden()
                .bg(c(0))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .child(match pic {
                    Some(p) => gpui::img(p).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
                    None => div().px(px(10.)).text_size(px(11.)).text_color(c(l.muted)).child(format!("{} · {}", f.figure, f.style)).into_any_element(),
                })
                .when(on, |d| d.child(div().absolute().right(px(8.)).top(px(8.)).size(px(9.)).rounded_full().bg(c(0xE5202A)))),
        )
        .child(div().px(px(5.)).truncate().text_size(px(12.5)).text_color(c(if on { 0xffffff } else { l.text })).child(f.title.clone()))
        .child(div().px(px(5.)).child(stars(&f.id, f.stars, 13., cx, move |this, n| lock(&this.desk).show_edit(ShowEdit::Fave(FaveEdit::Stars(id3.clone(), n))))))
        .on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).show(if on { ShowHand::LetGo } else { ShowHand::Fave(id.clone()) });
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
            menu::open(window, e.position, vec![Item::new("Name it…", FaveDo(FaveOp::NameFave(id2.clone(), title.clone()))), Item::new("Forget it", FaveDo(FaveOp::ForgetFave(id2.clone())))], cx);
        })
}

/// The sets: this Desk's and the shared ones, SAVE, SAVE AS, their menu; a shared one saved
/// over since, said; UNDO.
pub fn sets_panel(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let v = lock(&this.desk).show_sets();
    let mark = |s: bool, n: &str, on: bool| format!("{}{n}{}", if s { "👥 " } else { "" }, if on && v.changed { " •" } else { "" });
    let has_on = v.on.is_some();
    let mut chips = div().flex().flex_wrap().gap(px(5.)).child(button("set-shipped", mark(false, "As shipped", !has_on), !has_on, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip("No set: the show as the app came")).on_click(cx.listener(move |this, _, _, cx| {
        if has_on {
            lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::Use(None)));
        }
        cx.notify();
    })));
    for (i, s) in v.sets.iter().enumerate() {
        let t = if s.shared {
            format!("Shared by {}{}", if s.mine { "you".to_owned() } else { s.owner.clone().unwrap_or_else(|| "someone".into()) }, s.updated_by.as_ref().map(|u| format!(", last saved by {u}")).unwrap_or_default())
        } else {
            "On this Desk".to_owned()
        };
        let (id, on) = (s.id.clone(), s.on);
        chips = chips.child(button(("set-chip", i), mark(s.shared, &s.name, s.on), s.on, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
            if !on {
                lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::Use(Some(id.clone()))));
            }
            cx.notify();
        })));
    }
    if v.loading {
        chips = chips.child(words("…", 13., l.muted));
    }
    let can = v.on.is_some() && v.changed;
    let save_tip = match &v.on {
        None => "Switch to a set or SAVE AS one first".to_owned(),
        Some(s) if s.shared => format!("The show as it is over {}, for everyone", s.name),
        Some(s) => format!("The show as it is over {}", s.name),
    };
    let on_set = v.on.clone();
    let house = v.house;
    let more_items = move || {
        let mut items = vec![];
        if let Some(s) = &on_set {
            if !s.shared {
                items.push(Item::new(format!("Rename {}…", s.name), FaveDo(FaveOp::RenameSet(s.id.clone(), s.name.clone()))));
                items.push(Item::new("Share it with everyone", FaveDo(FaveOp::Share(s.id.clone()))).enabled(house));
            }
            if s.shared && s.mine {
                items.push(Item::new("Keep it on this Desk only", FaveDo(FaveOp::Unshare(s.id.clone()))));
            }
            if !s.shared {
                items.push(Item::new(format!("Forget {}", s.name), FaveDo(FaveOp::ForgetSet(s.id.clone()))));
            }
            items.push(Item::Separator);
        }
        items.push(Item::new("List the shared ones again", FaveDo(FaveOp::Reload)).enabled(house));
        items
    };
    let hands = div()
        .flex()
        .gap(px(6.))
        .child(button("set-save", "SAVE", can, LIT, l).w(px(90.)).h(px(26.)).when(!can, |b| b.opacity(0.5)).tooltip(tip(save_tip)).on_click(cx.listener(move |this, _, _, cx| {
            if can {
                lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::Save));
            }
            cx.notify();
        })))
        .child(button("set-save-as", "SAVE AS…", false, LIT, l).w(px(100.)).h(px(26.)).tooltip(tip("The show as it is, kept as a new set: how often everything comes, the effects, the temper, the knobs, the finish")).on_click(cx.listener(|this, _, window, cx| this.ask(PromptFor::SaveAs, "Save the show as a set", "Switch back to it in a tap", "", window, cx))))
        .child(button("set-more", "⋯", false, LIT, l).w(px(34.)).h(px(26.)).tooltip(tip("Rename, share, forget")).on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| menu::open(window, e.position, more_items(), cx)));
    let conflict = v.conflict.clone().map(|(name, by)| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(format!("{} saved {name} since you switched to it", by.as_deref().unwrap_or("Someone"))))
            .child(button("set-theirs", "TAKE THEIRS", false, LIT, l).w(px(104.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::TakeTheirs));
                cx.notify();
            })))
            .child(button("set-ours", "SAVE OVER IT", true, HOT, l).w(px(104.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::SaveOver));
                cx.notify();
            })))
    });
    let undo = v.undo.clone().map(|u| {
        div().flex().items_center().gap(px(6.)).child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(c(l.muted)).child(u)).child(button("set-undo", "UNDO", false, LIT, l).w(px(84.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).show_edit(ShowEdit::Set(SetEdit::Undo));
            cx.notify();
        })))
    });
    let note = v.trouble.clone().or(v.said.clone()).or_else(|| (!v.house).then(|| "Signed in to the house, the shared sets are here too".to_owned()));
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .pt(px(4.))
        .child(chips)
        .child(hands)
        .children(conflict)
        .children(undo)
        .children(note.map(|n| div().text_size(px(11.5)).text_color(c(if v.trouble.is_some() { 0xE5202A } else { mix(l.muted, l.panel, 0.25) })).child(n)))
}

/// The name asked for, over everything: Enter or OK keeps it, Esc lets it go.
pub fn prompt(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Option<Stateful<Div>> {
    let (_, title, hint) = this.faves.prompt.clone()?;
    let empty = this.faves.field.read(cx).text().trim().is_empty();
    Some(
        div()
            .id("prompt-scrim")
            // over the controls: their glass (drawn above the app) left out meanwhile
            .child(lumen_ui::glass::occluder())
            .absolute()
            .inset_0()
            .bg(c_a(0, 0.5))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.prompt_done(false, cx)))
            .child(
                div()
                    .id("prompt-card")
                    .occlude()
                    .w(px(420.))
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(10.))
                    .bg(c(l.panel))
                    .border_1()
                    .border_color(c(l.line))
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(!hint.is_empty(), |d| d.child(words(hint, 12., l.muted)))
                    .child(div().h(px(32.)).child(this.faves.field.clone()))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(button("prompt-cancel", "CANCEL", false, LIT, l).w(px(90.)).h(px(30.)).on_click(cx.listener(|this, _, _, cx| this.prompt_done(false, cx))))
                            .child(button("prompt-ok", "OK", !empty, LIT, l).w(px(90.)).h(px(30.)).when(empty, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, _, cx| this.prompt_done(true, cx)))),
                    ),
            ),
    )
}
