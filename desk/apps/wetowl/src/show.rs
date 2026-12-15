//! The SHOW room (K, or the top bar's SHOW): the stage's picture large under glass captions,
//! and the hands that perform the show, sent to the stage's director or taken by the Desk's
//! own where the stage is the Rust one:
//!
//!   NEVER THIS · WIDER · LESS · MORE · KEEP      (UNDO beside what was said)
//!   HIT · NEXT · BACK · MOSH                     LEVEL  HUE
//!   HOLD · STROBE (while held) · FREEZE · BLACK
//!
//! under them, in tabs: the hands, the dancers, the sets, the screen; under the picture
//! what may come next, the favourites, the rotation and MilkDrop; the Auto DJ in the
//! corner, so a set runs on while the show is played. apps/wetowl-desk/src/show.rs, ported.
use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, Entity, FontWeight, MouseButton, MouseUpEvent, SharedString, Stateful, Window, canvas, div, prelude::*, px, uniform_list};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::input::{InputEvent, TextInput};
use wo_deskcore::{MilkFilter, MilkHand, ShowBoard, ShowHand, Snapshot, StageView};

use crate::booth::{LIT, Look, button, knob, panel, words};
use crate::paint::{c, c_a, mix};
use crate::{WetOwl, lock};

const HOT: u32 = 0xFF5A4E;
const WARM: u32 = 0xF6C445;
const OK: u32 = 0x1E8F55;

/// How long what the stage said stays up.
const SAID_FOR: Duration = Duration::from_secs(8);

/// What the show room keeps between frames.
pub struct ShowState {
    /// Stage, Rotation, Favourites.
    pub room: usize,
    /// Hands, Dancers, Sets, Screen.
    pub tab: usize,
    /// What the stage said last (its number), and when.
    said: (u32, Option<Instant>),
    milk_list: bool,
    milk_filter: MilkFilter,
    milk_query: Entity<TextInput>,
}

thread_local! {
    /// STROBE held down by the mouse.
    static STROBE: Cell<bool> = const { Cell::new(false) };
}

impl ShowState {
    pub fn new(window: &mut Window, cx: &mut Context<WetOwl>) -> Self {
        let milk_query = cx.new(|cx| TextInput::new("", "Search the presets", cx));
        cx.subscribe_in(&milk_query, window, |_: &mut WetOwl, _, _: &InputEvent, _, cx| cx.notify()).detach();
        ShowState { room: 0, tab: 0, said: (0, None), milk_list: false, milk_filter: MilkFilter::All, milk_query }
    }
}

fn section(w: &str, l: Look) -> Div {
    words(w.to_uppercase(), 10.5, l.muted).font_weight(FontWeight::SEMIBOLD)
}

fn hint(w: impl Into<SharedString>, l: Look) -> Div {
    div().text_size(px(12.)).text_color(c(mix(l.muted, l.panel, 0.25))).child(w.into())
}

fn card(l: Look) -> Div {
    panel(l).p(px(12.)).flex().flex_col().gap(px(8.)).overflow_hidden()
}

/// A row of choices, one lit.
fn seg(id: &str, names: &[String], chosen: Option<usize>, usable: bool, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&mut WetOwl, usize) + Clone + 'static) -> Div {
    div().flex().flex_wrap().gap(px(2.)).children(names.iter().enumerate().map(|(i, n)| {
        let pick = pick.clone();
        button(SharedString::from(format!("{id}-{i}")), n.clone(), chosen == Some(i), LIT, l).px(px(10.)).h(px(24.)).when(!usable, |b| b.opacity(0.45)).on_click(cx.listener(move |this, _, _, cx| {
            if usable {
                pick(this, i);
            }
            cx.notify();
        }))
    }))
}

fn hand(this: &mut WetOwl, h: ShowHand) {
    lock(&this.desk).show(h);
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, l: Look, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let (v, board) = {
        let mut d = lock(&this.desk);
        (d.stage(), d.show_board())
    };
    if v.stages > 0 && crate::side::picture(this, window, cx).is_some() {
        this.side.seen = true;
    }
    if v.told.said_n != this.show.said.0 {
        this.show.said = (v.told.said_n, Some(Instant::now()));
    }
    let room = this.show.room;
    let names: Vec<String> = ["Stage", "Rotation", "Favourites"].map(String::from).to_vec();
    let tabs = div().flex().items_center().gap(px(14.)).child(seg("show-room", &names, Some(room), true, l, cx, |this, i| {
        this.show.room = i;
        // a tab pressed again: out of a scene's page, back to all of them
        this.show_scene = None;
    })).when(room != 0, |d| d.child(hint("kept in this Desk's show — the stage plays it at once", l)));
    let left: AnyElement = if room == 2 && v.rust {
        crate::faves::room(this, l, cx).into_any_element()
    } else if room >= 1 {
        crate::rotation::room(this, snap, l, window, cx).into_any_element()
    } else {
        div().flex_1().min_h_0().flex().flex_col().gap(px(6.)).child(big_picture(this, &v, board.as_ref(), l, cx)).child(cards(this, &v, board.as_ref(), l, cx)).into_any_element()
    };
    let right = div()
        .w(px(520.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(judge(this, &v, l, cx))
        .child(perform(this, &v, l, cx))
        .child(room_tabs(this, &v, l, cx))
        .child(crate::side::auto_dj(this, snap, l, cx).h(px(280.)).flex_none());
    let desk = this.desk.clone();
    let strobe_up = canvas(|_, _, _| (), move |_, _, window, _| {
        let desk = desk.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
            if phase.bubble() && STROBE.replace(false) {
                lock(&desk).show(ShowHand::Strobe(false));
            }
        });
    })
    .size_0();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .gap(px(6.))
        .relative()
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(tabs).child(left))
        .child(right)
        .child(strobe_up)
        .children(this.show.milk_list.then(|| milk_library(this, l, cx)))
}

