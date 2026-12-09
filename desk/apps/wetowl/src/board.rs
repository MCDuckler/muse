//! The BOARD room: the soundboard's sixteen pads of a bank, its banks, its level, STOP ALL;
//! a pad pressed with the mouse or F1–F8 (⇧: the lower two rows), held for a hold pad.
//! Right-click (or click an empty pad) opens the pad's card: how it plays, and its sound
//! from the house shelf, the account's own or the kit. apps/wetowl-desk/src/board.rs, ported.
use std::cell::Cell;

use gpui::{AnyElement, Context, Div, Entity, KeyDownEvent, KeyUpEvent, MouseButton, MouseUpEvent, SharedString, Window, canvas, div, prelude::*, px, uniform_list};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::input::{InputEvent, TextInput};
use wo_deskcore::board::{Colour, Mode, Pad, PadView, Quantise};

use crate::booth::{CUE, LIT, Look, button, slide, words};
use crate::paint::{c, c_a, mix};
use crate::{WetOwl, lock};

/// What the board keeps between frames.
pub struct BoardState {
    /// The pad whose card is open.
    pub edit: Option<(usize, usize)>,
    find: Entity<TextInput>,
    name: Entity<TextInput>,
    /// The name field's pad (its words are put in when another opens).
    named: Option<(usize, usize)>,
    /// The F-keys holding pads, and which.
    keys: Vec<(String, (usize, usize))>,
}

thread_local! {
    /// The pad held by the mouse (a hold pad stops when it is let go).
    static HELD: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

impl BoardState {
    pub fn new(window: &mut Window, cx: &mut Context<WetOwl>) -> Self {
        let find = cx.new(|cx| TextInput::new("", "Find a sound", cx));
        cx.subscribe_in(&find, window, |_: &mut WetOwl, _, _: &InputEvent, _, cx| cx.notify()).detach();
        let name = cx.new(|cx| TextInput::new("", "Its name", cx));
        cx.subscribe_in(&name, window, |this: &mut WetOwl, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Changed | InputEvent::Submit) {
                let Some((b, i)) = this.board.named else { return };
                let words: String = input.read(cx).text().to_uppercase().chars().take(24).collect();
                let mut d = lock(&this.desk);
                if let Some(mut pd) = d.board_doc().pad(b, i).cloned()
                    && pd.name != words
                {
                    pd.name = words;
                    d.board_set_pad(b, i, Some(pd));
                }
                cx.notify();
            }
        })
        .detach();
        BoardState { edit: None, find, name, named: None, keys: vec![] }
    }
}

pub fn colour(c: Colour) -> u32 {
    match c {
        Colour::A => 0x1C70DE,
        Colour::B => 0xE8822A,
        Colour::Accent => 0xE5394A,
        Colour::Teal => 0x1FB5A8,
        Colour::Violet => 0x8B5CF6,
        Colour::Orange => 0xF5B30B,
        Colour::White => 0xDADADF,
        Colour::Grey => 0x6B6B73,
    }
}

/// The kit's sounds (rendered by the Desk, every board has them).
const KIT: [(i64, &str); 5] = [(-1, "Riser · 4 bars"), (-2, "Sweep up"), (-3, "Sweep down"), (-4, "Hydrant"), (-5, "Impact")];

/// A pad's key: F1–F8 the top two rows, ⇧F1–F8 the lower two.
fn key_word(i: usize) -> String {
    if i < 8 { format!("F{}", i + 1) } else { format!("⇧F{}", i - 7) }
}

fn fkey(k: &str) -> Option<usize> {
    let n: usize = k.strip_prefix('f')?.parse().ok()?;
    (1..=8).contains(&n).then_some(n - 1)
}

impl WetOwl {
    /// F1–F8 (⇧: pads 9–16) pressed, on whatever page: the board's bank up.
    pub fn board_key_down(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = fkey(&e.keystroke.key) else { return };
        if e.is_held {
            return cx.stop_propagation();
        }
        let i = n + if e.keystroke.modifiers.shift { 8 } else { 0 };
        let mut d = lock(&self.desk);
        let at = (d.board_view().bank, i);
        d.board_press(at.0, at.1);
        drop(d);
        self.board.keys.push((e.keystroke.key.clone(), at));
        cx.stop_propagation();
        cx.notify();
    }

    pub fn board_key_up(&mut self, e: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if fkey(&e.keystroke.key).is_none() {
            return;
        }
        let mut d = lock(&self.desk);
        while let Some(n) = self.board.keys.iter().position(|(k, _)| *k == e.keystroke.key) {
            let (_, (b, p)) = self.board.keys.remove(n);
            d.board_release(b, p);
        }
        cx.notify();
    }

