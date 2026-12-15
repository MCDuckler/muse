//! The pages that come over the booth, as modals over a deeper scrim: the keys, the
//! settings, PLAN A SET, the controllers, following rekordbox. apps/wetowl-desk/src/
//! overlays.rs, set_page.rs, controllers.rs, rekordbox.rs, ported.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, Window, canvas, div, prelude::*, px, uniform_list};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::{self, Mode};
use wo_control::{Kind, Learning};
use wo_deskcore::audio::{Cue, CueAt, Route};
use wo_deskcore::follow::{IN_STEP_MS, Link, RELEASES};
use wo_deskcore::set::{Arc, Keys, SetShape};
use wo_deskcore::{FollowHere, FollowView, Rkbx, WaveStyle, XfSide};

use crate::booth::{LIT, Look, button, look, words};
use crate::paint::{self, MONO, c, c_a, fx, mix, mmss};
use crate::{WetOwl, lock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Keys,
    Settings,
    /// PLAN A SET.
    Set,
    /// The controllers: what is plugged in, its controls, the monitor.
    Controllers,
    /// Following rekordbox: on and off, what it needs, how it goes.
    Rekordbox,
}

impl Overlay {
    fn title(self) -> &'static str {
        match self {
            Overlay::Keys => "Keys",
            Overlay::Settings => "Settings",
            Overlay::Set => "Plan a set",
            Overlay::Controllers => "Controllers",
            Overlay::Rekordbox => "Follow rekordbox",
        }
    }
}

/// What the overlays keep between frames.
pub struct OverlayState {
    pub set_shape: SetShape,
    /// The controllers page's tab: map by hand, its controls.
    ctl_tab: usize,
    /// What is here for following, looked at every few seconds while the page is up.
    here: Option<(Instant, FollowHere)>,
    rekordbox_seen: Option<(Instant, bool)>,
    follow_failed: Option<String>,
}

impl Default for OverlayState {
    fn default() -> Self {
        OverlayState { set_shape: SetShape::default(), ctl_tab: 0, here: None, rekordbox_seen: None, follow_failed: None }
    }
}

/// The keys, by where they act.
const KEYS: [(&str, &[(&str, &str)]); 4] = [
    ("Decks", &[("1 2", "Play 1 / 2"), ("Q W", "Sync 1 / 2"), ("Z X", "Start 1 / 2 in step"), ("F G", "The bass off and on, 1 / 2"), ("[ ]", "A 16-beat loop on 1 / 2")]),
    ("Mixer and Auto DJ", &[("← →", "The crossfader"), ("⇧← ⇧→", "Nudge the master"), ("A", "The Auto DJ on and off"), ("M Space", "Mix now"), ("S N", "Not that: another record next"), ("P", "The plan: the move drawn out")]),
    ("Show", &[("H B", "A hit · the blackout"), (", .", "The scene before / after"), ("J", "Mosh into the next"), ("L V", "Hold the scene · freeze")]),
    ("Booth", &[("Ctrl 1 2", "Listen · Perform"), ("?", "These keys"), ("Ctrl ,", "The settings"), ("C", "The stage and the Auto DJ folded away"), ("E", "The effects"), ("+ −", "The waveforms zoomed in / out"), ("↑ ↓ ↵", "The browser's rows · load"), ("Ctrl F", "Search the crate (the sidebar's field)"), ("Esc", "Close what is over the page")]),
];

/// A menu's choice on the settings page (a sound output, a pair).
#[derive(Clone, PartialEq, Debug)]
pub enum Pick {
    MasterOut(Option<String>),
    MasterCh(u32),
    CueNone,
    CueSplit,
    CueOut(Option<String>),
    CueCh(u32),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct OverlayPick(pub Pick);

impl WetOwl {
    pub fn on_overlay_pick(&mut self, a: &OverlayPick, _: &mut Window, cx: &mut Context<Self>) {
        let mut d = lock(&self.desk);
        let mut route = d.audio_view().prefs.route.clone();
        match a.0.clone() {
            Pick::MasterOut(n) => {
                route.master = n;
                route.master_ch = 0;
            }
            Pick::MasterCh(ch) => route.master_ch = ch,
            Pick::CueNone => route.cue = Cue::None,
            Pick::CueSplit => route.cue = Cue::Split,
            Pick::CueOut(n) => {
                // the master's own output: its next pair
                let ch = if n == route.master { route.master_ch + 2 } else { 0 };
                route.cue = Cue::Device { name: n, ch };
            }
            Pick::CueCh(c2) => {
                if let Cue::Device { ch, .. } = &mut route.cue {
                    *ch = c2;
                }
            }
        }
        d.set_audio_choice(false, route);
        drop(d);
        cx.notify();
    }

    pub fn toggle_overlay(&mut self, o: Overlay, cx: &mut Context<Self>) {
        self.overlay = if self.overlay == Some(o) { None } else { Some(o) };
        cx.notify();
    }
}

/// The overlay on, over everything: a scrim (a click on it closes), the card, its title and ×.
pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let which = this.overlay?;
    let l = look();
    let vw = f32::from(window.viewport_size().width);
    let vh = f32::from(window.viewport_size().height);
    let (w, h) = match which {
        Overlay::Keys => (800.0, 620.0),
        Overlay::Settings => ((vw - 80.0).clamp(620.0, 1120.0), (vh - 80.0).min(720.0)),
        Overlay::Set => ((vw - 80.0).min(1180.0), (vh - 80.0).min(720.0)),
        Overlay::Controllers => ((vw - 80.0).min(1080.0), (vh - 80.0).min(680.0)),
        Overlay::Rekordbox => ((vw - 80.0).clamp(620.0, 980.0), (vh - 80.0).min(700.0)),
    };
    let body: AnyElement = match which {
        Overlay::Keys => keys(l).into_any_element(),
        Overlay::Settings => settings(this, l, w, cx).into_any_element(),
        Overlay::Set => set_page(this, l, cx).into_any_element(),
        Overlay::Controllers => controllers(this, l, w, cx).into_any_element(),
        Overlay::Rekordbox => rekordbox(this, l, cx).into_any_element(),
    };
    let card = div()
        .id("overlay-card")
        .occlude()
        .overflow_hidden()
        .w(px(w))
        .h(px(h))
        .flex()
        .flex_col()
        .rounded(px(if theme::mode() == Mode::Rekordbox { 4. } else { 14. }))
        .bg(c(l.panel))
        .border_1()
        .border_color(c(l.line))
        .shadow_lg()
        .p(px(24.))
        .text_color(c(l.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .h(px(32.))
                .mb(px(12.))
                .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(which.title()))
                .child(div().flex_1())
                .child(div().id("overlay-close").size(px(28.)).rounded(px(6.)).flex().items_center().justify_center().hover(|s| s.bg(c(mix(l.panel, l.text, 0.08)))).tooltip(tip("Close  (Esc)")).child(symbol("window-close", 14., l.text)).on_click(cx.listener(|this, _, _, cx| {
                    this.overlay = None;
                    cx.notify();
                }))),
        )
        .child(div().flex_1().min_h_0().overflow_hidden().child(body));
    Some(
        div()
            .id("overlay-scrim")
            // over the controls: their glass (drawn above the app) left out meanwhile
            .child(lumen_ui::glass::occluder())
            .absolute()
            .inset_0()
            .bg(c_a(0, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.overlay = None;
                cx.notify();
            }))
            .child(card)
            .into_any_element(),
    )
}

// ---- small parts ----