fn glass(l: Look) -> Div {
    let _ = l;
    div().h(px(30.)).px(px(10.)).flex().items_center().gap(px(8.)).rounded(px(8.)).bg(c_a(0x101116, 0.72)).border_1().border_color(c_a(0xffffff, 0.1))
}

fn big_picture(this: &mut WetOwl, v: &StageView, board: Option<&ShowBoard>, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let on = v.stages > 0;
    let pic = if on { this.side.current() } else { None };
    let shown = pic.is_some();
    let (state_icon, ink, state) = match (on, v.starting) {
        (true, _) if v.blackout => ("system-shutdown", HOT, "Blackout"),
        (true, _) if v.freeze => ("weather-snow", WARM, "Frozen"),
        (true, _) => ("", 0xE5202A, "Live"),
        (false, true) => ("weather-clear", WARM, "Starting"),
        _ => ("weather-clear", l.muted, "Closed"),
    };
    let look_words = match (on, v.untold) {
        (true, true) => "an older stage: it says nothing of its look".to_owned(),
        (true, false) => v.told.look.clone().or_else(|| v.scene.clone()).unwrap_or_else(|| "—".into()),
        _ => String::new(),
    };
    let caption = glass(l)
        .absolute()
        .left(px(12.))
        .top(px(12.))
        .max_w(gpui::relative(0.7))
        .child(if state_icon.is_empty() { div().size(px(8.)).rounded_full().bg(c(ink)).into_any_element() } else { symbol(state_icon, 13., ink).into_any_element() })
        .child(words(state, 10.5, mix(l.text, 0x808080, 0.2)).font_weight(FontWeight::SEMIBOLD))
        .when(!look_words.is_empty(), |d| d.child(div().min_w_0().truncate().text_size(px(13.)).text_color(c(0xffffff)).child(look_words)))
        .when(v.held, |d| d.child(words("Held", 10.5, WARM).font_weight(FontWeight::SEMIBOLD)));
    let open = on || v.starting;
    let full = on.then(|| if v.told.full { format!("Full screen{}", v.told.screen.as_ref().map(|s| format!(" · {s}")).unwrap_or_default()) } else { "In a window".to_owned() });
    let top_right = div()
        .absolute()
        .right(px(12.))
        .top(px(12.))
        .flex()
        .gap(px(8.))
        .children(full.map(|f| glass(l).child(words(f, 10.5, 0xb0b0b8))))
        .when(open, |d| d.child(glass(l).id("show-stage-open").cursor_pointer().child(symbol("weather-clear", 12., 0xffffff)).child(words(if open { "Close the stage" } else { "Open the stage" }, 11., 0xffffff)).on_click(cx.listener(move |this, _, _, cx| {
            let mut d = lock(&this.desk);
            if open { d.close_stage() } else { d.open_stage() }
            cx.notify();
        }))));
    let foot = (on && board.is_some()).then(|| {
        let b = board.unwrap();
        let k = (b.bars_on.rem_euclid(16) as f32 + 1.0) / 16.0;
        let next = b.coming.first().map_or("the director's choice".to_owned(), |c| c.0.clone());
        glass(l)
            .absolute()
            .left(px(12.))
            .right(px(12.))
            .bottom(px(12.))
            .h(px(40.))
            .child(words("Next", 10.5, 0xa0a0a8).font_weight(FontWeight::SEMIBOLD))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(c(0xffffff)).child(next))
            .child(words(format!("{} bar{} on", b.bars_on, if b.bars_on == 1 { "" } else { "s" }), 11.5, 0xa0a0a8).font_family(crate::paint::MONO))
            .child(div().w(px(140.)).h(px(4.)).rounded(px(2.)).bg(c_a(0xffffff, 0.12)).child(div().h_full().w(px(140. * k)).rounded(px(2.)).bg(c_a(0xffffff, 0.7))))
            .child(button("cut-now", "CUT NOW", false, LIT, l).w(px(100.)).h(px(28.)).tooltip(tip("The next look, now  (.)")).on_click(cx.listener(|this, _, _, cx| {
                hand(this, ShowHand::Next);
                cx.notify();
            })))
    });
    let empty = (!shown).then(|| {
        let (say, ink) = match (&v.trouble, v.starting) {
            (Some(why), _) => (why.clone(), WARM),
            (None, true) => ("The stage window is opening…".to_owned(), l.muted),
            (None, false) => ("The stage is closed".to_owned(), 0xe0e0e6),
        };
        let closed = !v.starting && !on;
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .when(closed, |d| d.child(symbol("weather-clear", 40., 0x707078)))
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(c(ink)).child(say))
            .when(closed && v.trouble.is_none(), |d| d.child(div().text_size(px(13.)).text_color(c(0x9a9aa2)).child("The show plays in a window of its own, here or on a second screen")))
            .when(closed, |d| {
                d.child(button("show-open-big", "OPEN THE STAGE", true, OK, l).w(px(190.)).h(px(40.)).on_click(cx.listener(|this, _, _, cx| {
                    lock(&this.desk).open_stage();
                    cx.notify();
                })))
            })
    });
    panel(l).flex_1().min_h_0().p(px(10.)).flex().items_center().justify_center().child(
        div()
            .relative()
            .size_full()
            .rounded(px(6.))
            .overflow_hidden()
            .bg(c(0))
            .border_1()
            .border_color(c_a(0xffffff, 0.08))
            .when_some(pic, |d, p| d.child(gpui::img(p).size_full().object_fit(gpui::ObjectFit::Contain)))
            .when(on && v.blackout, |d| d.child(div().absolute().inset_0().bg(c_a(0, 0.92))))
            .children(empty)
            .child(caption)
            .child(top_right)
            .children(foot),
    )
}

