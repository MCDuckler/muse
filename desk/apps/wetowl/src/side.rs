//! Beside the browser, as the Club layout keeps them: the stage (the show's picture, its
//! hands over it while a hand is on it) and the Auto DJ (its style, the move planned or under
//! way drawn out, what comes next, what it did; Mix now / Not that / Pause; the hands on the
//! move; the room's word; a thumb on the last mix). apps/wetowl-desk/src/booth.rs
//! stage_card, auto_dj, up_next, timeline, ported.
use std::sync::Arc;

use gpui::{AnyElement, Bounds, Context, Div, FontWeight, Pixels, RenderImage, Window, canvas, div, prelude::*, px};
use lumen_ui::controls::{symbol, tip};
use wo_deskcore::{ShowHand, Snapshot, Style, Transition};

use crate::booth::{LIT, Look, button, look, panel, words};
use crate::paint::{self, MONO, c, c_a, fx, mix, rect};
use crate::{WetOwl, lock};

/// Each deck's tint (the Auto DJ's chips and curves).
const DECK: [u32; 2] = [0x3D9BFF, 0xFF8A3D];

thread_local! {
    static SIDE_H: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// What the side keeps between frames.
#[derive(Default)]
pub struct SideState {
    /// The stage's picture last shown (its number), on the GPU.
    pic: Option<(u64, Arc<RenderImage>)>,
    /// The picture shown this frame (the stage is asked for 60 a second while it is).
    pub seen: bool,
    /// Move, Next, Log.
    tab: usize,
}

impl SideState {
    /// The stage's picture last put on the GPU.
    pub fn current(&self) -> Option<Arc<RenderImage>> {
        self.pic.as_ref().map(|p| p.1.clone())
    }
}

/// The side panels the settings ask for (STAGE, AUTO in the bar), or none.
pub fn view(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let (stage_on, auto_on) = (this.prefs.stage_panel, this.prefs.club_auto_dj);
    if !stage_on && !auto_on {
        return None;
    }
    let l = look();
    // (its height last frame: both asked on a short side, the Auto DJ alone, the stage on SHOW)
    let measure = canvas(|b, _, _| b.size.height, |_, h, window, _| {
        let h = f32::from(h);
        if (SIDE_H.get() - h).abs() > 0.5 {
            SIDE_H.set(h);
            window.refresh();
        }
    })
    .absolute()
    .inset_0();
    let col = div().size_full().relative().flex().flex_col().gap(px(3.)).child(measure);
    // no show running: the stage folds to a line (a way to open it) and Up Next fills the side
    let v = lock(&this.desk).stage();
    if stage_on && v.stages == 0 && !v.starting && v.trouble.is_none() {
        return Some(col.child(stage_closed(l, cx)).child(auto_dj(this, snap, l, cx).flex_1()).into_any_element());
    }
    Some(
        match (stage_on, auto_on) {
            (true, false) => col.child(stage(this, l, window, cx).flex_1()),
            (false, true) => col.child(auto_dj(this, snap, l, cx).flex_1()),
            _ if SIDE_H.get() < 540.0 => col.child(auto_dj(this, snap, l, cx).flex_1()),
            // both: the picture 16:9 across the side, the Auto DJ under it
            _ => col.child(stage(this, l, window, cx).h(px(380. * 9. / 16.)).flex_none()).child(auto_dj(this, snap, l, cx).flex_1()),
        }
        .into_any_element(),
    )
}

/// The stage's newest picture onto the GPU, when there is a new one (the old one let go).
pub fn picture(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> Option<Arc<RenderImage>> {
    let thumb = lock(&this.desk).stage_thumb();
    let Some((n, pic)) = thumb else {
        if let Some((_, old)) = this.side.pic.take() {
            cx.drop_image(old, Some(window));
        }
        return None;
    };
    if let Some((m, img)) = &this.side.pic
        && *m == n
    {
        return Some(img.clone());
    }
    // gpui keeps pictures as BGRA
    let mut bgra = pic.rgba.clone();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(pic.width as u32, pic.height as u32, bgra)?;
    let img = Arc::new(RenderImage::new(smallvec_one(image::Frame::new(buf))));
    if let Some((_, old)) = this.side.pic.replace((n, img.clone())) {
        cx.drop_image(old, Some(window));
    }
    Some(img)
}

fn smallvec_one(f: image::Frame) -> Vec<image::Frame> {
    vec![f]
}

/// The show itself, the whole section: its words and hands come over it while a hand is on
/// it (always while there is no show); a click on it opens the Show page.
fn stage(this: &mut WetOwl, l: Look, window: &mut Window, cx: &mut Context<WetOwl>) -> gpui::Stateful<Div> {
    let v = lock(&this.desk).stage();
    let on = v.stages > 0;
    let pic = if on { picture(this, window, cx) } else { None };
    this.side.seen |= pic.is_some();
    let shown = pic.is_some();
    let scene = if v.untold { "an older stage: it says nothing of its scene".to_owned() } else { v.told.look.clone().or(v.scene.clone()).unwrap_or_else(|| "—".into()) };
    let hands: [(&str, &str, bool, ShowHand); 4] = [
        ("HIT", "Hit: the flash", false, ShowHand::Hit),
        ("NEXT", "The next scene", false, ShowHand::Next),
        ("HOLD", "The scene on held (the director's rules off it)", v.held, ShowHand::Hold(!v.held)),
        ("BLACK", "Blackout", v.blackout, ShowHand::Blackout(!v.blackout)),
    ];
    let busy = v.starting && !on;
    let open_tip = if on || v.starting { "Close the stage" } else { "The show in its own window" };
    let over = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .justify_between()
        .when(shown, |d| d.opacity(0.).group_hover("stage", |s| s.opacity(1.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .h(px(32.))
                .when(shown, |d| d.bg(c_a(0, 0.6)))
                .child(words("STAGE", 10., l.muted).font_weight(FontWeight::SEMIBOLD))
                .when(on, |d| d.child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(c(0xffffff)).child(scene)))
                .when(!on, |d| d.child(div().flex_1()))
                .when(v.held, |d| d.child(words("Held", 10., 0xE59A3E)))
                .when(on, |d| d.child(div().px(px(5.)).rounded(px(2.)).bg(c(0xE5202A)).child(words("LIVE", 9., 0xffffff).font_weight(FontWeight::SEMIBOLD))))
                .when(busy, |d| d.child(words("opening…", 10., l.muted))),
        )
        .when(!shown, |d| {
            let (say, col) = match (&v.trouble, v.starting) {
                (Some(why), _) => (why.clone(), 0xE59A3E),
                (None, true) => ("The stage window is opening".to_owned(), l.muted),
                (None, false) => ("The show, in a window of its own".to_owned(), l.muted),
            };
            d.child(div().flex().flex_col().items_center().gap(px(6.)).px(px(16.)).child(symbol("weather-clear", 22., l.muted)).child(div().text_size(px(12.)).text_color(c(col)).text_center().child(say)))
        })
        .child(
            div()
                .flex()
                .gap(px(6.))
                .p(px(8.))
                .when(shown, |d| d.bg(c_a(0, 0.66)))
                .when(on, |d| {
                    d.children(hands.into_iter().enumerate().map(|(i, (w, t, lit, hand))| {
                        button(("show-hand", i), w, lit, if i == 3 { 0xC8342C } else { LIT }, l).flex_1().h(px(26.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
                            lock(&this.desk).show(hand.clone());
                            cx.notify();
                        }))
                    }))
                })
                .when(!on && !v.starting, |d| d.child(div().flex_1()))
                .child(
                    button("stage-open", if on || v.starting { "✕" } else { "OPEN THE STAGE" }, false, LIT, l)
                        .when(on || v.starting, |b| b.w(px(32.)))
                        .when(!(on || v.starting), |b| b.w(px(160.)))
                        .h(px(26.))
                        .tooltip(tip(open_tip))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut d = lock(&this.desk);
                            if on || d.stage().starting {
                                d.close_stage();
                            } else {
                                d.open_stage();
                            }
                            cx.notify();
                        })),
                )
                .when(!on && !v.starting, |d| d.child(div().flex_1())),
        );
    div()
        .id("stage-card")
        .group("stage")
        .relative()
        .overflow_hidden()
        .bg(c(0x000000))
        .when(!l.lumen, |d| d.border_1().border_color(c(l.line)))
        .rounded(px(if l.lumen { 12. } else { 2. }))
        .when_some(pic, |d, p| d.child(gpui::img(p).size_full().object_fit(gpui::ObjectFit::Cover)))
        .child(over)
}