fn section(w: &str, l: Look) -> Div {
    div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(l.muted)).child(crate::booth::heading(w))
}

fn faint(s: impl Into<SharedString>, l: Look) -> Div {
    div().text_size(px(11.5)).text_color(c(mix(l.muted, l.panel, 0.2))).child(s.into())
}

/// A row of choices, one lit; a click calls `pick` with its place.
fn seg(id: &'static str, names: &[&str], chosen: Option<usize>, l: Look, cx: &mut Context<WetOwl>, pick: impl Fn(&mut WetOwl, usize, &mut Context<WetOwl>) + Clone + 'static) -> Div {
    div().flex().gap(px(2.)).children(names.iter().enumerate().map(|(i, n)| {
        let pick = pick.clone();
        button(SharedString::from(format!("{id}-{i}")), n.to_string(), chosen == Some(i), LIT, l).px(px(10.)).h(px(26.)).on_click(cx.listener(move |this, _, _, cx| {
            pick(this, i, cx);
            cx.notify();
        }))
    }))
}

/// A setting's row: its name (and a word under it), then what sets it.
fn row(name: &str, hint: &str, what: impl IntoElement, l: Look) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(16.))
        .py(px(6.))
        .child(div().w(px(170.)).flex_none().flex().flex_col().child(div().text_size(px(13.)).child(name.to_string())).when(!hint.is_empty(), |d| d.child(faint(hint.to_string(), l))))
        .child(div().flex_1().min_w_0().child(what))
}

fn keycap(k: &str, l: Look) -> Div {
    div()
        .min_w(px(26.))
        .h(px(24.))
        .px(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(c(if l.dark { 0x262830 } else { 0xf4f4f6 }))
        .border_1()
        .border_color(c(l.line))
        .shadow_sm()
        .text_size(px(12.))
        .font_family(MONO)
        .font_weight(FontWeight::SEMIBOLD)
        .child(k.to_string())
}

/// The keys as keycaps, grouped in two columns.
fn keys(l: Look) -> Div {
    let group = |g: usize| {
        let (name, rows) = KEYS[g];
        div().flex().flex_col().gap(px(8.)).mb(px(18.)).child(section(name, l)).children(rows.iter().map(|(k, what)| {
            div().flex().items_center().child(div().w(px(128.)).flex().gap(px(5.)).children(k.split(' ').map(|cap| keycap(cap, l)))).child(div().text_size(px(13.)).text_color(c(l.muted)).child(what.to_string()))
        }))
    };
    div().flex().gap(px(32.)).child(div().flex_1().flex().flex_col().child(group(0)).child(group(2))).child(div().flex_1().flex().flex_col().child(group(1)).child(group(3)))
}

// ---- the settings ----

/// An output's channel pairs, as words: "1/2", "3/4", …
fn pairs(channels: u32) -> Vec<(u32, String)> {
    (0..(channels.max(2) / 2)).map(|i| (i * 2, format!("{}/{}", i * 2 + 1, i * 2 + 2))).collect()
}

/// A drop-down: its words, a menu of `items` under it.
fn drop_down(id: &'static str, shown: String, w: f32, l: Look, items: Vec<(String, Pick, bool)>) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(w))
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(3.))
        .bg(c(l.well))
        .border_1()
        .border_color(c(l.line))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(shown))
        .child(symbol("go-down", 10., l.muted))
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            let items = items.iter().map(|(w, p, on)| Item::new(w.clone(), OverlayPick(p.clone())).checked(*on)).collect();
            menu::open(window, e.position, items, cx);
        })
}

fn settings(this: &mut WetOwl, l: Look, w: f32, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let two = w >= 1000.0;
    let left = general(this, l, cx);
    let right = sound(this, l, cx);
    if two {
        div().id("settings").size_full().flex().gap(px(36.)).child(div().id("set-left").w(px(540.)).flex_none().overflow_y_scroll().child(left)).child(div().w(px(1.)).bg(c(l.line))).child(div().id("set-right").flex_1().min_w_0().overflow_y_scroll().child(right))
    } else {
        div().id("settings").size_full().overflow_y_scroll().flex().flex_col().gap(px(24.)).child(left).child(right)
    }
}

/// The look, the stage, the gear and the house, the build.
fn general(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let d = lock(&this.desk);
    let v = d.stage();
    let controllers = d.controllers();
    let following = d.following();
    let house = d.house().map(|(s, u)| (s.trim_start_matches("https://").to_owned(), u.map(str::to_owned)));
    drop(d);
    let rekordbox = theme::mode() == Mode::Rekordbox;
    let stage_open = v.stages > 0 || v.starting;
    let follow_words = match &following {
        Some(f) => summary(f).1,
        None => "Off: the show can follow rekordbox".to_owned(),
    };
    let build = wo_update::this_build();
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(section("Look", l))
        .child(row(
            "The booth",
            "rekordbox's greys, or Lumen's (light or dark as the system)",
            seg("set-look", &["rekordbox", "Lumen"], Some(!rekordbox as usize), l, cx, |_, i, _| {
                if i == 0 {
                    theme::set_mode(Mode::Rekordbox);
                } else {
                    theme::set_mode(Mode::System);
                }
                crate::prefs::set_look(i == 0);
            }),
            l,
        ))
        .child(div().h(px(12.)))
        .child(section("Stage", l))
        .child(row(
            "The stage",
            if v.rust_here { "The Rust one: the Desk directs it" } else { "The WetOwl app's (the Rust stage is not installed here)" },
            if v.rust_here {
                seg("set-stage", &["WetOwl app", "Rust"], Some(v.rust as usize), l, cx, |this, i, _| lock(&this.desk).set_rust_stage(i == 1))
            } else {
                div()
            },
            l,
        ))
        .child(row(
            "Its window",
            "",
            button("set-stage-open", if stage_open { "CLOSE THE STAGE" } else { "OPEN THE STAGE" }, false, LIT, l).w(px(180.)).h(px(26.)).on_click(cx.listener(move |this, _, _, cx| {
                let mut d = lock(&this.desk);
                if stage_open {
                    d.close_stage();
                } else {
                    d.open_stage();
                }
                cx.notify();
            })),
            l,
        ))
        .child(div().h(px(12.)))
        .child(section("Gear and house", l))
        .child(row(
            "Controllers",
            "",
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .when(controllers.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(c(l.muted)).child("None found: plug one in")))
                .children(controllers.iter().take(2).map(|ct| {
                    let w = match &ct.trouble {
                        None => format!("{} · {}", ct.name, ct.layout),
                        Some(why) => format!("{}: {why}", ct.name),
                    };
                    div().flex().items_center().gap(px(6.)).child(symbol("input-gaming", 13., if ct.trouble.is_none() { 0x2EC16B } else { 0xE59A3E })).child(div().truncate().text_size(px(13.)).child(w))
                }))
                .child(button("set-controllers", "CONTROLLERS…", false, LIT, l).w(px(130.)).h(px(24.)).tooltip(tip("What is plugged in, its controls, and the monitor")).on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(Overlay::Controllers, cx)))),
            l,
        ))
        .child(row(
            "rekordbox",
            "",
            div().flex().flex_col().gap(px(4.)).child(div().text_size(px(13.)).child(follow_words)).child(button("set-rekordbox", "REKORDBOX…", false, LIT, l).w(px(130.)).h(px(24.)).tooltip(tip("Follow a set played in rekordbox: on and off, what it needs")).on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(Overlay::Rekordbox, cx)))),
            l,
        ))
        .child(row(
            "The house",
            "",
            match house {
                Some((server, user)) => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(symbol("user-home", 13., 0x2EC16B))
                    .child(div().flex_1().truncate().text_size(px(13.)).child(user.map(|u| format!("{u} at {server}")).unwrap_or(server)))
                    .child(button("set-sign-out", "SIGN OUT", false, LIT, l).w(px(90.)).h(px(24.)).on_click(cx.listener(|this, _, _, cx| {
                        lock(&this.desk).sign_out();
                        cx.notify();
                    }))),
                None => div().text_size(px(13.)).text_color(c(l.muted)).child("Not signed in: the browser's left column signs in"),
            },
            l,
        ))
        .child(div().h(px(16.)))
        .child({
            // the build, and keeping it up to date
            let state = crate::UPDATES.get().map(wo_update::Updater::state);
            let on = state.as_ref().is_some_and(|s| !matches!(s, wo_update::State::Off(_)));
            let ready = matches!(state, Some(wo_update::State::Ready(_)));
            let busy = matches!(state, Some(wo_update::State::Checking | wo_update::State::Fetching(..)));
            let said = state.as_ref().map_or_else(|| "updates off".into(), wo_update::State::words);
            if busy {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(faint(format!("WetOwl {} · {} · {said}", env!("CARGO_PKG_VERSION"), build.words()), l)))
                .when(on, |d| {
                    d.child(button("set-update", if ready { "RESTART NOW" } else { "CHECK FOR UPDATES" }, ready, LIT, l).w(px(150.)).h(px(26.)).when(busy, |b| b.opacity(0.5)).tooltip(tip(said.clone())).on_click(cx.listener(move |_, _, _, cx| {
                        let Some(u) = crate::UPDATES.get() else { return };
                        if ready {
                            if u.restart() {
                                cx.quit();
                            }
                        } else if !busy {
                            u.check_now();
                        }
                        cx.notify();
                    })))
                })
        })
}