/// Under the picture: what may come, the favourites, the rotation, MilkDrop.
fn cards(this: &mut WetOwl, v: &StageView, board: Option<&ShowBoard>, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let row = div().h(px(200.)).flex_none().flex().gap(px(6.));
    // the WetOwl app's stage directs itself: one card saying what the Rust one brings
    if !v.rust {
        let rust_here = v.rust_here;
        return row.child(
            card(l)
                .flex_1()
                .child(section("Directed by the Desk", l))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(div().text_size(px(15.)).child("With the Rust stage the Desk directs the show"))
                        .child(hint("What comes next, your favourites and the rotation show here, and MilkDrop plays on it", l))
                        .child(if rust_here {
                            button("use-rust", "USE THE RUST STAGE", false, LIT, l).w(px(200.)).h(px(32.)).on_click(cx.listener(|this, _, _, cx| {
                                lock(&this.desk).set_rust_stage(true);
                                cx.notify();
                            }))
                        } else {
                            div().id("no-rust").child(hint("(it is not installed beside this Desk)", l))
                        }),
                ),
        );
    }
    let not_here = "Open the stage: the director starts with it";
    let centre = |w: &str| div().flex_1().flex().items_center().justify_center().px(px(6.)).child(div().w_full().min_w_0().flex().justify_center().child(hint(w.to_owned(), l).min_w_0().text_center().whitespace_normal()));
    let coming = card(l).flex_1().min_w_0().child(section("Coming up", l)).child(match board {
        Some(b) if !b.coming.is_empty() => div().flex().flex_col().gap(px(10.)).children(b.coming.iter().enumerate().map(|(i, (w, _))| {
            div().flex().items_center().gap(px(10.)).child(words((i + 1).to_string(), 11., l.muted).font_family(crate::paint::MONO)).child(div().min_w_0().truncate().text_size(px(13.)).text_color(c(if i == 0 { l.text } else { mix(l.text, l.panel, 0.25) })).child(w.clone()))
        })),
        Some(_) => centre("The director picks when the stage shows"),
        None => centre(not_here),
    });
    let usable = v.stages > 0;
    let faves = card(l).flex_1().min_w_0().child(section("Favourites", l)).child(match board {
        Some(b) if !b.faves.is_empty() => div().id("show-faves").flex_1().overflow_y_scroll().flex().flex_col().children(b.faves.iter().enumerate().map(|(i, (id, w))| {
            let id = id.clone();
            div()
                .id(("fave", i))
                .h(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(6.))
                .rounded(px(4.))
                .when(usable, |d| d.cursor_pointer().hover(|s| s.bg(c_a(0xffffff, 0.05))))
                .tooltip(tip("Put it on, held until let go"))
                .child(symbol("emblem-favorite", 13., HOT))
                .child(div().min_w_0().truncate().text_size(px(13.)).child(w.clone()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if usable {
                        hand(this, ShowHand::Fave(id.clone()));
                    }
                    cx.notify();
                }))
        })),
        Some(_) => div().id("show-faves").flex_1().child(centre("KEEP a look to have it here")),
        None => div().id("show-faves").flex_1().child(centre(not_here)),
    });
    let rotation = card(l)
        .flex_1()
        .min_w_0()
        .child(div().flex().items_center().child(section("Rotation", l)).child(div().flex_1()).child(button("rotation-edit", "EDIT ›", false, LIT, l).px(px(8.)).h(px(20.)).tooltip(tip("The rotation: how often everything comes")).on_click(cx.listener(|this, _, _, cx| {
            this.show.room = 1;
            cx.notify();
        }))))
        .child(match board {
            Some(b) if !b.rotation.is_empty() => div().flex().flex_col().gap(px(6.)).children(b.rotation.iter().take(7).map(|(name, level)| {
                div().flex().items_center().child(div().w(px(120.)).flex_none().truncate().text_size(px(12.)).child(name.clone())).child(div().flex_1().h(px(4.)).rounded(px(2.)).bg(c_a(0xffffff, 0.07)).child(div().h_full().w(gpui::relative(level.clamp(0.0, 1.0))).rounded(px(2.)).bg(c_a(0xffffff, 0.3 + 0.6 * level.clamp(0.0, 1.0)))))
            })),
            Some(_) => centre("—"),
            None => centre(not_here),
        });
    row.child(coming).child(faves).child(rotation).child(milk_card(this, l, cx))
}

