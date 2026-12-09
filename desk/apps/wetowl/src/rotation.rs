//! The SHOW room's Rotation: how often everything comes over a night, where the Desk
//! directs (the Rust stage). On the left the stage small, the scenes (each a level with its
//! share of the night), the director's temper, the finish; on the right the rows every scene
//! shares (backgrounds, masks, blends, effects), the effects' knobs, and which masks and
//! blends each background takes. Every change is kept in the Desk's show.json.
//! apps/wetowl-desk/src/rotation.rs, ported.
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use lumen_ui::controls::tip;
use wo_deskcore::{LEVEL_STEPS, RigFinish, RotationRow, ShowEdit, ShowMix, Snapshot, TransformSet, TuneRow, level_word, share_word};

use crate::booth::{LIT, Look, button, knob, panel, slide, words};
use crate::paint::{MONO, c, c_a, mix};
use crate::{SharedDesk, WetOwl, lock};

const HOT: u32 = 0xFF5A4E;

fn step_k(level: f64) -> f32 {
    let i = LEVEL_STEPS.iter().enumerate().min_by(|a, b| (a.1 - level).abs().total_cmp(&(b.1 - level).abs())).map_or(0, |(i, _)| i);
    i as f32 / (LEVEL_STEPS.len() - 1) as f32
}

fn level_of(k: f32) -> f64 {
    LEVEL_STEPS[(k.clamp(0.0, 1.0) * (LEVEL_STEPS.len() - 1) as f32).round() as usize]
}

/// A section's head: its title, its hint after it, a line under.
pub fn head(title: &str, hint: &str, l: Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(28.))
        .mt(px(6.))
        .mb(px(4.))
        .border_b_1()
        .border_color(c_a(0xffffff, 0.06))
        .child(words(title.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD).flex_none())
        .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(c(mix(l.muted, l.panel, 0.3))).child(hint.to_owned()))
}

fn edit(desk: &SharedDesk, e: ShowEdit) {
    lock(desk).show_edit(e);
}

/// A knob with its word under it (and its tip).
pub fn labelled_knob(key: u32, word: &str, v: f32, rest: f32, t: String, l: Look, set: impl Fn(f32) + Clone + 'static) -> Stateful<Div> {
    div().id(("knob", key as usize)).w(px(54.)).flex_none().flex().flex_col().items_center().gap(px(2.)).tooltip(tip(t)).child(knob(key, v, false, rest, l, set).size(px(36.))).child(words(word.to_owned(), 10., l.muted))
}

pub enum RowEdit {
    On(bool),
    Open,
}