/// Where the sound goes, the headphones; the booth; the waveforms.
fn sound(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let d = lock(&this.desk);
    let v = d.audio_view();
    let tempo_secs = d.tempo_return_secs();
    drop(d);
    let names: Vec<String> = v.outputs.iter().map(|o| o.name.clone()).collect();
    let channels_of = |name: &Option<String>| -> u32 {
        match name {
            Some(n) => v.outputs.iter().find(|o| &o.name == n).map_or(2, |o| o.channels.max(2)),
            None => v.outputs.iter().find(|o| o.is_default).map_or(2, |o| o.channels.max(2)),
        }
    };
    let own = "The system's own".to_owned();
    let route = v.prefs.route.clone();
    let start = v.route.clone().unwrap_or_default();
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(section("Sound", l))
        .child(row(
            "Where it goes",
            "",
            seg("set-sound-auto", &["Automatic", "Chosen"], Some((!v.prefs.auto) as usize), l, cx, move |this, i, _| {
                let mut d = lock(&this.desk);
                let prefs_route = d.audio_view().prefs.route.clone();
                d.set_audio_choice(i == 0, if i == 0 { prefs_route } else { start.clone() });
            }),
            l,
        ));
    if v.prefs.auto {
        if let Some(why) = &v.why {
            col = col.child(div().text_size(px(12.)).text_color(c(l.text)).child(why.clone()));
        }
    } else {
        // the master: an output and its pair
        let mut outs = vec![(own.clone(), Pick::MasterOut(None), route.master.is_none())];
        outs.extend(names.iter().map(|n| (n.clone(), Pick::MasterOut(Some(n.clone())), route.master.as_ref() == Some(n))));
        let ps = pairs(channels_of(&route.master));
        let now = ps.iter().find(|(ch, _)| *ch == route.master_ch).map_or("1/2".to_owned(), |p| p.1.clone());
        let chs = ps.iter().map(|(ch, w)| (w.clone(), Pick::MasterCh(*ch), *ch == route.master_ch)).collect();
        col = col.child(row("Master", "", div().flex().gap(px(6.)).child(drop_down("set-master-out", route.master.clone().unwrap_or(own.clone()), 260., l, outs)).child(drop_down("set-master-ch", now, 80., l, chs)), l));
        // the headphones: none, split, or an output and its pair
        let shown = match &route.cue {
            Cue::None => "None".to_owned(),
            Cue::Split => "Split: left ear, master right".to_owned(),
            Cue::Device { name, .. } => name.clone().unwrap_or(own.clone()),
        };
        let mut cues = vec![("None".to_owned(), Pick::CueNone, route.cue == Cue::None), ("Split: left ear, master right".to_owned(), Pick::CueSplit, route.cue == Cue::Split)];
        for n in std::iter::once(None).chain(names.iter().cloned().map(Some)) {
            let on = matches!(&route.cue, Cue::Device { name, .. } if *name == n);
            cues.push((n.clone().unwrap_or(own.clone()), Pick::CueOut(n), on));
        }
        let mut phones = div().flex().gap(px(6.)).child(drop_down("set-cue-out", shown, 260., l, cues));
        if let Cue::Device { name, ch } = &route.cue {
            let ps = pairs(channels_of(name));
            let now = ps.iter().find(|(c2, _)| c2 == ch).map_or(format!("{}/{}", ch + 1, ch + 2), |p| p.1.clone());
            let chs = ps.iter().map(|(c2, w)| (w.clone(), Pick::CueCh(*c2), c2 == ch)).collect();
            phones = phones.child(drop_down("set-cue-ch", now, 80., l, chs));
        }
        col = col.child(row("Headphones", "", phones, l));
    }
    // how it is
    let st = v.state;
    let master = v.route.as_ref().and_then(|r| r.master.clone()).unwrap_or("the system's own output".into());
    let phones = match st.cue {
        CueAt::Nowhere => "no headphones".to_owned(),
        CueAt::Split => "the headphones split: left ear, master right".to_owned(),
        CueAt::SameDevice => match v.route.as_ref().map(|r: &Route| &r.cue) {
            Some(Cue::Device { ch, .. }) => format!("the headphones on its {}/{}", ch + 1, ch + 2),
            _ => "the headphones on it too".to_owned(),
        },
        CueAt::SecondCard => "the headphones on a second card".to_owned(),
    };
    col = col.child(div().text_size(px(12.)).text_color(c(l.muted)).child(format!("Now: {master} ({} channels), {phones}", st.channels)));
    if let Some(said) = &v.said {
        col = col.child(div().text_size(px(12.)).text_color(c(0xE59A3E)).child(said.clone()));
    }
    if st.gaps > 0 && st.cue == CueAt::SecondCard {
        col = col.child(div().text_size(px(12.)).text_color(c(0xE59A3E)).child(format!("The headphones' card ran dry {} times", st.gaps)));
    }
    if v.headphones {
        col = col.child(faint(
            if v.console_mixes {
                "A deck's CUE puts it in the headphones, before its fader. The console's own HEADPHONES knobs blend them with the master."
            } else {
                "A deck's CUE puts it in the headphones, before its fader. MIX (beside the crossfader) blends them with the master; LEVEL is their level."
            },
            l,
        ));
    }
    let xf_off = this.prefs.xf_assign() == [XfSide::Thru; 2];
    let secs = [2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
    let at = secs.iter().position(|s| (s - tempo_secs).abs() < 0.01);
    col.child(div().h(px(16.)))
        .child(section("Booth", l))
        .child(row(
            "Show's picture",
            "Beside the browser (C folds every side panel away)",
            seg("set-side-stage", &["Shown", "Hidden"], Some(!this.prefs.stage_panel as usize), l, cx, |this, i, _| {
                this.prefs.stage_panel = i == 0;
                this.prefs.save();
            }),
            l,
        ))
        .child(row(
            "Auto DJ panel",
            "",
            seg("set-side-auto", &["Shown", "Hidden"], Some(!this.prefs.club_auto_dj as usize), l, cx, |this, i, _| {
                this.prefs.club_auto_dj = i == 0;
                this.prefs.save();
            }),
            l,
        ))
        .child(row(
            "Crossfader",
            "Off: both channels THRU, the channel faders mix (the Auto DJ still mixes its own way)",
            seg("set-crossfader", &["On", "Off"], Some(xf_off as usize), l, cx, |this, i, _| {
                this.prefs.crossfader_off = false;
                this.prefs.crossfader_assign = if i == 1 { [XfSide::Thru; 2] } else { XfSide::USUAL };
                lock(&this.desk).set_crossfader_assign(this.prefs.crossfader_assign);
                this.prefs.save();
            }),
            l,
        ))
        .child(row(
            "Auto Gain",
            "Every record measured (EBU R128) and turned to −14 LUFS; its value under TRIM, dragged to set it by hand",
            seg("set-auto-gain", &["On", "Off"], Some(!this.prefs.auto_gain as usize), l, cx, |this, i, _| {
                this.prefs.auto_gain = i == 0;
                lock(&this.desk).set_auto_gain_on(i == 0);
                this.prefs.save();
            }),
            l,
        ))
        .child(row(
            "Tempo return",
            "How long a deck's 0 % takes it back to the record's own tempo, eased",
            seg("set-tempo-return", &["2 s", "4", "8", "16", "32", "64 s"], at, l, cx, move |this, i, _| {
                let mut d = lock(&this.desk);
                d.set_tempo_return_secs(secs[i]);
                this.prefs.tempo_return_secs = d.tempo_return_secs();
                drop(d);
                this.prefs.save();
            }),
            l,
        ))
        .child(div().h(px(16.)))
        .child(section("Waveforms", l))
        .child(row(
            "Colours",
            "rekordbox's 3Band, RGB, Blue (a stick's records show rekordbox's own)",
            seg("set-wave", &[WaveStyle::ThreeBand.name(), WaveStyle::Rgb.name(), WaveStyle::Blue.name()], [WaveStyle::ThreeBand, WaveStyle::Rgb, WaveStyle::Blue].iter().position(|s| *s == this.prefs.wave_style).or(Some(0)), l, cx, |this, i, _| {
                this.prefs.wave_style = [WaveStyle::ThreeBand, WaveStyle::Rgb, WaveStyle::Blue][i];
                this.prefs.save();
            }),
            l,
        ))
        .child(row(
            "Bar groups",
            "",
            seg("set-groups", &["Marked", "Beats only"], Some(!this.prefs.bar_groups as usize), l, cx, |this, i, _| {
                this.prefs.bar_groups = i == 0;
                this.prefs.save();
            }),
            l,
        ))
}

// ---- PLAN A SET ----

fn set_page(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Div {
    let shape = this.overlays.set_shape.clone();
    let d = lock(&this.desk);
    let lists: Vec<(i64, String)> = d.library().playlists.iter().take(10).map(|p| (p.id, p.name.clone())).collect();
    let v = d.set_view();
    drop(d);
    let mut from: Vec<(String, Option<(i64, String)>)> = vec![("The library".into(), None)];
    from.extend(lists.into_iter().map(|(id, n)| (n.clone(), Some((id, n)))));
    let chips = div().flex().flex_wrap().gap(px(6.)).children(from.into_iter().enumerate().map(|(i, (w, which))| {
        let on = shape.playlist.as_ref().map(|p| p.0) == which.as_ref().map(|p| p.0);
        button(("set-from", i), w, on, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
            this.overlays.set_shape.playlist = which.clone();
            cx.notify();
        }))
    }));
    let tracks = [8u32, 12, 16, 24, 32];
    let mins = [30.0, 60.0, 90.0, 120.0];
    let arc = shape.arc;
    let curve = canvas(|_, _, _| (), move |b, _, window, _| {
        let (x, y, w, h) = fx(b);
        paint::rect_r(window, x, y, w, h, 4., c_a(0, 0.24));
        let pts: Vec<(f32, f32)> = (0..=40).map(|i| {
            let k = i as f64 / 40.0;
            (x + w * k as f32, y + h - 4.0 - (h - 8.0) * arc.at(k) as f32)
        }).collect();
        paint::line(window, &pts, 2.0, c(0xE59A3E));
    })
    .w_full()
    .h(px(46.));
    let three = [0.15, 0.5, 0.85];
    let at3 = |v: f64| three.iter().position(|&x| (x - v).abs() < 0.01);
    let keys = [Keys::Strict, Keys::Loose, Keys::Any];
    let label = |w: &str| div().w(px(80.)).flex_none().child(section(w, l));
    let controls = div()
        .w(px(360.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section("From", l))
        .child(chips)
        .child(div().flex().items_center().child(label("Length")).child(seg("set-tracks", &["8", "12", "16", "24", "32"], shape.minutes.is_none().then(|| tracks.iter().position(|&n| n == shape.tracks)).flatten(), l, cx, move |this, i, _| {
            this.overlays.set_shape.tracks = tracks[i];
            this.overlays.set_shape.minutes = None;
        })))
        .child(div().flex().items_center().child(div().w(px(80.)).flex_none().child(faint("or minutes", l))).child(seg("set-minutes", &["30", "60", "90", "120"], shape.minutes.and_then(|m| mins.iter().position(|&x| x == m)), l, cx, move |this, i, _| {
            this.overlays.set_shape.minutes = Some(mins[i]);
        })))
        .child(section("Energy", l))
        .child(div().flex().flex_wrap().gap(px(6.)).children(Arc::ALL.into_iter().enumerate().map(|(i, a)| {
            button(("set-arc", i), a.word(), shape.arc == a, LIT, l).px(px(10.)).h(px(24.)).on_click(cx.listener(move |this, _, _, cx| {
                this.overlays.set_shape.arc = a;
                cx.notify();
            }))
        })))
        .child(curve)
        .child(div().flex().items_center().child(label("Keys")).child(seg("set-keys", &["Never clash", "Loose", "Any"], keys.iter().position(|&k| k == shape.keys), l, cx, move |this, i, _| this.overlays.set_shape.keys = keys[i])))
        .child(div().flex().items_center().child(label("Next to")).child(seg("set-smooth", &["Unlike", "As judged", "Alike"], at3(shape.smooth), l, cx, move |this, i, _| this.overlays.set_shape.smooth = three[i])))
        .child(div().flex().items_center().child(label("Records")).child(seg("set-fresh", &["Favourites", "Mixed", "Fresh"], at3(shape.fresh), l, cx, move |this, i, _| this.overlays.set_shape.fresh = three[i])))
        .child(div().flex().items_center().child(label("")).child(button("set-stems", "TAKEN APART FIRST", shape.stems, LIT, l).px(px(10.)).h(px(24.)).tooltip(tip("Records whose stems are made first: the stem moves need them")).on_click(cx.listener(|this, _, _, cx| {
            this.overlays.set_shape.stems = !this.overlays.set_shape.stems;
            cx.notify();
        }))))
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(button("set-build", if v.set.is_some() { "BUILD AGAIN" } else { "BUILD THE SET" }, true, 0x1E8F55, l).flex_1().h(px(34.)).when(v.building, |b| b.opacity(0.5)).on_click(cx.listener(move |this, _, _, cx| {
                    if !lock(&this.desk).set_view().building {
                        let shape = this.overlays.set_shape.clone();
                        lock(&this.desk).build_set(shape);
                    }
                    cx.notify();
                })))
                .child(if v.playing {
                    button("set-stop", "LET IT GO", false, LIT, l).flex_1().h(px(34.)).tooltip(tip("The Auto DJ chooses for itself again")).on_click(cx.listener(|this, _, _, cx| {
                        lock(&this.desk).stop_set();
                        cx.notify();
                    }))
                } else {
                    let can = v.set.is_some();
                    button("set-play", "PLAY THIS SET", can, LIT, l).flex_1().h(px(34.)).when(!can, |b| b.opacity(0.5)).on_click(cx.listener(move |this, _, _, cx| {
                        if can {
                            lock(&this.desk).play_set();
                        }
                        cx.notify();
                    }))
                }),
        );
    // the set the house built
    let list: AnyElement = if v.building {
        div().flex_1().flex().items_center().justify_center().child(words("The house is building it…", 12., l.muted)).into_any_element()
    } else if let Some(set) = v.set.clone() {
        let n = set.slots.len().max(1);
        let total = set.slots.last().map_or(0.0, |s| s.at + s.record.seconds as f64);
        let slots = set.slots.clone();
        let at = v.at;
        let chart = canvas(|_, _, _| (), move |b, _, window, _| {
            let (x, y, w, h) = fx(b);
            paint::rect_r(window, x, y, w, h, 4., c_a(0, 0.24));
            let xi = |i: usize| x + 10.0 + (w - 20.0) * (i as f32 + 0.5) / n as f32;
            let yi = |e: f64| y + h - 6.0 - (h - 12.0) * e.clamp(0.0, 1.0) as f32;
            let wish: Vec<(f32, f32)> = slots.iter().enumerate().map(|(i, s)| (xi(i), yi(s.target))).collect();
            paint::line(window, &wish, 1.5, c_a(0xE59A3E, 0.8));
            for (i, s) in slots.iter().enumerate() {
                if let Some(e) = s.energy {
                    let col = if i < at { c_a(0xffffff, 0.35) } else { c(0x3D9BFF) };
                    let p = (xi(i), yi(e));
                    paint::rect_r(window, p.0 - 3.5, p.1 - 3.5, 7., 7., 3.5, col);
                }
            }
        })
        .w_full()
        .h(px(64.));
        let playing = v.playing;
        let rows = uniform_list("set-rows", set.slots.len(), cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, _, _| {
            let l = look();
            let v = lock(&this.desk).set_view();
            let Some(set) = v.set else { return vec![] };
            range
                .filter_map(|j| set.slots.get(j).cloned().map(|s| (j, s)))
                .map(|(j, s)| {
                    let played = j < v.at.saturating_sub(1);
                    let now = v.playing && j + 1 == v.at;
                    let meta = format!("{}  {}", s.bpm.map_or("—".into(), |b| format!("{b:.0}")), s.camelot.as_deref().unwrap_or(""));
                    let fit = s.fit.map(|f| {
                        let col = if f >= 0.6 { 0x2EC16B } else if f >= 0.4 { 0xE59A3E } else { 0xE5202A };
                        div().w(px(56.)).h(px(4.)).rounded(px(2.)).bg(c_a(0xffffff, 0.08)).child(div().h_full().w(px(56. * f.clamp(0.0, 1.0) as f32)).rounded(px(2.)).bg(c(col)))
                    });
                    div()
                        .id(("set-row", j))
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(4.))
                        .rounded(px(4.))
                        .when(now, |d| d.bg(c_a(0x3D9BFF, 0.16)))
                        .when(played, |d| d.opacity(0.45))
                        .child(words(format!("{:>2}", j + 1), 11., l.muted).font_family(MONO).w(px(20.)))
                        .child(words(mmss(s.at), 11., l.muted).font_family(MONO).w(px(40.)))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).when(now, |d| d.font_weight(FontWeight::SEMIBOLD)).child(format!("{}  ·  {}", s.record.title, s.record.artist)))
                        .child(words(meta, 11., l.muted).font_family(MONO))
                        .child(div().w(px(60.)).children(fit))
                        .when(!s.why.is_empty(), |d| d.tooltip(tip(s.why.clone())))
                        .into_any_element()
                })
                .collect()
        }))
        .flex_1();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(v.error.clone().map(|e| div().text_size(px(13.)).text_color(c(0xE59A3E)).child(e)))
            .child(div().flex().child(section(&format!("{} records{}", set.slots.len(), if playing { "  ·  playing" } else { "" }), l)).child(div().flex_1()).child(words(mmss(total), 12., l.muted).font_family(MONO)))
            .child(chart)
            .child(rows)
            .into_any_element()
    } else {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .children(v.error.clone().map(|e| div().text_size(px(13.)).text_color(c(0xE59A3E)).child(e)))
            .child(words("Choose how it should go, then build it: the house picks and orders the records", 12., l.muted))
            .into_any_element()
    };
    div().size_full().flex().gap(px(28.)).child(controls).child(list)
}