/// The judging of the look on: never again (wider), less, more, kept; what it said.
fn judge(this: &mut WetOwl, v: &StageView, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let on = v.stages > 0;
    let judges = on && !v.untold && v.told.look.is_some();
    let hands: [(&str, &str, u32, bool, ShowHand); 5] = [
        ("NEVER THIS", "never again", HOT, judges, ShowHand::Never),
        ("WIDER", "reach further", LIT, judges && v.told.wider, ShowHand::Wider),
        ("LESS", "half as often", LIT, judges, ShowHand::Less),
        ("MORE", "twice as often", LIT, judges, ShowHand::More),
        ("KEEP", "a favourite", OK, judges, ShowHand::Keep),
    ];
    let fresh = this.show.said.1.is_some_and(|t| t.elapsed() < SAID_FOR);
    if fresh {
        let at = this.show.said.1.unwrap();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID_FOR.saturating_sub(at.elapsed()) + Duration::from_millis(50)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    let said = (on && fresh).then(|| v.told.said.clone()).flatten();
    let foot = match said {
        Some(w) => div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(c(0xFCEBC0)).child(w))
            .when(v.told.undo, |d| {
                d.child(button("show-undo", "UNDO", false, LIT, l).w(px(80.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
                    hand(this, ShowHand::Undo);
                    cx.notify();
                })))
            }),
        None => hint(if judges { "The director learns from these for the rest of the show" } else { "Judging works on a stage that is showing" }, l),
    };
    card(l)
        .flex_none()
        .child(div().flex().child(section("Judge the look", l)).child(div().flex_1()).when(on && !judges, |d| d.child(hint("needs a newer stage", l))))
        .child(div().flex().gap(px(8.)).children(hands.into_iter().enumerate().map(|(i, (w, sub, col, usable, h))| {
            div()
                .id(("judge", i))
                .flex_1()
                .h(px(50.))
                .rounded(px(4.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(c(if col == LIT { l.raised } else { mix(l.raised, col, 0.25) }))
                .border_1()
                .border_color(c(if col == LIT { l.line } else { mix(l.line, col, 0.5) }))
                .when(usable, |d| d.cursor_pointer().hover(|s| s.bg(c(mix(l.raised, 0xffffff, 0.08)))))
                .when(!usable, |d| d.opacity(0.4))
                .child(words(w, 11.5, l.text).font_weight(FontWeight::SEMIBOLD))
                .child(words(sub, 10., l.muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if usable {
                        hand(this, h.clone());
                    }
                    cx.notify();
                }))
        })))
        .child(foot)
}

