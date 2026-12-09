//! The 3D text's own part of its scene page: what it says, line by line (here, the lines
//! split by |); when the next line comes and how it turns into it; the face; the motions,
//! looks and bends a phrase picks from; the colours; the knobs. Each change is kept in this
//! Desk's show at once (ShowEdit::Type3d). apps/wetowl-desk/src/type3d.rs, ported.
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use lumen_ui::controls::tip;
use wo_deskcore::ShowEdit;
use wo_deskcore::type3d::{TypeChange, TypeColour, TypeDeform, TypeFont, TypeLook, TypeMotion, TypeSpec, TypeTurn};

use crate::booth::{LIT, Look, button, words};
use crate::paint::MONO;
use crate::rotation::{head, labelled_knob};
use crate::{WetOwl, lock};

/// `all` in their order with `x` in `set` switched; never the last one of a set that may not
/// be empty.
fn toggled<T: Copy + PartialEq>(all: &[T], set: &[T], x: T, may_empty: bool) -> Option<Vec<T>> {
    let on = set.contains(&x);
    if on && set.len() == 1 && !may_empty {
        return None;
    }
    Some(all.iter().copied().filter(|a| if *a == x { !on } else { set.contains(a) }).collect())
}

fn title(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn apply(this: &mut WetOwl, f: impl FnOnce(&mut TypeSpec)) {
    let mut d = lock(&this.desk);
    let mut s = d.show_type3d();
    let was = s.clone();
    f(&mut s);
    if s != was {
        d.show_edit(ShowEdit::Type3d(s));
    }
}

/// Chips: each word, whether on; a click calls `pick` with its place.
fn chips(id: &str, words_on: Vec<(String, bool)>, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&mut TypeSpec, usize) + Clone + 'static) -> Div {
    div().flex().flex_wrap().gap(px(6.)).children(words_on.into_iter().enumerate().map(|(i, (w, on))| {
        let pick = pick.clone();
        button(SharedString::from(format!("{id}-{i}")), w, on, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            let pick = pick.clone();
            apply(this, move |s| pick(s, i));
            cx.notify();
        }))
    }))
}

fn row(w: &str, t: &str, what: impl IntoElement, l: Look) -> Div {
    div().flex().items_start().min_h(px(32.)).child(div().id(SharedString::from(format!("t3-{w}"))).w(px(84.)).flex_none().pt(px(5.)).tooltip(tip(t.to_owned())).child(words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD))).child(div().flex_1().min_w_0().child(what))
}