/// A row of the rotation: on now, its name, on or off, its level, the level in words, its
/// share of the night (or why it cannot come). `open`: its name opens its page.
pub fn level_row(key: u32, row: &RotationRow, open: bool, l: Look, cx: &mut Context<WetOwl>, set_level: impl Fn(f64) + Clone + 'static, on_edit: impl Fn(&mut WetOwl, RowEdit) + Clone + 'static) -> Stateful<Div> {
    let can = row.note.is_none();
    let ink = if !row.on || !can { l.muted } else if row.live { 0xffffff } else { l.text };
    let (share, sink) = match &row.note {
        Some(_) => ("can't".to_owned(), l.muted),
        None if !row.on => ("—".to_owned(), l.muted),
        None => (share_word(row.share), if row.live { l.text } else { mix(l.text, l.panel, 0.2) }),
    };
    let e1 = on_edit.clone();
    let e2 = on_edit.clone();
    let cur = row.level;
    let name_tip = if open { row.note.clone().map_or_else(|| "Its page: its styles, its looks one by one, its camera".to_owned(), |n| format!("{n} — its page: its styles, its looks one by one")) } else { row.note.clone().unwrap_or_default() };
    let on = row.on;
    let lvl = slide(key, step_k(row.level), false, Some(step_k(1.0)), l, move |k| {
        let v = level_of(k);
        if (v - cur).abs() > 1e-9 {
            set_level(v);
        }
    });
    div()
        .id(("rot-row", key as usize))
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(4.))
        .rounded(px(4.))
        .when(row.live, |d| d.bg(c_a(0xffffff, 0.045)))
        .child(div().w(px(8.)).flex_none().child(if row.live { div().size(px(7.)).rounded_full().bg(c(0xE5202A)) } else { div() }))
        .child(
            div()
                .id(("rot-name", key as usize))
                .w(px(140.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .when(!name_tip.is_empty(), |d| d.tooltip(tip(name_tip)))
                .child(div().min_w_0().truncate().text_size(px(13.)).text_color(c(ink)).child(row.name.clone()))
                .when(open, |d| {
                    d.cursor_pointer().child(words("›", 14., l.muted)).on_click(cx.listener(move |this, _, _, cx| {
                        e1(this, RowEdit::Open);
                        cx.notify();
                    }))
                }),
        )
        .child(button(("rot-on", key as usize), if on { "On" } else { "Off" }, on, LIT, l).w(px(42.)).h(px(20.)).tooltip(tip(if on { "On — click: never" } else { "Off — click: back on" })).on_click(cx.listener(move |this, _, _, cx| {
            e2(this, RowEdit::On(!on));
            cx.notify();
        })))
        .child(div().flex_1().h(px(20.)).when(!(on && can), |d| d.opacity(0.4)).child(lvl.size_full()))
        .child(words(level_word(cur), 11., if on { l.muted } else { mix(l.muted, l.panel, 0.4) }).font_family(MONO).w(px(44.)))
        .child(div().id(("rot-share", key as usize)).w(px(56.)).flex().justify_end().tooltip(tip(row.note.clone().unwrap_or_else(|| "Of the night, about (by the plan alone: the music leans every pick)".into()))).child(words(share, 11.5, sink).font_family(MONO)))
}

pub fn room(this: &mut WetOwl, snap: &Snapshot, l: Look, window: &mut gpui::Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if let Some(id) = this.show_scene.clone() {
        return crate::scene::room(this, snap, &id, l, window, cx);
    }
    let desk = this.desk.clone();
    let (rot, fin, look, stage_on) = {
        let mut d = lock(&desk);
        let v = d.stage();
        (d.show_rotation(), d.show_finish(), v.told.look.clone(), v.stages > 0)
    };
    let Some(rot) = rot else {
        return panel(l)
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(div().text_size(px(15.)).child("The rotation is the Rust stage's: the Desk directs it"))
            .child(words("Choose it under Screen → Stage", 12., l.muted))
            .into_any_element();
    };
    if rot.working {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    // the left: the stage small, the scenes, the director's temper, the finish
    let pic = this.side.current();
    let small = div()
        .flex()
        .gap(px(14.))
        .child(div().w(px(352.)).h(px(198.)).flex_none().rounded(px(6.)).overflow_hidden().bg(c(0)).border_1().border_color(c_a(0xffffff, 0.08)).flex().items_center().justify_center().child(match pic.filter(|_| stage_on) {
            Some(p) => gpui::img(p).size_full().object_fit(gpui::ObjectFit::Contain).into_any_element(),
            None => words("The stage is closed", 12., l.muted).into_any_element(),
        }))
        .children(look.map(|w| div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(words("On now", 11., l.muted)).child(div().text_size(px(13.)).child(w))));
    let mut left = div().flex_1().min_w(px(380.)).flex().flex_col().child(small).child(head("Scenes", "how often each comes against the others · the music says when", l));
    for (i, row) in rot.scenes.iter().enumerate() {
        let k = row.key.clone();
        let (d, k2) = (desk.clone(), k.clone());
        left = left.child(level_row(1000 + i as u32, row, true, l, cx, move |v| edit(&d, ShowEdit::SceneLevel(k2.clone(), v)), move |this, e| match e {
            RowEdit::On(on) => edit(&this.desk, ShowEdit::SceneOn(k.clone(), on)),
            RowEdit::Open => this.show_scene = Some(k.clone()),
        }));
    }
    let (d1, d2) = (desk.clone(), desk.clone());
    let slider_row = |key: u32, word: &str, t: &str, left_w: &str, right_w: String, k: f32, rest: f32, set: Box<dyn Fn(f32)>| {
        let set = std::rc::Rc::new(set);
        div()
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().id(SharedString::from(format!("dir-{word}"))).w(px(120.)).flex_none().tooltip(tip(t.to_owned())).child(words(word.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)))
            .child(words(left_w.to_owned(), 11.5, l.muted).w(px(36.)))
            .child(slide(key, k, false, Some(rest), l, move |x| set(x)).flex_1().h(px(20.)))
            .child(words(right_w, 11., l.muted).font_family(MONO).w(px(48.)))
    };
    left = left
        .child(head("The director", "its temper", l))
        .child(slider_row(1090, "Calm · busy", "The energy it matches the scenes and looks against, moved a quarter either way. A double click: in the middle", "calm", format!("{:+.0}", rot.bias * 100.0), ((rot.bias + 1.0) / 2.0) as f32, 0.5, Box::new(move |k| edit(&d1, ShowEdit::Bias(k as f64 * 2.0 - 1.0)))))
        .child(slider_row(1091, "Mosh changes", "How many changes of scene are datamoshed into instead of cut or dissolved (MOSH: one now)", "never", format!("{:.0} %", rot.mosh * 100.0), rot.mosh as f32, 0.35, Box::new(move |k| edit(&d2, ShowEdit::Mosh(k as f64)))))
        .child(
            div().h(px(32.)).flex().items_center().gap(px(10.)).child(div().id("tip-dark").w(px(120.)).tooltip(tip("The beat before a drop goes black")).child(words("DARK BEAT", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))).children(["Off", "Black"].into_iter().enumerate().map(|(i, w)| {
                button(("dark-beat", i), w, rot.dark_beat as usize == i, LIT, l).w(px(72.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
                    edit(&this.desk, ShowEdit::DarkBeat(i == 1));
                    cx.notify();
                }))
            })),
        )
        .child(
            div()
                .h(px(32.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().id("tip-taught").w(px(120.)).tooltip(tip("A NEXT in a look's first bars: that look a little less; a favourite with three stars or more: its kind a little more")).child(words("TAUGHT", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)))
                .child(div().flex_1().text_size(px(12.5)).child(match rot.taught {
                    0 => "NEXT has taught it nothing yet".to_owned(),
                    1 => "NEXT taught it 1 look to come less".to_owned(),
                    n => format!("NEXT taught it {n} looks to come less"),
                }))
                .when(rot.taught > 0, |d| {
                    d.child(button("forget-taste", "FORGET IT", false, LIT, l).w(px(90.)).h(px(24.)).tooltip(tip("What NEXT taught it, forgotten")).on_click(cx.listener(|this, _, _, cx| {
                        edit(&this.desk, ShowEdit::ForgetTaste);
                        cx.notify();
                    })))
                }),
        )
        .child(finish(&desk, &fin, l, cx));
    // the right: the shared rows, the effects' knobs, what each background takes
    let mut right = div().flex_1().min_w(px(380.)).flex().flex_col();
    for (j, (axis, title, hint, rows)) in rot.shared.iter().enumerate() {
        right = right.child(head(title, hint, l));
        for (i, row) in rows.iter().enumerate() {
            let (a, k) = (axis.clone(), row.key.clone());
            let (d, a2, k2) = (desk.clone(), a.clone(), k.clone());
            right = right.child(level_row(1100 + (j * 50 + i) as u32, row, false, l, cx, move |v| edit(&d, ShowEdit::SharedLevel(a2.clone(), k2.clone(), v)), move |this, e| match e {
                RowEdit::On(on) => edit(&this.desk, ShowEdit::SharedOn(a.clone(), k.clone(), on)),
                RowEdit::Open => {}
            }));
        }
    }
    let tr = rot.transform;
    let shipped = TransformSet::default();
    type Set = fn(&TransformSet, f64) -> TransformSet;
    let tknob = |key: u32, word: &str, v: f64, rest: f64, set: Set, t: &str| {
        let desk = desk.clone();
        labelled_knob(key, word, v as f32, rest as f32, format!("{t}: {:.0} %", v * 100.0), l, move |x| edit(&desk, ShowEdit::Transform(set(&tr, x as f64))))
    };
    let blends = [("Normal", ShowMix::Normal), ("Add", ShowMix::Add), ("Screen", ShowMix::Screen), ("Contrast", ShowMix::Contrast)];
    let label = |w: &str| div().w(px(116.)).flex_none().child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD));
    right = right
        .child(head("Their knobs", "the kaleidoscope's mirrors, the datamosh's grain · a double click: as shipped", l))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(label("Kaleidoscope"))
                .child(div().flex().flex_col().items_center().gap(px(2.)).child(div().flex().gap(px(2.)).children((1..=6usize).map(|n| {
                    button(("mirrors", n), n.to_string(), tr.count.clamp(1, 6) == n as i64, LIT, l).w(px(24.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
                        edit(&this.desk, ShowEdit::Transform(TransformSet { count: n as i64, ..tr }));
                        cx.notify();
                    }))
                }))).child(words("mirrors", 10., l.muted)))
                .child(div().w(px(16.)))
                .child(tknob(1200, "Turn", tr.turn, shipped.turn, |t, v| TransformSet { turn: v, ..*t }, "The mirrors turned"))
                .child(tknob(1201, "Line", tr.line, shipped.line, |t, v| TransformSet { line: v, ..*t }, "How much of the mirrors' edges shows"))
                .child(tknob(1202, "Differs", tr.differ, shipped.differ, |t, v| TransformSet { differ: v, ..*t }, "How far the reflections' light and colour are from the original's"))
                .child(tknob(1203, "Amount", tr.amount, shipped.amount, |t, v| TransformSet { amount: v, ..*t }, "How much of the reflections")),
        )
        .child(div().flex().items_center().gap(px(2.)).py(px(6.)).child(div().w(px(116.)).pl(px(12.)).child(words("its blend", 11.5, l.muted))).children(blends.into_iter().enumerate().map(|(i, (w, m))| {
            button(("kal-blend", i), w, tr.blend == m, LIT, l).w(px(76.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::Transform(TransformSet { blend: m, ..tr }));
                cx.notify();
            }))
        })))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .py(px(6.))
                .child(label("Datamosh"))
                .child(tknob(1204, "Grain", tr.grain, shipped.grain, |t, v| TransformSet { grain: v, ..*t }, "How blocky: a smooth melt … a codec's grain, its blocks and colour bleed"))
                .child(tknob(1205, "Melt", tr.melt, shipped.melt, |t, v| TransformSet { melt: v, ..*t }, "How long its smears hold before the picture comes through"))
                .child(tknob(1206, "Keys", tr.keys, shipped.keys, |t, v| TransformSet { keys: v, ..*t }, "How often the picture is let through: patches on the bars, whole on a key frame")),
        )
        .child(div().flex().items_center().gap(px(4.)).py(px(6.)).child(label("Slit-scan")).child(tune_knobs(&desk, &fin.slit, 1210, l)))
        .child(head("What each background takes", "a NEVER: that background never with that mask or blend", l))
        .child(div().flex().h(px(22.)).child(div().w(px(110.)).flex_none()).children(rot.takes_cols.iter().map(|col| div().w(px(76.)).flex().justify_center().child(words(col.clone(), 9.5, l.muted)))));
    for (r, (key, name, yes)) in rot.takes.iter().enumerate() {
        let mut line = div().flex().items_center().h(px(26.)).child(div().w(px(110.)).flex_none().truncate().text_size(px(12.)).child(name.clone()));
        for (i, on) in yes.iter().enumerate() {
            let (key, col, on) = (key.clone(), rot.takes_cols[i].clone(), *on);
            let t = format!("{name} with {col}: {}", if on { "it may — click: never" } else { "never — click: it may" });
            line = line.child(div().w(px(76.)).flex().justify_center().child(button(SharedString::from(format!("takes-{r}-{i}")), if on { "Yes" } else { "Never" }, !on, HOT, l).w(px(66.)).h(px(20.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
                edit(&this.desk, ShowEdit::Takes(key.clone(), col.clone(), !on));
                cx.notify();
            }))));
        }
        right = right.child(line);
    }
    panel(l)
        .id("rotation")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(14.))
        .child(div().flex().flex_wrap().gap(px(24.)).child(left).child(right))
        .into_any_element()
}