/// The stage, closed: a line with the way to open it.
fn stage_closed(l: Look, cx: &mut Context<WetOwl>) -> Div {
    panel(l)
        .flex_none()
        .h(px(44.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .child(symbol("weather-clear", 15., l.muted))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(c(l.muted)).child(if l.lumen { "The stage is closed" } else { "STAGE · CLOSED" }))
        .child(button("stage-open-line", "OPEN THE STAGE", false, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip("The show in its own window")).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).open_stage();
            cx.notify();
        })))
}

/// A deck's small number, in its tint.
fn chip(d: usize) -> Div {
    div().w(px(20.)).h(px(16.)).rounded(px(3.)).bg(c_a(DECK[d], 0.2)).border_1().border_color(c_a(DECK[d], 0.7)).flex().items_center().justify_center().child(words((d + 1).to_string(), 10., DECK[d]).font_weight(FontWeight::SEMIBOLD))
}

pub fn auto_dj(this: &mut WetOwl, s: &Snapshot, l: Look, cx: &mut Context<WetOwl>) -> gpui::Stateful<Div> {
    let d = lock(&this.desk);
    let in_order = d.in_order();
    let style = d.style;
    let fade = d.fade_secs();
    let last = d.last_mix();
    let can_undo = d.can_undo();
    let steer = d.steer();
    let set_on = d.set_view().playing;
    let master = s.decks.iter().position(|k| k.master).unwrap_or(0);
    let (from, to) = s.mix.as_ref().map(|m| (m.from, m.to)).unwrap_or((master, 1 - master));
    let beat = s.mix.as_ref().filter(|m| m.mixing && s.auto).and_then(|_| {
        let v = &s.decks[from];
        d.beat_at(from, v.heard).map(|(into, _)| (1.0 - (into * 60.0 / v.bpm.max(1.0)) as f32 / 0.2).clamp(0.0, 1.0))
    });
    let log = d.log();
    let whys: Vec<Option<String>> = s.up_next.iter().map(|r| d.choice_why(r.id)).collect();
    drop(d);
    let ups: Vec<_> = s.up_next.iter().map(|r| (r.clone(), this.covers.get(&mut lock(&this.desk), r))).collect();

    // the style it mixes in, or in order (the queue top to bottom, faded, no sync)
    let styles = [(Style::Easy, "EASY"), (Style::Normal, "NORMAL"), (Style::Bold, "BOLD")];
    let style_row = div()
        .flex()
        .gap(px(2.))
        .children(styles.into_iter().enumerate().map(|(i, (st, w))| {
            button(("style", i), w, !in_order && style == st, LIT, l).px(px(8.)).h(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
                let mut d = lock(&this.desk);
                d.set_in_order(false);
                d.style = st;
                drop(d);
                this.prefs.auto_dj_in_order = false;
                this.prefs.save();
                cx.notify();
            }))
        }))
        .child(button("in-order", "IN ORDER", in_order, LIT, l).px(px(8.)).h(px(20.)).tooltip(tip(format!("The queue played top to bottom: each record whole, faded out as the next fades in ({fade:.0} s), no beat sync. The queue done, it stops"))).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).set_in_order(true);
            this.prefs.auto_dj_in_order = true;
            this.prefs.save();
            cx.notify();
        })));
    let fades = in_order.then(|| {
        div().flex().gap(px(2.)).justify_end().children([2.0, 4.0, 6.0, 8.0, 12.0, 16.0].into_iter().enumerate().map(|(i, f)| {
            button(("fade", i), format!("{f:.0} s"), (f - fade).abs() < 0.01, LIT, l).px(px(6.)).h(px(18.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).set_fade_secs(f);
                this.prefs.auto_dj_fade = f;
                this.prefs.save();
                cx.notify();
            }))
        }))
    });
    let head = div().flex().items_center().child(words("AUTO DJ", 10., l.muted).font_weight(FontWeight::SEMIBOLD)).child(div().flex_1()).child(style_row);

    // the card: the decks, the move, its time; the tabs; Mix now, Not that, Pause
    let (what, status) = match (s.auto, s.mix.clone()) {
        (false, _) => ("Paused".to_owned(), String::new()),
        (true, None) => ("Listening".to_owned(), if s.decks[master].playing { "planning…" } else { "play a deck" }.to_owned()),
        (true, Some(m)) => (
            format!("{} · {} bar{}", m.kind.word(), m.bars, if m.bars == 1 { "" } else { "s" }),
            if m.mixing { format!("bar {:.0} / {}", m.bar.floor() + 1.0, m.bars) } else { format!("in {}:{:02}", m.starts_in as u64 / 60, m.starts_in as u64 % 60) },
        ),
    };
    let arrow = match beat {
        Some(k) => mix(l.muted, DECK[to], k),
        None => l.muted,
    };
    let plan_open = this.booth.plan_open;
    let line1 = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(chip(from))
        .child(symbol("go-next", 11., arrow))
        .child(chip(to))
        .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(c(l.text)).child(what))
        .child(words(status, 11.5, l.muted).font_family(MONO))
        .child(
            div().id("set-open").size(px(22.)).rounded(px(3.)).flex().items_center().justify_center().when(set_on, |d| d.bg(c(LIT))).hover(|s| s.bg(c(mix(l.raised, l.text, 0.08)))).tooltip(tip("Plan a set: the house picks and orders the records")).child(symbol("view-list", 12., l.text)).on_click(cx.listener(|this, _, _, cx| {
                this.overlay = Some(crate::overlays::Overlay::Set);
                cx.notify();
            })),
        )
        .child(
            div().id("plan-open").size(px(22.)).rounded(px(3.)).flex().items_center().justify_center().when(plan_open, |d| d.bg(c(LIT))).hover(|s| s.bg(c(mix(l.raised, l.text, 0.08)))).tooltip(tip("The plan: the move drawn out, with a hand on it  (P)")).child(symbol("x-office-presentation", 12., l.text)).on_click(cx.listener(move |this, _, _, cx| {
                this.booth.plan_open = !plan_open;
                cx.notify();
            })),
        );
    let tab = this.side.tab;
    let why = s.mix.as_ref().map(|m| m.why.clone()).filter(|w| !w.is_empty() && s.auto);
    let line2 = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().id("why").flex_1().min_w_0().truncate().text_size(px(11.)).text_color(c(l.muted)).children(why.clone()).when_some(why, |d, w| d.tooltip(tip(w))))
        .children(["MOVE", "NEXT", "LOG"].into_iter().enumerate().map(|(i, w)| {
            button(("auto-tab", i), w, tab == i, LIT, l).px(px(8.)).h(px(18.)).on_click(cx.listener(move |this, _, _, cx| {
                this.side.tab = i;
                cx.notify();
            }))
        }));
    let body: AnyElement = match tab {
        0 => timeline(s, from, to, l).h(px(70.)).into_any_element(),
        1 => up_next(ups, whys, l).into_any_element(),
        _ => auto_log(log, l).into_any_element(),
    };
    let planned = s.mix.as_ref().is_some_and(|m| !m.mixing);
    let ok = planned && s.auto;
    let big = |id: &'static str, w: &'static str, on: bool, enabled: bool| button(id, w, on, LIT, l).flex_1().h(px(26.)).when(!enabled, |b| b.opacity(0.4));
    let buttons = div()
        .flex()
        .gap(px(6.))
        .child(big("mix-now", "MIX NOW", false, ok).tooltip(tip("Start the mix on the next bar  (M)")).on_click(cx.listener(move |this, _, _, cx| {
            if ok {
                lock(&this.desk).mix_now();
            }
            cx.notify();
        })))
        .child(big("not-that", "NOT THAT", false, ok).tooltip(tip("Another record next  (S)")).on_click(cx.listener(move |this, _, _, cx| {
            if ok {
                lock(&this.desk).not_that();
            }
            cx.notify();
        })))
        .child(big("pause", if s.auto { "PAUSE" } else { "PAUSED" }, !s.auto, true).tooltip(tip("The Auto DJ stops mixing; the decks are yours  (A)")).on_click(cx.listener(|this, _, _, cx| {
            let mut d = lock(&this.desk);
            let on = d.snapshot().auto;
            d.set_auto(!on);
            cx.notify();
        })));
    let card = div().flex().flex_col().gap(px(6.)).p(px(10.)).rounded(px(3.)).bg(c(mix(l.panel, l.text, 0.03))).border_1().border_color(c(l.line)).child(line1).child(line2).child(body).child(buttons);

    // the hands on the planned move: skip, later, sooner, longer; undo
    let hand_list: [(&str, bool, String); 5] = [
        ("SKIP", ok, "Into the next record at the next bar, quickly".into()),
        ("LATER", ok, "Not now: two phrases later".into()),
        ("SOONER", ok, "A phrase sooner".into()),
        ("LONGER", ok, "The move twice as long".into()),
        ("UNDO", can_undo.is_some(), can_undo.clone().map_or("Go back on the last thing the Auto DJ changed".into(), |w| format!("Undo: {w}"))),
    ];
    let hands = div().flex().gap(px(4.)).children(hand_list.into_iter().enumerate().map(|(i, (w, enabled, t))| {
        button(("auto-hand", i), w, false, LIT, l).flex_1().h(px(22.)).when(!enabled, |b| b.opacity(0.4)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
            if enabled {
                let mut d = lock(&this.desk);
                match i {
                    0 => d.skip(),
                    1 => d.later(2),
                    2 => d.later(-1),
                    3 => d.longer(),
                    _ => d.undo(),
                }
            }
            cx.notify();
        }))
    }));
    // the room's word on the next records: lit while it holds; again takes it back
    let pips = ((steer.energy.abs() / 0.12).ceil() as usize).min(3);
    let room_words: [(&str, bool, &str); 4] = [
        ("LESS", steer.energy < 0.0, "Less energy in the next records (again: less still)"),
        ("MORE", steer.energy > 0.0, "More energy in the next records (again: more still)"),
        ("LIKE THIS", steer.like.is_some(), "More like the record playing (again: as before)"),
        ("DIFFERENT", steer.different, "Something different from it (again: as before)"),
    ];
    let auto = s.auto;
    let room = div().flex().items_center().gap(px(4.)).child(words("ROOM", 10., l.muted).font_weight(FontWeight::SEMIBOLD).w(px(40.))).children(room_words.into_iter().enumerate().map(|(i, (w, on, t))| {
        let w = if on && i < 2 { format!("{w} {}", "•".repeat(pips)) } else { w.to_string() };
        button(("room", i), w, on, LIT, l).flex_1().h(px(22.)).when(!auto, |b| b.opacity(0.4)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
            if auto {
                let mut d = lock(&this.desk);
                match (i, on) {
                    (0, _) => d.more_energy(-1),
                    (1, _) => d.more_energy(1),
                    (2, false) => d.more_like_this(),
                    (3, false) => d.something_different(),
                    _ => d.steer_neutral(),
                }
            }
            cx.notify();
        }))
    }));
    // the last transition, and a thumb on it
    let thumbs = last.map(|last| {
        let rated = last.rating;
        let about = format!("{} into {}", last.kind.word(), last.to.title);
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(c(l.muted)).child(format!("Last: {about}")))
            .child(button("rate-up", "GOOD ONE", rated == Some(1), 0x1E8F55, l).px(px(8.)).h(px(22.)).tooltip(tip(format!("The last mix worked: {about}"))).on_click(cx.listener(move |this, _, _, cx| {
                if rated.is_none() {
                    lock(&this.desk).rate(1);
                }
                cx.notify();
            })))
            .child(button("rate-down", "SO-SO", rated == Some(-1), 0xC8342C, l).px(px(8.)).h(px(22.)).tooltip(tip(format!("The last mix did not work: {about}"))).on_click(cx.listener(move |this, _, _, cx| {
                if rated.is_none() {
                    lock(&this.desk).rate(-1);
                }
                cx.notify();
            })))
    });
    panel(l).id("auto-dj").overflow_y_scroll().flex().flex_col().gap(px(8.)).p(px(10.)).child(head).children(fades).child(card).child(hands).child(room).children(thumbs)
}