fn perform(this: &mut WetOwl, v: &StageView, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let on = v.stages > 0;
    let strobe = STROBE.get();
    let hands: [(&str, &str, bool, Option<ShowHand>, &str); 8] = [
        ("HIT", "starred", false, Some(ShowHand::Hit), "The flash  (H)"),
        ("NEXT", "media-skip-forward", false, Some(ShowHand::Next), "The next scene  (.)"),
        ("BACK", "media-skip-backward", false, Some(ShowHand::Previous), "The scene before  (,)"),
        ("MOSH", "view-dual", false, Some(ShowHand::Mosh), "The next scene, datamoshed in  (J)"),
        ("HOLD", "changes-prevent", v.held, Some(ShowHand::Hold(!v.held)), "The scene on, held  (L)"),
        ("STROBE", "view-reveal", strobe, None, "The strobe, while held"),
        ("FREEZE", "weather-snow", v.freeze, Some(ShowHand::Freeze(!v.freeze)), "The picture held still  (V)"),
        ("BLACK", "system-shutdown", v.blackout, Some(ShowHand::Blackout(!v.blackout)), "Blackout  (B)"),
    ];
    let btn = |i: usize, (w, ic, lit, h, t): (&'static str, &'static str, bool, Option<ShowHand>, &'static str), cx: &mut Context<WetOwl>| {
        let col = if w == "BLACK" { HOT } else { LIT };
        let b = div()
            .id(("perform", i))
            .flex_1()
            .h(px(40.))
            .rounded(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .bg(c(if lit && on { col } else { l.raised }))
            .border_1()
            .border_color(c(l.line))
            .when(on, |d| d.cursor_pointer().hover(|s| s.border_color(c(mix(l.line, 0xffffff, 0.3)))))
            .when(!on, |d| d.opacity(0.4))
            .tooltip(tip(t))
            .child(symbol(ic, 12., l.text))
            .child(words(w, 11., l.text).font_weight(FontWeight::SEMIBOLD));
        match h {
            Some(h) => b.on_click(cx.listener(move |this, _, _, cx| {
                if on {
                    hand(this, h.clone());
                }
                cx.notify();
            })),
            None => b.on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                if on {
                    STROBE.set(true);
                    hand(this, ShowHand::Strobe(true));
                }
                cx.notify();
            })),
        }
    };
    let (mut r0, mut r1) = (div().flex().gap(px(8.)), div().flex().gap(px(8.)));
    for (i, h) in hands.into_iter().enumerate() {
        if i < 4 {
            r0 = r0.child(btn(i, h, cx));
        } else {
            r1 = r1.child(btn(i, h, cx));
        }
    }
    let knobs = v.hands.as_ref().map(|h| {
        let (d1, d2) = (this.desk.clone(), this.desk.clone());
        let k = |name: &str, shown: String, el: gpui::Canvas<()>, t: &str| div().id(SharedString::from(format!("light-{name}"))).flex_1().flex().flex_col().items_center().gap(px(2.)).tooltip(tip(t.to_owned())).when(!on, |d| d.opacity(0.4)).child(el.size(px(40.))).child(words(name.to_owned(), 10.5, l.muted)).child(words(shown, 11., l.muted).font_family(crate::paint::MONO));
        div()
            .w(px(112.))
            .flex_none()
            .flex()
            .child(k("Level", format!("{:.0} %", h.level * 100.0), knob(800, h.level, false, 1.0, l, move |x| lock(&d1).show(ShowHand::Level(x))), "A master over everything: the stage dims by it. Drag; a double click for full"))
            .child(k("Hue", if h.hue < 0.005 { "own".into() } else { format!("{:.0}°", h.hue * 360.0) }, knob(801, h.hue, false, 0.0, l, move |x| lock(&d2).show(ShowHand::Hue(x))), "A turn of the palette's colours. Drag; a double click for the record's own"))
    });
    card(l).flex_none().child(section("Perform", l)).child(div().flex().gap(px(12.)).child(div().flex_1().flex().flex_col().gap(px(8.)).child(r0).child(r1)).children(knobs))
}

/// Under PERFORM, in tabs: the hands, the dancers, the sets, the screen; what is held and
/// LET GO ALL over all four.
fn room_tabs(this: &mut WetOwl, v: &StageView, l: Look, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let on = v.stages > 0 && !v.untold;
    let names: Vec<String> = ["Hands", "Dancers", "Sets", "Screen"].map(String::from).to_vec();
    let held = v.told.holds;
    let letgo = (on && held > 0).then(|| {
        let t = v.hands.as_ref().map_or("Every hold let go: the director has it all".to_owned(), |h| format!("Held: {}. Let go: the director has it all", h.holds.join(", ")));
        div().flex().items_center().gap(px(10.)).child(words(if held == 1 { "1 held".to_owned() } else { format!("{held} held") }, 11.5, WARM)).child(button("show-letgo", "LET GO ALL", false, LIT, l).w(px(100.)).h(px(24.)).tooltip(tip(t)).on_click(cx.listener(|this, _, _, cx| {
            hand(this, ShowHand::LetGo);
            cx.notify();
        })))
    });
    let body: AnyElement = match this.show.tab {
        1 => dancers_tab(v, l, cx).into_any_element(),
        2 => sets_tab(this, v, on, l, cx),
        3 => screen_tab(v, on, l, cx).into_any_element(),
        _ => hands_tab(v, on, l, cx).into_any_element(),
    };
    card(l).id("show-tabs").flex_1().min_h_0().child(div().flex().items_center().child(seg("show-tab", &names, Some(this.show.tab), true, l, cx, |this, i| this.show.tab = i)).child(div().flex_1()).children(letgo)).child(div().id("show-tab-body").flex_1().min_h_0().overflow_y_scroll().child(body))
}

fn label_row(w: &str, t: &str, what: impl IntoElement, l: Look) -> Div {
    div().flex().items_start().min_h(px(26.)).child(div().id(SharedString::from(format!("row-{w}"))).w(px(74.)).flex_none().pt(px(6.)).tooltip(tip(t.to_owned())).child(section(w, l))).child(div().flex_1().min_w_0().child(what))
}