// ---- the controllers ----

fn controllers(this: &mut WetOwl, l: Look, w: f32, cx: &mut Context<WetOwl>) -> Div {
    let d = lock(&this.desk);
    let controllers = d.controllers();
    let layouts = d.controller_layouts();
    let (packets, lines) = d.control_monitor();
    let learning = d.learning_control();
    let mapped = d.control_mappings();
    let ports = d.midi_ports();
    let has = d.has_controllers();
    drop(d);
    let known: Vec<String> = layouts.iter().map(|ly| format!("{} ({})", ly.name, if ly.protocol == wo_control::Protocol::Hid { "USB" } else { "MIDI" })).collect();
    let head = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(faint("A DJ console plugged in drives the booth: the decks, the mixer, the pads. One the Desk knows is taken up by itself; any other MIDI controller is mapped by hand.", l))
        .child(section("Plugged in", l))
        .when(controllers.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(c(l.muted)).child("Nothing that looks like a controller (it is looked for every couple of seconds)")))
        .children(controllers.iter().map(|ct| {
            let w = match &ct.trouble {
                None => format!("{} — taken as {}", ct.name, ct.layout),
                Some(why) => format!("{}: {why}", ct.name),
            };
            div().flex().items_center().gap(px(6.)).child(symbol("input-gaming", 14., if ct.trouble.is_none() { 0x2EC16B } else { 0xE59A3E })).child(div().text_size(px(13.)).child(w))
        }))
        .child(faint(format!("Knows: {}", known.join(" · ")), l));
    let tab = this.overlays.ctl_tab;
    let tabs = seg("ctl-tabs", &["Map by hand", "Its controls"], Some(tab), l, cx, |this, i, _| {
        this.overlays.ctl_tab = i;
        if i != 0 {
            lock(&this.desk).stop_learning_control();
        }
    });
    let now = Instant::now();
    let sheet: AnyElement = if tab == 0 {
        // the head: what to do, what is listened for, or what was just mapped
        let listening = match &learning {
            Learning::Listening(t) => Some(*t),
            _ => None,
        };
        let move_words = |k: Kind| match k {
            Kind::Button => "press a pad, key or button…",
            Kind::Fader => "move a fader or turn a knob…",
            Kind::Encoder => "turn a knob…",
            _ => "turn a knob or move a fader…",
        };
        let said: Div = match &learning {
            _ if !has => faint("Controllers are off in this Desk", l),
            Learning::Listening(t) => div().flex().items_center().gap(px(8.)).child(div().flex_1().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(0xE59A3E)).child(format!("{} · {}: {}", t.group, t.name, move_words(t.kind)))).child(button("ctl-learn-cancel", "CANCEL", false, LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).stop_learning_control();
                cx.notify();
            }))),
            Learning::Caught(t, m) => div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(0x2EC16B)).child(format!("{} · {}  ←  {} on {}", t.group, t.name, m.words(), m.port)),
            Learning::Off => div().text_size(px(12.)).child("Click a control, then move the knob, fader or pad you want for it"),
        };
        let moved = lines.iter().rev().find(|ln| now.saturating_duration_since(ln.at).as_secs_f32() < 1.2).map(|ln| ln.id.clone());
        let mut rows: Vec<(Option<wo_control::Target>, &'static str)> = vec![];
        let mut group = "";
        for t in wo_control::learn::targets() {
            if t.group != group {
                group = t.group;
                rows.push((None, group));
            }
            rows.push((Some(t), group));
        }
        let list = div().id("ctl-map").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().children(rows.into_iter().enumerate().map(|(i, (t, group))| {
            let Some(t) = t else {
                return div().pt(px(8.)).pb(px(2.)).child(section(group, l)).into_any_element();
            };
            let on: Vec<&wo_control::Mapped> = mapped.iter().filter(|m| m.id == t.id).collect();
            let here = listening.is_some_and(|lt| lt.id == t.id);
            let lit = !on.is_empty() && moved.as_deref() == Some(t.id);
            let kind = match t.kind {
                Kind::Button => "button",
                Kind::Fader => "fader",
                Kind::Encoder => "turn",
                _ => "knob",
            };
            let (w, col) = if here {
                (move_words(t.kind).to_owned(), 0xE59A3E)
            } else if let Some(m) = on.first() {
                let more = if on.len() > 1 { format!("  +{}", on.len() - 1) } else { String::new() };
                (format!("{} · {}{more}", m.words(), m.port), if lit { LIT } else { l.text })
            } else {
                ("—".to_owned(), l.muted)
            };
            let id = t.id;
            div()
                .id(("ctl-row", i))
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .rounded(px(4.))
                .when(here, |d| d.bg(c_a(0xE59A3E, 0.14)))
                .when(lit && !here, |d| d.bg(c_a(LIT, 0.16)))
                .hover(|s| s.bg(c(mix(l.panel, l.text, 0.05))))
                .tooltip(tip(if on.is_empty() { "Click, then move a control on the controller" } else { "Click to map another control onto it" }))
                .child(div().w(px(150.)).truncate().text_size(px(12.)).child(t.name))
                .child(div().w(px(44.)).text_size(px(10.5)).text_color(c(l.muted)).child(kind))
                .child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(c(col)).child(w))
                .when(!on.is_empty(), |d| {
                    d.child(div().id(("ctl-forget", i)).size(px(20.)).flex().items_center().justify_center().rounded(px(3.)).hover(|s| s.bg(c(mix(l.panel, l.text, 0.1)))).tooltip(tip("Unmap")).child(symbol("window-close", 10., l.muted)).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).forget_control(id);
                        cx.stop_propagation();
                        cx.notify();
                    })))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut d = lock(&this.desk);
                    if matches!(d.learning_control(), Learning::Listening(lt) if lt.id == t.id) {
                        d.stop_learning_control();
                    } else {
                        d.learn_control(t);
                    }
                    cx.notify();
                }))
                .into_any_element()
        }));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(said)
            .child(faint(if ports.is_empty() { "MIDI in: none".to_owned() } else { format!("MIDI in: {}", ports.join(" · ")) }, l))
            .child(list)
            .into_any_element()
    } else {
        // the layouts' own controls, for the consoles plugged in that the Desk knows
        let open: Vec<&wo_control::Layout> = layouts.iter().filter(|ly| controllers.iter().any(|ct| ct.trouble.is_none() && ct.layout.starts_with(&ly.name))).collect();
        if open.is_empty() {
            faint("With a console the Desk knows plugged in, its controls show here", l).into_any_element()
        } else {
            let rows: Vec<(String, String)> = open
                .iter()
                .flat_map(|ly| {
                    let mut seen = std::collections::HashSet::new();
                    std::iter::once((ly.name.clone(), String::new())).chain(ly.inputs.iter().filter(move |i| seen.insert(i.id.clone())).map(|i| (i.id.clone(), format!("{:?}", i.kind).to_lowercase())))
                })
                .collect();
            div()
                .id("ctl-sheet")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows.into_iter().map(|(id, kind)| {
                    if kind.is_empty() {
                        div().h(px(20.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(id)
                    } else {
                        div().h(px(18.)).flex().items_center().pl(px(8.)).child(div().flex_1().truncate().font_family(MONO).text_size(px(11.5)).child(id)).child(div().text_size(px(11.)).text_color(c(l.muted)).child(kind))
                    }
                }))
                .into_any_element()
        }
    };
    // the monitor: every packet as it came and how it was read, what the Desk did with it
    let mut mon: Vec<(Instant, String, String)> = vec![];
    for pk in &packets {
        let hex: Vec<String> = pk.bytes.iter().take(24).map(|b| format!("{b:02X}")).collect();
        let read = if pk.read.is_empty() { "— not in its layout".to_owned() } else { pk.read.join(", ") };
        mon.push((pk.at, format!("{}  {}", pk.from, hex.join(" ")), read));
    }
    for ln in &lines {
        let did = if ln.did.is_empty() { "nothing bound to it".to_owned() } else { ln.did.join(", ") };
        mon.push((ln.at, format!("{} {:.3}", ln.id, ln.value), format!("→ {did}")));
    }
    mon.sort_by(|a, b| b.0.cmp(&a.0));
    let monitor = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div().flex().items_center().gap(px(10.)).child(section("Monitor", l)).child(faint("newest first · what came, how it was read, what it did", l)).child(div().flex_1()).child(button("ctl-clear", "CLEAR", false, LIT, l).px(px(8.)).h(px(22.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).clear_control_monitor();
                cx.notify();
            }))),
        )
        .child(if mon.is_empty() {
            faint("Quiet: move a control", l)
        } else {
            div().flex().flex_col().children(mon.into_iter().take(200).map(|(at, what, read)| {
                let ago = now.saturating_duration_since(at).as_secs_f32();
                div().h(px(20.)).flex().items_center().gap(px(8.)).child(words(format!("{ago:5.1}s"), 10.5, l.muted).font_family(MONO).w(px(48.))).child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(11.5)).child(what)).child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(c(l.muted)).child(read))
            }))
        });
    let two = w > 760.0;
    let body = if two {
        div().flex_1().min_h_0().flex().gap(px(24.)).child(div().w(px(460.)).flex_none().flex().flex_col().gap(px(8.)).child(tabs).child(sheet)).child(div().id("ctl-mon").flex_1().overflow_y_scroll().child(monitor))
    } else {
        div().flex_1().min_h_0().flex().flex_col().gap(px(12.)).child(tabs).child(sheet).child(monitor)
    };
    div().size_full().flex().flex_col().gap(px(14.)).child(head).child(body)
}