/// What the Auto DJ would play next, best first, why each on hover.
fn up_next(ups: Vec<(wo_deskcore::Record, Option<std::path::PathBuf>)>, whys: Vec<Option<String>>, l: Look) -> Div {
    if ups.is_empty() {
        return div().h(px(70.)).child(words("Nothing lined up yet", 11.5, l.muted));
    }
    div().flex().flex_col().gap(px(2.)).children(ups.into_iter().zip(whys).enumerate().map(|(i, ((r, cover), why))| {
        let meta = if r.key.is_empty() { format!("{:.0}", r.bpm) } else { format!("{:.0}  {}", r.bpm, r.key) };
        let art: AnyElement = match cover {
            Some(p) => gpui::img(p).size(px(26.)).rounded(px(2.)).object_fit(gpui::ObjectFit::Cover).flex_none().into_any_element(),
            None => div().size(px(26.)).rounded(px(2.)).flex_none().bg(c(r.cover_rgb.unwrap_or(l.raised))).flex().items_center().justify_center().child(words(r.initials(), 9., 0xffffff)).into_any_element(),
        };
        div()
            .id(("next", i))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(art)
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(12.)).text_color(c(l.text)).child(r.title.clone())).child(div().truncate().text_size(px(10.5)).text_color(c(l.muted)).child(r.artist.clone())))
            .child(words(meta, 10.5, l.muted).font_family(MONO))
            .when_some(why, |d, w| d.tooltip(tip(w)))
    }))
}