    fn open_pad(&mut self, at: (usize, usize), window: &mut Window, cx: &mut Context<Self>) {
        self.board.edit = Some(at);
        let name = lock(&self.desk).board_doc().pad(at.0, at.1).map(|p| p.name.clone()).unwrap_or_default();
        self.board.named = None;
        self.board.name.update(cx, |i, cx| i.set_text(name, cx));
        self.board.named = Some(at);
        let _ = window;
        cx.notify();
    }
}

pub fn view(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let v = lock(&this.desk).board_view();
    let desk = this.desk.clone();
    // the bar: banks, what is said, the level, stop all
    let said = v.said.clone().unwrap_or_else(|| "F1–F8 · ⇧F1–F8 · right-click a pad to set it".into());
    let lvl_desk = desk.clone();
    let bar = div()
        .flex_none()
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(4.))
        .children(v.banks.iter().enumerate().map(|(i, n)| {
            let w = if n.is_empty() { ["A", "B", "C", "D"][i.min(3)].to_owned() } else { n.clone() };
            button(("board-bank", i), w, v.bank == i, LIT, l).min_w(px(44.)).px(px(10.)).h(px(26.)).tooltip(tip("The bank on the pads and F1–F8")).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).board_set_bank(i);
                cx.notify();
            }))
        }))
        .child(div().flex_1().min_w_0().pl(px(12.)).truncate().text_size(px(11.)).text_color(c(if v.said.is_some() { CUE } else { l.muted })).child(said))
        .child(words("LEVEL", 10., l.muted))
        .child(slide(700, v.level, false, Some(0.8), l, move |x| lock(&lvl_desk).board_set_level(x)).w(px(180.)).h(px(22.)))
        .child(div().w(px(10.)))
        .child(button("board-stop", "STOP ALL", v.sounding > 0, CUE, l).w(px(96.)).h(px(26.)).tooltip(tip("Every pad quiet")).on_click(cx.listener(|this, _, _, cx| {
            lock(&this.desk).board_stop_all();
            cx.notify();
        })));
    let edit = this.board.edit;
    let bank = v.bank;
    let grid = div().flex_1().min_w_0().flex().flex_col().items_center().child(
        div().flex().flex_col().gap(px(8.)).h_full().max_w(px(900.)).w_full().children((0..4).map(|r| {
            div().flex_1().flex().gap(px(8.)).children((0..4).map(|k| {
                let i = r * 4 + k;
                pad_face(i, &v.pads[i], edit == Some((bank, i)), l, cx)
            }))
        })),
    );
    let card = edit.map(|at| pad_card(this, at, l, cx));
    // a hold pad stops when the mouse lets go, wherever
    let up = canvas(|_, _, _| (), move |_, _, window, _| {
        let desk = desk.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
            if phase.bubble()
                && let Some((b, p)) = HELD.take()
            {
                lock(&desk).board_release(b, p);
            }
        });
    })
    .size_0();
    div().flex_1().min_h_0().flex().flex_col().gap(px(10.)).p(px(10.)).bg(c(l.panel)).child(bar).child(div().flex_1().min_h_0().flex().gap(px(10.)).child(grid).children(card)).child(up)
}