pub fn editor(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let spec = lock(&this.desk).show_type3d();
    // the words, as the field shows them (not while typed in)
    let joined = spec.lines.join(" | ");
    let field = this.scene.type_lines.clone();
    // (typed words are put in as typed: what the field says and the lines agree then)
    let typed: Vec<String> = field.read(cx).text().split('|').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    if typed != spec.lines {
        field.update(cx, |f, cx| f.set_text(joined.clone(), cx));
    }
    let colours: Vec<String> = TypeColour::ALL.iter().map(|c| title(c.name())).collect();
    let colour_refs: Vec<(String, bool)> = colours.iter().enumerate().map(|(i, c)| (c.clone(), spec.colour.index() == i)).collect();
    let (lo, hi) = wo_deskcore::type3d::KNOB_RANGE;
    type Set = fn(&mut TypeSpec, f64);
    let knobs: [(&str, f64, &str, Set); 7] = [
        ("Size", spec.size, "How big the letters are", |s, v| s.size = v),
        ("Depth", spec.depth, "How deep they are extruded (the bass breathes it)", |s, v| s.depth = v),
        ("Bevel", spec.bevel, "How rounded their edges", |s, v| s.bevel = v),
        ("Speed", spec.speed, "How fast the motions run (the ones on the beat stay on it)", |s, v| s.speed = v),
        ("Beat", spec.beat, "How hard the kick and the snare push them", |s, v| s.beat = v),
        ("Glow", spec.glow, "How much they glow", |s, v| s.glow = v),
        ("Bend", spec.bend, "How far the music bends them", |s, v| s.bend = v),
    ];
    let desk = this.desk.clone();
    let knob_row = div().flex().gap(px(10.)).children(knobs.into_iter().enumerate().map(|(i, (w, v, t, set))| {
        let desk = desk.clone();
        div().flex().flex_col().items_center().child(labelled_knob(2700 + i as u32, w, ((v - lo) / (hi - lo)) as f32, ((1.0 - lo) / (hi - lo)) as f32, t.to_owned(), l, move |k| {
            let mut dk = lock(&desk);
            let mut s = dk.show_type3d();
            set(&mut s, (lo + k as f64 * (hi - lo)).clamp(lo, hi));
            dk.show_edit(ShowEdit::Type3d(s));
        })).child(words(format!("{v:.2}×"), 11., l.muted).font_family(MONO))
    }));
    let reset = (spec != TypeSpec::default()).then(|| {
        button("t3-reset", "AS SHIPPED", false, LIT, l).w(px(140.)).h(px(26.)).tooltip(tip("Every word, face, motion, look, bend and knob back as shipped")).on_click(cx.listener(|this, _, _, cx| {
            this.scene.type_lines.update(cx, |f, cx| f.set_text("", cx));
            apply(this, |s| *s = TypeSpec::default());
            cx.notify();
        }))
    });
    let ch = |all: Vec<&str>, i: usize| all.into_iter().enumerate().map(|(k, w)| (w.to_owned(), k == i)).collect::<Vec<_>>();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(head("The words", "a line at a time, the next on the change · {title} and {artist}: the record's own · lines split by |", l))
        .child(div().h(px(32.)).max_w(px(640.)).child(field))
        .child(row("Next line", "When the next line comes: every beat, bar, two bars, phrase (four bars), eight bars; Never holds the first", chips("t3-change", ch(vec!["Beat", "Bar", "2 bars", "Phrase", "8 bars", "Never"], spec.change.index()), l, cx, |s, i| s.change = TypeChange::ALL[i]), l))
        .child(row("Turn", "How one line becomes the next: its letters flowing into the next, turned over edge-on, or cut over in torn bands", chips("t3-turn", ch(vec!["Morph", "Flip", "Glitch"], spec.turn.index()), l, cx, |s, i| s.turn = TypeTurn::ALL[i]), l))
        .child(row("Colours", "The record's palette, or a fixed set: face, sides and rim", chips("t3-colour", colour_refs, l, cx, |s, i| s.colour = TypeColour::ALL[i]), l))
        .child(head("The face", "the letters' typeface", l))
        .child(chips("t3-font", TypeFont::ALL.iter().map(|f| (f.label().to_owned(), *f == spec.font)).collect(), l, cx, |s, i| s.font = TypeFont::ALL[i]))
        .child(head("Each phrase picks", "a motion and a look of those on, and two bends (shatter on the drop whenever it is on)", l))
        .child(row("Motions", "How the letters move; the calm ones in a quiet part, the ones that move a lot the harder the music", chips("t3-motion", TypeMotion::ALL.iter().map(|m| (m.name().to_owned(), spec.motions.contains(m))).collect(), l, cx, |s, i| {
            if let Some(m) = toggled(TypeMotion::ALL, &s.motions, TypeMotion::ALL[i], false) {
                s.motions = m;
            }
        }), l))
        .child(row("Looks", "What the letters are made of (glass bends the background behind it)", chips("t3-look", TypeLook::ALL.iter().map(|x| (x.name().to_owned(), spec.looks.contains(x))).collect(), l, cx, |s, i| {
            if let Some(x) = toggled(TypeLook::ALL, &s.looks, TypeLook::ALL[i], false) {
                s.looks = x;
            }
        }), l))
        .child(row("Bends", "How the music bends them: inflate (kick), ripple (bass), melt (quiet), slice (snare), shatter (drop), wobble (hats), squash (kick), arc (bar), stack, repeat. None on: the letters as cut", chips("t3-bend", TypeDeform::ALL.iter().map(|x| (x.name().to_owned(), spec.deforms.contains(x))).collect(), l, cx, |s, i| {
            if let Some(x) = toggled(TypeDeform::ALL, &s.deforms, TypeDeform::ALL[i], true) {
                s.deforms = x;
            }
        }), l))
        .child(head("Knobs", "1 is as drawn · drag; a double click for 1", l))
        .child(knob_row)
        .children(reset)
}