// ---- following rekordbox ----

/// How it goes, in a few words: 0 off, 1 on, 2 busy, 3 trouble.
pub fn summary(v: &FollowView) -> (u8, String) {
    if let Some(why) = &v.trouble {
        return (3, why.clone());
    }
    match &v.rkbx {
        Rkbx::NotFound => return (3, "rkbx_link is needed: it tells the Desk what rekordbox plays. Download it below.".into()),
        Rkbx::Ours(r) => match &r.state {
            Link::Stopped(why) => return (3, format!("rkbx_link stopped ({why}); starting it again")),
            Link::Starting => return (2, "Starting rkbx_link…".into()),
            Link::Looking => {
                if let (Some(have), false) = (&v.rekordbox, r.knows.is_empty())
                    && !r.knows.contains(have)
                {
                    return (3, format!("This rkbx_link knows rekordbox {}, this computer has {have}: rkbx_link's licence covers the newer ones", r.knows.join(", ")));
                }
                return (2, "Waiting for rekordbox: open it".into());
            }
            Link::Connected => {}
        },
        Rkbx::Waiting => return (2, "Listening for rkbx_link…".into()),
        Rkbx::Outside => {}
    }
    if v.library.is_none() {
        return (2, "Reading rekordbox's library…".into());
    }
    if let Some(d) = v.decks.iter().find(|d| d.found == Some(false)) {
        return (3, format!("\u{201c}{}\u{201d} is not in the music folders: add its folder below", d.title));
    }
    if !v.live || v.decks.iter().all(|d| d.found.is_none()) {
        return (1, "Connected to rekordbox: load a track on a deck".into());
    }
    let playing: Vec<&str> = v.decks.iter().filter(|d| d.playing && d.found == Some(true)).map(|d| d.title.as_str()).collect();
    if playing.is_empty() { (1, "Following rekordbox: nothing playing".into()) } else { (1, format!("Following rekordbox: {}", playing.join(" + "))) }
}