fn hands_tab(v: &StageView, on: bool, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let Some(h) = &v.hands else {
        return hint("These hands are the Rust stage's: the Desk directs it", l);
    };
    const FX: [(&str, Option<&str>); 5] = [("Own", None), ("Kaleido", Some("kaleidoscope")), ("Slit", Some("slit")), ("Mosh", Some("mosh")), ("None", Some("none"))];
    let fx_names: Vec<String> = FX.iter().map(|f| f.0.to_owned()).collect();
    let mut unders: Vec<(String, Option<String>)> = vec![("Rotation".into(), None)];
    for g in &h.unders {
        let w = match g.as_str() {
            "milk" => "MilkDrop",
            "video" => "Footage",
            "field.sun" => "Sun",
            _ => "Cover",
        };
        unders.push((w.to_owned(), Some(g.clone())));
    }
    let under: AnyElement = if unders.len() == 1 {
        hint("the rotation's: no MilkDrop or cover on this stage", l).into_any_element()
    } else {
        let names: Vec<String> = unders.iter().map(|u| u.0.clone()).collect();
        let chosen = unders.iter().position(|u| u.1 == h.under);
        let keys: Vec<Option<String>> = unders.iter().map(|u| u.1.clone()).collect();
        seg("under", &names, chosen, on, l, cx, move |this, i| hand(this, ShowHand::Under(keys[i].clone()))).into_any_element()
    };
    const AT: [(&str, &str); 4] = [("Now", "now"), ("Beat", "beat"), ("Bar", "bar"), ("Phrase", "phrase")];
    let at_names: Vec<String> = AT.iter().map(|a| a.0.to_owned()).collect();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(4.))
        .child(label_row("Effect", "An effect held over whatever comes, till let go; Own: each look its own", seg("fx-hold", &fx_names, FX.iter().position(|f| f.1 == h.effect.as_deref()), on, l, cx, |this, i| hand(this, ShowHand::Effect(FX[i].1.map(str::to_owned)))), l))
        .child(label_row("Under", "One background held under every scene, till let go; Rotation: the director's choice", under, l))
        .child(label_row("Land on", "When what you put on lands (a favourite): on the master's next beat, bar or phrase — at once while nothing plays", seg("land-on", &at_names, AT.iter().position(|a| a.1 == h.land_on), true, l, cx, |this, i| hand(this, ShowHand::LandOn(AT[i].1.to_owned()))), l))
        .children(h.pending.as_ref().map(|w| div().text_size(px(12.)).text_color(c(WARM)).child(format!("Waiting: {w}"))))
}

/// Who dances: each record its own lead (a mix), or one alone; who may be in the mix.
pub fn dancers_tab(v: &StageView, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let Some(h) = &v.hands else {
        return hint("The dancers are the Rust stage's: the Desk directs it", l);
    };
    let mut who: Vec<(String, Option<String>)> = vec![("Mix".into(), None)];
    who.extend(h.dancers.iter().map(|(id, name, _)| (name.clone(), Some(id.clone()))));
    let names: Vec<String> = who.iter().map(|w| w.0.clone()).collect();
    let chosen = who.iter().position(|w| w.1 == h.dancer);
    let keys: Vec<Option<String>> = who.iter().map(|w| w.1.clone()).collect();
    let in_mix = div().flex().flex_wrap().gap(px(6.)).children(h.dancers.iter().enumerate().map(|(i, (id, name, on))| {
        let (id, on) = (id.clone(), *on);
        let t = if on { format!("{name} may lead in a mix: click to keep them out") } else { format!("{name} never leads in a mix: click to let them in") };
        button(("in-mix", i), name.clone(), on, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
            hand(this, ShowHand::DancerOn(id.clone(), !on));
            cx.notify();
        }))
    }));
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(4.))
        .child(label_row("Lead", "Who leads: each record its own (Mix), or one alone", seg("dancer", &names, chosen, true, l, cx, move |this, i| hand(this, ShowHand::Dancer(keys[i].clone()))), l))
        .child(label_row("In the mix", "Who may lead in a mix", in_mix, l))
        .child(hint("Kept for the next show. Their moves: the Dancer scene's page (Rotation)", l))
}

fn sets_tab(this: &mut WetOwl, v: &StageView, on: bool, l: Look, cx: &mut Context<WetOwl>) -> AnyElement {
    if v.rust {
        return crate::faves::sets_panel(this, l, cx).into_any_element();
    }
    // a WetOwl app's stage: its own sets, switched between
    let mut sets: Vec<(String, String)> = vec![(String::new(), "As shipped".to_owned())];
    sets.extend(v.told.sets.iter().map(|s| (s.id.clone(), s.name.clone())));
    let on_set = v.told.set.clone().unwrap_or_default();
    let names: Vec<String> = sets.iter().map(|s| s.1.clone()).collect();
    let keys: Vec<String> = sets.iter().map(|s| s.0.clone()).collect();
    seg("set", &names, keys.iter().position(|k| *k == on_set), on, l, cx, move |this, i| hand(this, ShowHand::Set(keys[i].clone()))).pt(px(4.)).into_any_element()
}