/// The finish over every scene: trails, bloom, the film curve, grain, the corners (a knob
/// turned makes it the hands' over every scene); how strong every scene's blend is.
fn finish(desk: &SharedDesk, fin: &wo_deskcore::FinishView, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let f = fin.finish.clone().unwrap_or_default();
    let shipped = RigFinish::default();
    type Set = fn(&RigFinish, f64) -> RigFinish;
    let knobs: [(&str, f64, f64, f64, Set, &str); 5] = [
        ("Trails", f.trails, shipped.trails, 0.9, |f, v| RigFinish { trails: v, ..f.clone() }, "How much of the last frame lingers"),
        ("Bloom", f.bloom, shipped.bloom, 1.5, |f, v| RigFinish { bloom: v, ..f.clone() }, "The glow round bright things"),
        ("Tone", f.tone, shipped.tone, 1.0, |f, v| RigFinish { tone: v, ..f.clone() }, "The film curve (none: the picture as drawn)"),
        ("Grain", f.grain, shipped.grain, 1.0, |f, v| RigFinish { grain: v, ..f.clone() }, "Film grain"),
        ("Vignette", f.vignette, shipped.vignette, 1.0, |f, v| RigFinish { vignette: v, ..f.clone() }, "The corners darkened"),
    ];
    let row = div().flex().gap(px(8.)).py(px(4.)).when(!fin.mine, |d| d.opacity(0.7)).children(knobs.into_iter().enumerate().map(|(i, (w, v, rest, max, set, t))| {
        let (desk, f) = (desk.clone(), f.clone());
        labelled_knob(1220 + i as u32, w, (v / max) as f32, (rest / max) as f32, format!("{t}: {:.0} %", v / max * 100.0), l, move |k| edit(&desk, ShowEdit::Finish(Some(set(&f, k as f64 * max)))))
    }));
    let sd = desk.clone();
    div()
        .flex()
        .flex_col()
        .child(head("The finish", if fin.mine { "yours over every scene · kept, and in a set" } else { "the scene on's own · a knob turned: yours over every scene" }, l).when(fin.mine, |d| {
            d.child(div().flex_1()).child(button("finish-own", "EACH SCENE'S OWN", false, LIT, l).px(px(8.)).h(px(22.)).tooltip(tip("Each scene with the finish it was made with")).on_click(cx.listener(|this, _, _, cx| {
                edit(&this.desk, ShowEdit::Finish(None));
                cx.notify();
            })))
        }))
        .child(row)
        .child(
            div()
                .h(px(32.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().id("tip-strength").w(px(120.)).tooltip(tip("How strong every scene's blend with its background is: none, the scene as drawn")).child(words("BLEND", 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)))
                .child(words("none", 11.5, l.muted).w(px(36.)))
                .child(slide(1230, fin.strength as f32, false, Some(1.0), l, move |k| edit(&sd, ShowEdit::Strength(k as f64))).flex_1().h(px(20.)))
                .child(words(format!("{:.0} %", fin.strength * 100.0), 11., l.muted).font_family(MONO).w(px(48.))),
        )
}

/// A treatment's knobs in a row, each to its range; a double click: its rest.
pub fn tune_knobs(desk: &SharedDesk, knobs: &[TuneRow], key0: u32, l: Look) -> Div {
    div().flex().gap(px(4.)).children(knobs.iter().enumerate().map(|(i, k)| {
        let span = (k.max - k.min).max(1e-6);
        let of = |v: f64| ((v - k.min) / span).clamp(0.0, 1.0) as f32;
        let (desk, key, min, rest) = (desk.clone(), k.key.clone(), k.min, k.rest);
        labelled_knob(key0 + i as u32, &k.label, of(k.value), of(k.rest), format!("{}: ×{:.2}", k.tip, k.value), l, move |nv| {
            let v = min + nv as f64 * span;
            edit(&desk, ShowEdit::Tune(key.clone(), if (v - rest).abs() < 1e-6 { None } else { Some(v) }));
        })
    }))
}