fn state_col(s: u8, l: Look) -> u32 {
    match s {
        1 => 0x2EC16B,
        2 => l.text,
        3 => 0xE59A3E,
        _ => l.muted,
    }
}

#[derive(Clone)]
enum Hand {
    Download,
    Unpack(PathBuf),
    FindRkbx,
    AddFolder,
    ReadAgain,
}

/// The Desk again, as it was started (following rekordbox or not is chosen at the start).
fn restart(cx: &mut gpui::App) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(std::env::args().skip(1)).spawn();
    }
    cx.quit();
}

impl WetOwl {
    fn rekordbox_hand(&mut self, h: Hand, music: Vec<PathBuf>, cx: &mut Context<Self>) {
        match h {
            Hand::Download => cx.open_url(RELEASES),
            Hand::Unpack(zip) => match wo_deskcore::follow::unpack_rkbx_link(&zip) {
                Ok(exe) => self.use_rkbx(exe),
                Err(e) => self.overlays.follow_failed = Some(format!("rkbx_link from {}: {e}", zip.display())),
            },
            Hand::FindRkbx => {
                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: true, multiple: false, prompt: Some("rkbx_link: the program, or its folder".into()) });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(mut paths))) = rx.await
                        && let Some(exe) = paths.pop()
                    {
                        let _ = this.update(cx, |this, cx| {
                            this.use_rkbx(exe);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Hand::AddFolder => {
                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("A folder with your music".into()) });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(mut paths))) = rx.await
                        && let Some(dir) = paths.pop()
                    {
                        let _ = this.update(cx, |this, cx| {
                            let mut next = music.clone();
                            if !next.contains(&dir) {
                                next.push(dir);
                            }
                            this.set_music(next);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Hand::ReadAgain => lock(&self.desk).follow_read_again(),
        }
        self.overlays.here = None;
    }

    fn use_rkbx(&mut self, exe: PathBuf) {
        self.prefs.rkbx_link = Some(exe.clone());
        self.prefs.save();
        lock(&self.desk).set_follow_rkbx_link(exe);
    }

    fn set_music(&mut self, music: Vec<PathBuf>) {
        let usual = wo_deskcore::follow::usual_music();
        self.prefs.music_folders = if music == usual { vec![] } else { music.clone() };
        self.prefs.save();
        lock(&self.desk).set_follow_music(self.prefs.music());
    }
}