fn pad_face(i: usize, pv: &PadView, editing: bool, l: Look, cx: &mut Context<WetOwl>) -> AnyElement {
    let face = div().id(("board-pad", i)).flex_1().h_full().rounded(px(6.)).relative().cursor_pointer().overflow_hidden();
    let open = cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
        let bank = lock(&this.desk).board_view().bank;
        this.open_pad((bank, i), window, cx);
    });
    let key = |col: gpui::Hsla| div().absolute().left(px(8.)).top(px(6.)).text_size(px(10.)).text_color(col).child(key_word(i));
    let Some(pad) = &pv.pad else {
        return face
            .bg(c(0x161618))
            .border_1()
            .border_color(c(if editing { l.text } else { l.line }))
            .flex()
            .items_center()
            .justify_center()
            .child(key(c(0x505056)))
            .child(div().text_size(px(22.)).text_color(c(0x505056)).child("+"))
            .on_mouse_down(MouseButton::Left, open)
            .into_any_element();
    };
    let col = colour(pad.colour);
    let lit = pv.lit.is_some();
    let ink = if lit && pad.colour != Colour::Grey { 0x101012 } else { l.text };
    let mut tags = vec![];
    if pad.mode != Mode::OneShot {
        tags.push(pad.mode.word().to_owned());
    }
    if pad.quantise != Quantise::Off {
        tags.push(format!("on {}", pad.quantise.word()));
    }
    if pad.choke > 0 {
        tags.push(format!("choke {}", pad.choke));
    }
    if pad.duck > 0.0 {
        tags.push("duck".into());
    }
    let name = if pad.name.is_empty() { format!("#{}", pad.sample) } else { pad.name.clone() };
    face.bg(if lit { c(col) } else { c_a(col, if pv.ready { 0.22 } else { 0.1 }) })
        .border(px(if editing { 2. } else { 1. }))
        .border_color(if editing { c(l.text) } else { c_a(col, 0.7) })
        .flex()
        .items_center()
        .justify_center()
        .child(key(c_a(ink, 0.7)))
        .child(div().px(px(8.)).truncate().text_size(px(15.)).text_color(c(ink)).child(name))
        .child(div().absolute().left(px(8.)).right(px(8.)).bottom(px(14.)).truncate().text_size(px(9.5)).text_color(c_a(ink, 0.7)).child(tags.join(" · ")))
        .when_some(pv.lit, |d, k| d.child(div().absolute().left(px(6.)).bottom(px(5.)).h(px(4.)).w(gpui::relative(k * 0.95)).rounded(px(2.)).bg(c_a(0, 0.55))))
        .when_some(pv.failed.clone(), |d, e| d.child(div().absolute().right(px(6.)).top(px(6.)).size(px(8.)).rounded_full().bg(c(CUE))).tooltip(tip(e)))
        .when(!pv.ready && pv.failed.is_none(), |d| d.child(div().absolute().right(px(8.)).top(px(4.)).text_size(px(11.)).text_color(c_a(ink, 0.7)).child("…")))
        .on_mouse_down(MouseButton::Right, open)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            let mut d = lock(&this.desk);
            let bank = d.board_view().bank;
            d.board_press(bank, i);
            HELD.set(Some((bank, i)));
            cx.notify();
        }))
        .into_any_element()
}