fn screen_tab(v: &StageView, on: bool, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let mut screens: Vec<(String, String)> = vec![(String::new(), "Window".to_owned())];
    screens.extend(v.told.screens.iter().map(|s| (s.name.clone(), format!("{} {}×{}", s.name, s.w, s.h))));
    let on_screen = if v.told.full { v.told.screen.clone().unwrap_or_else(|| "?".into()) } else { String::new() };
    let shown_on = if v.stages > 0 { on_screen } else { v.kept_screen.clone().unwrap_or_default() };
    let names: Vec<String> = screens.iter().map(|s| s.1.clone()).collect();
    let keys: Vec<String> = screens.iter().map(|s| s.0.clone()).collect();
    let picker = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(seg("screen", &names, keys.iter().position(|k| *k == shown_on), on, l, cx, move |this, i| hand(this, if keys[i].is_empty() { ShowHand::Full(false) } else { ShowHand::Screen(keys[i].clone()) })))
        .when_some((!on).then(|| v.kept_screen.clone()).flatten(), |d, k| d.child(hint(format!("opens full screen on {k}"), l)));
    let mut col = div().flex().flex_col().gap(px(10.)).pt(px(4.)).child(label_row("Screen", "The screen the show fills", picker, l));
    if v.rust_here {
        let names = vec!["WetOwl app".to_owned(), format!("Rust · {} scenes", wo_deskcore::RUST_SCENES.len())];
        col = col.child(label_row(
            "Stage",
            "The WetOwl app's stage, or the Rust one (the Desk directing)",
            div().flex().flex_col().gap(px(4.)).child(seg("stage-kind", &names, Some(v.rust as usize), true, l, cx, |this, i| lock(&this.desk).set_rust_stage(i == 1))).when_some(v.why.clone().filter(|_| v.rust), |d, w| d.child(hint(w, l))),
            l,
        ));
    }
    col
}

/// MilkDrop on the Rust stage: the preset on, and the hands on it.
fn milk_card(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let m = lock(&this.desk).milk();
    let hold = if m.locked {
        Some(("held for good", WARM))
    } else if m.held {
        Some(("held till the drop", l.muted))
    } else {
        None
    };
    let (w, ink) = if m.presets == 0 {
        ("No presets here".to_owned(), l.muted)
    } else if !m.ok {
        ("The stage has no MilkDrop helper (wetowl-milk)".to_owned(), l.muted)
    } else if let Some(tr) = &m.trouble {
        (tr.clone(), WARM)
    } else {
        (m.preset.clone().unwrap_or_else(|| "—".into()), l.text)
    };
    let head = div().flex().items_center().gap(px(10.)).child(section("MilkDrop", l)).child(div().flex_1()).when_some(hold.filter(|_| m.on), |d, (w, col)| d.child(words(w, 11., col))).when(m.on, |d| d.child(words(format!("{:.0} fps", m.fps), 11., l.muted).font_family(crate::paint::MONO)));
    let mut cardd = card(l).flex_1().min_w_0().child(head).child(div().text_size(px(13.)).text_color(c(ink)).line_clamp(2).child(w));
    if m.presets == 0 || !m.ok {
        return cardd;
    }
    let lock_tip = if m.locked {
        "Held for good: nothing changes it but you — click: let go"
    } else if m.held {
        "Held till the next drop or hit (you picked it) — click: let the director change it now"
    } else {
        "The director changes the preset — click: hold this one for good"
    };
    let hands: [(&str, Option<MilkHand>, bool, &str); 8] = [
        ("media-skip-backward", Some(MilkHand::Previous), false, "The preset before"),
        ("media-skip-forward", Some(MilkHand::Next), false, "The next preset"),
        ("media-playlist-shuffle", Some(MilkHand::Another), false, "Another, at random"),
        ("emblem-favorite", Some(MilkHand::Favourite), m.favourite, "A favourite: comes more often"),
        ("window-close", Some(MilkHand::Off), false, "Never this one again"),
        ("changes-prevent", Some(MilkHand::Hold), m.locked || m.held, lock_tip),
        ("starred", Some(MilkHand::Accents(!m.accents)), m.accents, "The beat on it (accents)"),
        ("view-list", None, this.show.milk_list, "The library"),
    ];
    cardd = cardd.child(div().flex_1()).child(div().flex().gap(px(4.)).children(hands.into_iter().enumerate().map(|(i, (ic, h, lit, t))| {
        div().id(("milk", i)).flex_1().max_w(px(40.)).h(px(30.)).rounded(px(3.)).flex().items_center().justify_center().bg(c(if lit { LIT } else { l.raised })).border_1().border_color(c(l.line)).cursor_pointer().hover(|s| s.border_color(c(mix(l.line, 0xffffff, 0.3)))).tooltip(tip(t)).child(symbol(ic, 13., l.text)).on_click(cx.listener(move |this, _, _, cx| {
            match &h {
                Some(h) => lock(&this.desk).milk_hand(h.clone()),
                None => this.show.milk_list = !this.show.milk_list,
            }
            cx.notify();
        }))
    })));
    cardd
}