fn rekordbox(this: &mut WetOwl, l: Look, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let following = lock(&this.desk).following();
    let fresh = this.overlays.here.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(3));
    if !fresh {
        this.overlays.here = Some((Instant::now(), wo_deskcore::follow::look_around(this.prefs.rkbx_link.as_deref())));
    }
    let here = this.overlays.here.as_ref().map(|h| h.1.clone()).unwrap_or_else(|| wo_deskcore::follow::look_around(None));
    let open = match this.overlays.rekordbox_seen {
        Some((at, open)) if at.elapsed() < Duration::from_secs(3) => open,
        _ => {
            let open = wo_deskcore::follow::rekordbox_open();
            this.overlays.rekordbox_seen = Some((Instant::now(), open));
            open
        }
    };
    let (state, said) = match &following {
        Some(v) => summary(v),
        None => match &this.overlays.follow_failed {
            Some(why) => (3, format!("Following could not start: {why}")),
            None => (0, "The show can follow a set you play in rekordbox. rekordbox plays the music; the Desk stays silent and the show reads its decks.".into()),
        },
    };
    let on = this.prefs.follow_rekordbox || following.is_some();
    let top = div()
        .flex()
        .items_start()
        .gap(px(12.))
        .child(div().size(px(10.)).mt(px(6.)).rounded_full().bg(c(state_col(state, l))))
        .child(div().flex_1().text_size(px(15.)).text_color(c(if state == 3 { 0xE59A3E } else { l.text })).child(said))
        .child(button("rb-toggle", if on { "STOP FOLLOWING" } else { "FOLLOW REKORDBOX" }, !on, 0x1E8F55, l).w(px(200.)).h(px(34.)).tooltip(tip("The Desk starts again to change this (a second)")).on_click(cx.listener(move |this, _, _, cx| {
            this.prefs.follow_rekordbox = !on;
            this.prefs.save();
            restart(cx);
        })));
    // what it needs, a line each
    struct Line {
        state: u8,
        name: &'static str,
        words: String,
        detail: Option<String>,
        hands: Vec<(&'static str, Hand)>,
    }
    let mut lines = vec![Line {
        state: if here.rekordbox.is_some() { 1 } else { 3 },
        name: "rekordbox",
        words: match (&here.rekordbox, here.library) {
            (Some(v), true) if open => format!("rekordbox {v} · open now"),
            (Some(v), true) => format!("rekordbox {v}"),
            (Some(v), false) => format!("rekordbox {v}: open it once, so its library is there"),
            (None, _) => "Not found on this computer".into(),
        },
        detail: Some("Keep its version as it is until the gig: rkbx_link knows only some versions, and an update can stop it".into()),
        hands: vec![],
    }];
    let (rk_state, rk_words, rk_detail) = match following.as_ref().map(|v| &v.rkbx) {
        Some(Rkbx::Ours(r)) => {
            let knows = if r.knows.is_empty() { String::new() } else { format!(" · knows rekordbox {}", r.knows.join(", ")) };
            let how = match &r.state {
                Link::Starting => "starting".to_owned(),
                Link::Looking => "running, waiting for rekordbox".to_owned(),
                Link::Connected => "connected to rekordbox".to_owned(),
                Link::Stopped(why) => format!("stopped: {why}"),
            };
            let st = match r.state {
                Link::Connected => 1,
                Link::Stopped(_) => 3,
                _ => 2,
            };
            (st, format!("{how}{knows}"), Some(format!("{}\nThe Desk runs it, and stops it when it closes. Its last words:\n{}", r.exe.display(), r.last.join("\n"))))
        }
        Some(Rkbx::Outside) => (1, "Running (started outside the Desk)".into(), None),
        Some(Rkbx::Waiting) => (2, "Listening for it…".into(), None),
        Some(Rkbx::NotFound) | None => match &here.rkbx_link {
            Some(exe) => (1, "Found: the Desk runs it while following".into(), Some(exe.display().to_string())),
            None => (3, "Not on this computer: it reads rekordbox's decks for the Desk (free, by grufkork)".into(), None),
        },
    };
    let mut rk_hands = vec![];
    if here.rkbx_link.is_none() {
        match &here.rkbx_zip {
            Some(zip) => rk_hands.push(("USE THE DOWNLOAD", Hand::Unpack(zip.clone()))),
            None => rk_hands.push(("DOWNLOAD…", Hand::Download)),
        }
    }
    rk_hands.push((if here.rkbx_link.is_some() { "CHANGE…" } else { "FIND IT…" }, Hand::FindRkbx));
    lines.push(Line { state: rk_state, name: "rkbx_link", words: rk_words, detail: rk_detail, hands: rk_hands });
    let library = following.as_ref().and_then(|v| v.library.clone());
    let reading = following.as_ref().is_some_and(|v| v.reading);
    lines.push(match (&library, reading) {
        (_, true) => Line { state: 2, name: "Its library", words: "Reading…".into(), detail: None, hands: vec![] },
        (Some(lib), false) => {
            let mut w = format!("{} tracks analysed, {} with phrases", lib.tracks, lib.with_phrases);
            if !lib.missing.is_empty() {
                w.push_str(&format!(" · {} not in the music folders", lib.missing.len()));
            }
            let detail = (!lib.missing.is_empty()).then(|| format!("Not found:\n{}", lib.missing.iter().take(20).cloned().collect::<Vec<_>>().join("\n")));
            Line { state: if lib.missing.is_empty() { 1 } else { 3 }, name: "Its library", words: w, detail, hands: vec![("READ AGAIN", Hand::ReadAgain)] }
        }
        (None, false) => Line { state: 0, name: "Its library", words: if here.library { "Read when following starts".into() } else { "Not found: open rekordbox once".into() }, detail: None, hands: vec![] },
    });
    let music = following.as_ref().map(|v| v.music.clone()).unwrap_or_else(|| this.prefs.music());
    lines.push(Line {
        state: if music.is_empty() { 3 } else { 1 },
        name: "Music folders",
        words: if this.prefs.music_folders.is_empty() { "The usual ones (rekordbox keeps only file names; the Desk finds the audio here)".into() } else { "Chosen (rekordbox keeps only file names; the Desk finds the audio here)".into() },
        detail: None,
        hands: vec![("ADD A FOLDER…", Hand::AddFolder)],
    });
    let needs = div().flex().flex_col().gap(px(4.)).child(section("What it needs", l)).children(lines.into_iter().enumerate().map(|(i, ln)| {
        let music2 = music.clone();
        let folders = (ln.name == "Music folders").then(|| {
            div().flex().flex_col().pl(px(152.)).children(music.iter().enumerate().map(|(k, m)| {
                let music3 = music.clone();
                div().h(px(24.)).flex().items_center().gap(px(8.)).child(div().flex_1().truncate().font_family(MONO).text_size(px(12.)).text_color(c(l.muted)).child(m.display().to_string())).child(div().id(("rb-folder-x", k)).size(px(22.)).flex().items_center().justify_center().rounded(px(3.)).hover(|s| s.bg(c(mix(l.panel, l.text, 0.08)))).tooltip(tip("Not this folder")).child(symbol("window-close", 10., l.muted)).on_click(cx.listener(move |this, _, _, cx| {
                    let mut next = music3.clone();
                    next.remove(k);
                    this.set_music(next);
                    cx.notify();
                })))
            }))
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("rb-line", i))
                    .min_h(px(34.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().size(px(8.)).rounded_full().bg(c(state_col(ln.state, l))))
                    .child(div().w(px(130.)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(ln.name))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(c(if ln.state == 3 { 0xE59A3E } else { l.text })).child(ln.words))
                    .children(ln.hands.into_iter().enumerate().map(|(j, (w, h))| {
                        let music = music2.clone();
                        button(SharedString::from(format!("rb-hand-{i}-{j}")), w, false, LIT, l).px(px(10.)).h(px(26.)).on_click(cx.listener(move |this, _, _, cx| {
                            this.rekordbox_hand(h.clone(), music.clone(), cx);
                            cx.notify();
                        }))
                    }))
                    .when_some(ln.detail, |d, t| d.tooltip(tip(t))),
            )
            .children(folders)
    }));
    // the decks, while following
    let decks = following.as_ref().map(|v| {
        div().flex().flex_col().gap(px(4.)).pt(px(8.)).border_t_1().border_color(c(l.line)).child(section("The decks", l)).children(v.decks.iter().enumerate().map(|(i, d)| {
            let lead = v.lead == Some(i);
            let (col, how) = match (d.found, d.drift_ms) {
                (None, _) => (l.muted, "nothing loaded".to_owned()),
                (Some(false), _) => (0xE59A3E, "not in the music folders".to_owned()),
                (Some(true), Some(ms)) if d.playing && ms.abs() <= IN_STEP_MS => (0x2EC16B, "playing, in step".to_owned()),
                (Some(true), Some(ms)) if d.playing => (0xE59A3E, format!("playing, {:.0} ms off: catching up", ms.abs())),
                (Some(true), _) if d.playing => (l.text, "playing".to_owned()),
                (Some(true), _) => (l.text, "stopped".to_owned()),
            };
            let mut how = how;
            if d.found == Some(true) && !d.phrases {
                how.push_str(" · no phrase analysis (the show guesses its sections)");
            }
            if lead {
                how.push_str(" · the show follows it");
            }
            div()
                .h(px(28.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(20.)).h(px(16.)).rounded(px(3.)).border_1().border_color(c(l.line)).flex().items_center().justify_center().child(words((i + 1).to_string(), 10., l.text)))
                .child(div().max_w(px(420.)).truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(if d.title.is_empty() { "—".to_owned() } else { d.title.clone() }))
                .child(div().flex_1().truncate().text_size(px(12.5)).text_color(c(col)).child(how))
        }))
    });
    div()
        .id("rekordbox-page")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(top)
        .child(needs)
        .children(decks)
        .child(faint("Before the set: analyse every track in rekordbox, with phrase analysis on (Preferences → Analysis → Track Analysis Setting). A track loaded before its analysis finished: load it again. The DDJ's faders are not read yet: the show takes the playing deck, both in a blend.", l))
}

/// A newer build fetched: said once.
pub fn update_note(this: &mut WetOwl) {
    static SAID: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    if let Some(wo_update::State::Ready(m)) = crate::UPDATES.get().map(wo_update::Updater::state) {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.as_ref() != Some(&m.stamp) {
            this.toast(format!("A newer WetOwl ({}) is ready: it goes in at the next start, or now with Settings › Restart now", wo_update::pretty_stamp(&m.stamp)));
            *said = Some(m.stamp);
        }
    }
}