/// What the Auto DJ has been doing, newest first: the time into the set and the line.
fn auto_log(log: Vec<wo_deskcore::autodj::LogLine>, l: Look) -> Div {
    if log.is_empty() {
        return div().h(px(70.)).child(words("It writes here as it plans and mixes", 11.5, l.muted));
    }
    div().flex().flex_col().gap(px(1.)).children(log.into_iter().rev().take(8).map(|line| {
        let t = line.at as u64;
        div()
            .flex()
            .gap(px(8.))
            .child(words(format!("{}:{:02}", t / 60, t % 60), 10.5, l.muted).font_family(MONO).w(px(38.)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(c(l.text)).child(line.text))
    }))
}

/// The transition drawn: each deck's level over the bars as the mix will move it, the bass's
/// change of hands, the bars, and where it is.
fn timeline(s: &Snapshot, from: usize, to: usize, l: Look) -> gpui::Canvas<()> {
    let m = s.mix.clone().filter(|_| s.auto);
    let auto = s.auto;
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window: &mut Window, cx| {
            let (x0, y0, w, h) = fx(b);
            paint::rect_r(window, x0, y0, w, h, 3., c_a(0, 0.24));
            let Some(m) = &m else {
                let say = if auto { "Each mix chosen from key, tempo and the phrases" } else { "The Auto DJ is paused: the decks are yours" };
                paint::text(window, cx, gpui::point(px(x0 + w / 2.), px(y0 + h / 2.)), 0.5, 0.5, say, 11., c(l.muted), FontWeight::NORMAL, false);
                return;
            };
            let bars = m.bars.max(1);
            let dim = if m.mixing { 1.0 } else { 0.5 };
            for bar in 0..=bars {
                let x = x0 + w * bar as f32 / bars as f32;
                let major = bar % 4 == 0;
                if bars <= 64 || major {
                    let t = if major { 7.0 } else { 4.0 };
                    rect(window, x, y0 + h - t, 1.0, t, c_a(0xffffff, if major { 0.22 } else { 0.1 }));
                }
            }
            let n = 48;
            let curve = |window: &mut Window, which: usize, col: u32| {
                let pts: Vec<(f32, f32)> = (0..=n)
                    .map(|i| {
                        let k = i as f64 / n as f64;
                        let lv = wo_deskcore::mix_levels_at(m.kind, m.bars, k);
                        let v = if which == 0 { lv.0 } else { lv.1 };
                        (x0 + w * k as f32, y0 + h - 6.0 - (h - 12.0) * v)
                    })
                    .collect();
                let mut area = pts.clone();
                area.push((x0 + w, y0 + h - 6.0));
                area.push((x0, y0 + h - 6.0));
                paint::poly(window, &area, c_a(col, 0.14 * dim));
                paint::line(window, &pts, 1.6, c_a(col, 0.95 * dim));
            };
            curve(window, 0, DECK[from]);
            curve(window, 1, DECK[to]);
            if let Some(sw) = m.swap_bar {
                let x = x0 + w * (sw / bars as f64) as f32;
                let passed = m.mixing && m.bar >= sw;
                paint::vline(window, x, y0 + 4.0, y0 + h - 4.0, if passed { 2.0 } else { 1.0 }, if passed { c(DECK[to]) } else { c_a(0xffffff, 0.5 * dim) });
                let (lx, ax) = if x > x0 + w - 40.0 { (x - 5.0, 1.0) } else { (x + 5.0, 0.0) };
                paint::text(window, cx, gpui::point(px(lx), px(y0 + 4.0)), ax, 0.0, "Bass", 9.5, c_a(l.text, dim), FontWeight::NORMAL, false);
            } else if m.kind == Transition::Cut {
                paint::text(window, cx, gpui::point(px(x0 + 6.0), px(y0 + 4.0)), 0.0, 0.0, "On the one", 9.5, c_a(l.text, dim), FontWeight::NORMAL, false);
            }
            if m.mixing {
                let k = (m.bar / bars as f64).clamp(0.0, 1.0) as f32;
                let x = x0 + w * k;
                rect(window, x - 4.0, y0, 8.0, h, c_a(0xffffff, 0.08));
                rect(window, x - 1.0, y0, 2.0, h, c(0xffffff));
            }
        },
    )
    .w_full()
}