/// MilkDrop's library, over the page by its card: searched, a preset put on (and held), a
/// favourite or switched off.
fn milk_library(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let m = lock(&this.desk).milk();
    let every = [0i64, 4, 8, 16, 32, 64];
    let every_names: Vec<String> = ["Never", "4", "8", "16", "32", "64 bars"].map(String::from).to_vec();
    let rated_names: Vec<String> = ["Any", "1+", "2+", "3+", "4+", "5"].map(String::from).to_vec();
    let toggles: [(&str, bool, MilkHand, &str); 3] = [
        ("Cut on drops & hits", m.cut_on_drop, MilkHand::CutOnDrop(!m.cut_on_drop), "A drop or a hit cuts to another (else the clock alone)"),
        ("Move with the beat", m.accents, MilkHand::Accents(!m.accents), "In a loud part the preset's own motion is pushed on the kick, the bar or the snare; a build pushes in, a drop bursts"),
        ("Favourites only", m.favourites_only, MilkHand::FavouritesOnly(!m.favourites_only), "The director keeps to the starred presets"),
    ];
    let filters = [(format!("All {}", m.presets), MilkFilter::All, "Every preset"), (format!("♥ {}", m.favourites), MilkFilter::Favourites, "The favourites"), (format!("Off {}", m.offs), MilkFilter::Off, "The ones switched off"), (format!("Rated {}+", m.min_rating.round()), MilkFilter::Rated, "Only what the director may pick by rating")];
    let q = this.show.milk_query.read(cx).text().to_string();
    let filter = this.show.milk_filter;
    let rows = lock(&this.desk).milk_search(&q, 1000, filter);
    let n = rows.len();
    let list = uniform_list("milk-rows", n, cx.processor(move |_: &mut WetOwl, range: std::ops::Range<usize>, _, cx| {
        let l = crate::booth::look();
        range
            .map(|k| {
                let r = rows[k].clone();
                let (p1, p2, p3) = (r.path.clone(), r.path.clone(), r.path.clone());
                div()
                    .id(("milk-row", k))
                    .group("milk-row")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(r.on, |d| d.bg(c_a(0xffffff, 0.08)))
                    .hover(|s| s.bg(c_a(0xffffff, 0.05)))
                    .child(div().id(("milk-fave", k)).size(px(24.)).flex().items_center().justify_center().tooltip(tip("A favourite: comes more often")).child(symbol(if r.favourite { "emblem-favorite" } else { "emblem-favorite-symbolic" }, 13., if r.favourite { HOT } else { l.muted })).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).milk_hand(MilkHand::FavouriteOf(p1.clone()));
                        cx.stop_propagation();
                        cx.notify();
                    })))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(c(if r.off { l.muted } else { l.text })).child(r.name.clone()))
                    .child(button(("milk-off", k), "Off", r.off, HOT, l).w(px(40.)).h(px(20.)).when(!r.off, |b| b.opacity(0.).group_hover("milk-row", |s| s.opacity(1.))).tooltip(tip("Never put on by the director")).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).milk_hand(MilkHand::OffOf(p2.clone()));
                        cx.stop_propagation();
                        cx.notify();
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).milk_hand(MilkHand::Pick(p3.clone()));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }))
    .flex_1();
    div()
        .id("milk-library")
        .occlude()
        .child(lumen_ui::glass::occluder())
        .absolute()
        .right(px(526.))
        .bottom(px(210.))
        .w(px(460.))
        .h(px(620.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .rounded(px(10.))
        .bg(c(0x101116))
        .border_1()
        .border_color(c_a(0xffffff, 0.11))
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex().items_center().child(section("MilkDrop", l)).child(div().flex_1()).child(div().id("milk-close").size(px(24.)).flex().items_center().justify_center().rounded(px(4.)).hover(|s| s.bg(c_a(0xffffff, 0.08))).child(symbol("window-close", 11., l.text)).on_click(cx.listener(|this, _, _, cx| {
            this.show.milk_list = false;
            cx.notify();
        }))))
        .child(hint("When it changes: a hit or a drop cuts, a breakdown blends, a new record too", l))
        .child(div().flex().items_center().child(div().w(px(110.)).text_size(px(12.)).child("A new one every")).child(seg("milk-every", &every_names, every.iter().position(|n| *n == m.every_bars), true, l, cx, move |this, i| lock(&this.desk).milk_hand(MilkHand::Every(every[i])))))
        .child(div().flex().flex_wrap().gap(px(5.)).children(toggles.into_iter().enumerate().map(|(i, (w, on, h, t))| {
            button(("milk-toggle", i), w, on, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).milk_hand(h.clone());
                cx.notify();
            }))
        })))
        .child(div().flex().items_center().child(div().id("milk-rated-tip").w(px(110.)).text_size(px(12.)).tooltip(tip("Only presets their author rated this or better (the originals rate themselves 1 to 5; under 3 is mostly the dull ones)")).child("Rated")).child(seg("milk-rated", &rated_names, Some(m.min_rating.round().clamp(0.0, 5.0) as usize), true, l, cx, |this, i| lock(&this.desk).milk_hand(MilkHand::MinRating(i as f64)))))
        .child(div().h(px(1.)).bg(c_a(0xffffff, 0.06)))
        .child(div().h(px(32.)).child(this.show.milk_query.clone()))
        .child(div().flex().flex_wrap().gap(px(5.)).children(filters.into_iter().enumerate().map(|(i, (w, f, t))| {
            button(("milk-filter", i), w, filter == f, LIT, l).px(px(10.)).h(px(22.)).tooltip(tip(t)).on_click(cx.listener(move |this, _, _, cx| {
                this.show.milk_filter = if this.show.milk_filter == f { MilkFilter::All } else { f };
                cx.notify();
            }))
        })))
        .child(hint(format!("{n} presets · a click puts one on, held till the next drop"), l))
        .child(list)
}