/// The open pad's card: how it plays; the sounds to put on it.
fn pad_card(this: &mut WetOwl, (bank, i): (usize, usize), l: Look, cx: &mut Context<WetOwl>) -> Div {
    let pad = lock(&this.desk).board_doc().pad(bank, i).cloned();
    let label = |s: &str| div().w(px(64.)).flex_none().text_size(px(10.)).text_color(c(l.muted)).child(s.to_owned());
    let row = |s: &str, what: AnyElement| div().h(px(26.)).flex().items_center().child(label(s)).child(div().flex_1().min_w_0().child(what));
    let set = move |f: fn(&mut Pad, usize), n: usize| {
        move |this: &mut WetOwl, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<WetOwl>| {
            let mut d = lock(&this.desk);
            if let Some(mut pd) = d.board_doc().pad(bank, i).cloned() {
                f(&mut pd, n);
                d.board_set_pad(bank, i, Some(pd));
            }
            cx.notify();
        }
    };
    let segs = |id: &'static str, names: Vec<String>, at: Option<usize>, f: fn(&mut Pad, usize), cx: &mut Context<WetOwl>| {
        div().flex().gap(px(2.)).children(names.into_iter().enumerate().map(|(n, w)| button(SharedString::from(format!("{id}-{n}")), w, at == Some(n), LIT, l).flex_1().h(px(22.)).on_click(cx.listener(set(f, n))))).into_any_element()
    };
    let mut card = div()
        .w(px(400.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(px(4.))
        .bg(c(l.ground))
        .border_1()
        .border_color(c(l.line))
        .child(
            div().flex().items_center().h(px(22.)).child(words(format!("PAD {} · {}", i + 1, key_word(i)), 11., l.muted)).child(div().flex_1()).child(div().id("board-card-close").size(px(22.)).rounded(px(3.)).flex().items_center().justify_center().hover(|s| s.bg(c(mix(l.ground, l.text, 0.08)))).tooltip(tip("Close")).child(symbol("window-close", 11., l.text)).on_click(cx.listener(|this, _, _, cx| {
                this.board.edit = None;
                cx.notify();
            }))),
        );
    if let Some(pd) = &pad {
        let gd = this.desk.clone();
        let dd = this.desk.clone();
        card = card
            .child(row("NAME", div().h(px(26.)).child(this.board.name.clone()).into_any_element()))
            .child(row("PLAYS", segs("board-mode", Mode::ALL.iter().map(|m| m.word().to_owned()).collect(), Mode::ALL.iter().position(|m| *m == pd.mode), |p, n| p.mode = Mode::ALL[n], cx)))
            .child(row("STARTS", segs("board-q", Quantise::ALL.iter().map(|q| q.word().to_owned()).collect(), Quantise::ALL.iter().position(|q| *q == pd.quantise), |p, n| p.quantise = Quantise::ALL[n], cx)))
            .child(row("CHOKE", segs("board-choke", ["–", "1", "2", "3", "4"].map(String::from).to_vec(), Some(pd.choke as usize), |p, n| p.choke = n as u8, cx)))
            .child(row(
                "COLOUR",
                div()
                    .flex()
                    .gap(px(4.))
                    .children(Colour::ALL.iter().enumerate().map(|(n, col)| {
                        div().id(("board-colour", n)).flex_1().h(px(22.)).rounded(px(3.)).bg(c(colour(*col))).cursor_pointer().when(pd.colour == *col, |d| d.border_2().border_color(c(l.text))).on_click(cx.listener(set(|p, n| p.colour = Colour::ALL[n], n)))
                    }))
                    .into_any_element(),
            ))
            .child(row(
                "GAIN",
                slide(701, pd.gain / 1.5, false, Some(1.0 / 1.5), l, move |g| {
                    let mut d = lock(&gd);
                    if let Some(mut p) = d.board_doc().pad(bank, i).cloned() {
                        p.gain = g * 1.5;
                        d.board_set_pad(bank, i, Some(p));
                    }
                })
                .w_full()
                .h(px(20.))
                .into_any_element(),
            ))
            .child(row(
                "DUCK",
                slide(702, pd.duck, false, Some(0.0), l, move |x| {
                    let mut d = lock(&dd);
                    if let Some(mut p) = d.board_doc().pad(bank, i).cloned() {
                        p.duck = if x < 0.03 { 0.0 } else { x };
                        d.board_set_pad(bank, i, Some(p));
                    }
                })
                .w_full()
                .h(px(20.))
                .into_any_element(),
            ))
            .child(div().pt(px(4.)).child(button("board-clear", "CLEAR PAD", false, CUE, l).w(px(110.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).board_set_pad(bank, i, None);
                cx.notify();
            }))));
    }
    // the sounds
    let q = this.board.find.read(cx).text().to_lowercase();
    let mut rows: Vec<(i64, String, String)> = KIT.iter().map(|(id, n)| (*id, (*n).to_owned(), "Kit".to_owned())).collect();
    let shelf_words = match lock(&this.desk).board_shelf() {
        Some(Ok(all)) => {
            rows.extend(all.iter().map(|s| (s.id, s.name.clone(), if s.house { s.group.clone().unwrap_or("House".into()) } else { "Mine".into() })));
            None
        }
        Some(Err(e)) => Some(format!("The house's sounds: {e}")),
        None => Some("Asking the house for its sounds…".to_owned()),
    };
    rows.retain(|(_, n, g)| q.is_empty() || n.to_lowercase().contains(&q) || g.to_lowercase().contains(&q));
    let n = rows.len();
    let had = pad.is_some();
    let list = uniform_list("board-sounds", n, cx.processor(move |_: &mut WetOwl, range: std::ops::Range<usize>, _, cx| {
        let l = crate::booth::look();
        range
            .map(|k| {
                let (id, name, group) = rows[k].clone();
                let nm = name.clone();
                div()
                    .id(("board-row", k))
                    .w_full()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(l.raised)))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(name))
                    .child(div().max_w(px(90.)).truncate().text_size(px(10.)).text_color(c(l.muted)).child(group))
                    .child(button(("board-hear", k), "▶", false, LIT, l).w(px(26.)).h(px(20.)).tooltip(tip("Hear it (again: stop)")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).board_audition(id);
                        cx.stop_propagation();
                        cx.notify();
                    })))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let mut d = lock(&this.desk);
                        // a new sound keeps how the pad plays; its words are the sound's
                        let pd = match d.board_doc().pad(bank, i).cloned() {
                            Some(old) => Pad { sample: id, name: Pad::new(id, &nm).name, in_ms: 0, out_ms: None, ..old },
                            None => Pad::new(id, &nm),
                        };
                        d.board_set_pad(bank, i, Some(pd));
                        drop(d);
                        this.open_pad((bank, i), window, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }))
    .flex_1();
    card.child(div().mt(px(6.)).pt(px(8.)).border_t_1().border_color(c(l.line)).child(words(if had { "CHANGE SOUND" } else { "PUT A SOUND ON IT" }, 10., l.muted)))
        .child(div().h(px(30.)).child(this.board.find.clone()))
        .child(list)
        .children(shelf_words.map(|w| div().text_size(px(11.)).text_color(c(l.muted)).child(w)))
}
