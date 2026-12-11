//! The music player's settings, laid out as macOS System Settings: grouped cards of rows, each
//! with a coloured symbol tile, a name (and a line of help) and its control at the right:
//! Lumen glass switches, pop-up buttons, the glass slider. The booth's own settings (routing
//! by channel, controllers, rekordbox, the stage) open from here in its sheet.
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{button, popup_button, slider, switch, symbol};
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::{self, Mode, pal};

use crate::library::{Load, dim};
use crate::{Page, WetOwl, lock};

/// A pop-up's choice.
#[derive(Clone, PartialEq, Debug)]
pub enum Pick {
    Fade(u8),
    Look(bool),
    Output(Option<String>),
    OutputAuto,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SettingPick(pub Pick);

impl WetOwl {
    pub fn on_setting_pick(&mut self, a: &SettingPick, _: &mut Window, cx: &mut Context<Self>) {
        match a.0.clone() {
            Pick::Fade(s) => lock(&self.desk).list_set_fade(s as f64),
            Pick::Look(rek) => {
                theme::set_mode(if rek { Mode::Rekordbox } else { Mode::System });
                crate::prefs::set_look(rek);
            }
            Pick::Output(n) => {
                let mut d = lock(&self.desk);
                let mut route = d.audio_view().prefs.route.clone();
                route.master = n;
                route.master_ch = 0;
                d.set_audio_choice(false, route);
            }
            Pick::OutputAuto => {
                let mut d = lock(&self.desk);
                let route = d.audio_view().prefs.route.clone();
                d.set_audio_choice(true, route);
            }
        }
        cx.notify();
    }
}

/// A rounded square of colour with a white symbol (System Settings' row icons).
fn tile(sym: &str, color: u32) -> Div {
    div().flex_none().size(px(24.)).rounded(px(6.)).bg(rgb(color)).flex().items_center().justify_center().child(symbol(sym, 14., 0xffffff))
}

fn row(sym: &str, color: u32, name: impl Into<SharedString>, hint: impl Into<SharedString>, what: impl IntoElement) -> Div {
    let hint: SharedString = hint.into();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .min_h(px(44.))
        .px(px(12.))
        .py(px(7.))
        .child(tile(sym, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).child(name.into()))
                .when(!hint.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(hint))),
        )
        .child(div().flex_none().flex().items_center().gap(px(8.)).child(what))
}

/// A group: its heading over a card of rows with hairlines between (inset past the tiles).
fn group(title: &str, rows: Vec<Div>) -> Div {
    let n = rows.len();
    let card = div()
        .flex()
        .flex_col()
        .rounded(px(10.))
        .bg(rgb(pal().field_bg))
        .border_1()
        .border_color(rgba(pal().hairline))
        .children(rows.into_iter().enumerate().map(move |(i, r)| {
            div().child(r).when(i + 1 < n, |d| d.child(div().ml(px(46.)).h(px(1.)).bg(rgba(pal().separator))))
        }));
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .when(!title.is_empty(), |d| d.child(div().px(px(10.)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title.to_owned())))
        .child(card)
}

fn pop(id: &'static str, label: String, items: impl Fn() -> Vec<Item> + 'static) -> gpui::Stateful<Div> {
    popup_button(id, label).on_click(move |e, window, cx| {
        let at = e.position();
        menu::open(window, at, items(), cx);
    })
}

const RED: u32 = 0xff3b30;
const ORANGE: u32 = 0xff9500;
const GREEN: u32 = 0x34c759;
const BLUE: u32 = 0x007aff;
const PURPLE: u32 = 0xaf52de;
const PINK: u32 = 0xff2d55;
const GREY: u32 = 0x8e8e93;
const TEAL: u32 = 0x30b0c7;
const INDIGO: u32 = 0x5856d6;

pub fn view(this: &mut WetOwl, snap: &wo_deskcore::Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let (fade, prefs, house, audio, level) = {
        let d = lock(&this.desk);
        let v = d.audio_view();
        (d.listen_fade(), v.prefs.clone(), d.house().map(|(s, u)| (s.trim_start_matches("https://").to_owned(), u.map(str::to_owned))), v, snap.master_level)
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .px(px(28.))
        .pt(px(6.))
        .pb(px(40.))
        .w_full()
        .max_w(px(680.))
        .mx_auto()
        .child(div().text_size(px(26.)).font_weight(FontWeight::BOLD).child("Settings"));

    // playback
    let fade_label = if fade < 0.5 { "Off".to_string() } else { format!("{fade:.0} seconds") };
    col = col.child(group(
        "Playback",
        vec![
            row(
                "media-playlist-shuffle",
                PINK,
                "Crossfade songs",
                "One song fades into the next; off plays them gapless",
                pop("st-fade", fade_label, move || {
                    [0u8, 2, 4, 6, 8, 10, 12].into_iter().map(|s| Item::new(if s == 0 { "Off".to_string() } else { format!("{s} seconds") }, SettingPick(Pick::Fade(s))).checked((fade - s as f64).abs() < 0.5)).collect()
                }),
            ),
            row(
                "audio-volume-high",
                RED,
                "Volume",
                "",
                slider("st-volume", level, 160., window, {
                    let desk = this.desk.clone();
                    move |v, window, _| {
                        lock(&desk).set_master_level(v);
                        window.refresh();
                    }
                }),
            ),
        ],
    ));

    // in the background
    #[cfg(target_os = "linux")]
    {
        col = col.child(group(
            "In the Background",
            vec![row(
                "computer",
                INDIGO,
                "Keep playing with the lid closed",
                "While music plays the laptop stays awake when shut. Closing the window plays on; the menu bar's WetOwl icon brings it back",
                switch("st-lid", crate::background::lid_awake(), window, |on, window, _| {
                    crate::background::set_lid_awake(on);
                    window.refresh();
                }),
            )],
        ));
    }

    // sound
    let outputs: Vec<String> = audio.outputs.iter().map(|o| o.name.clone()).collect();
    let chosen = prefs.route.master.clone();
    let out_label = if prefs.auto { "Automatic".to_string() } else { chosen.clone().unwrap_or_else(|| "System Default".into()) };
    let eq_on = prefs.eq_on;
    let preset = if prefs.eq_preset.is_empty() { "Custom".to_string() } else { prefs.eq_preset.clone() };
    col = col.child(group(
        "Sound",
        vec![
            row("audio-speakers", BLUE, "Output", audio.why.clone().filter(|_| prefs.auto).unwrap_or_default(), {
                let auto = prefs.auto;
                pop("st-out", out_label, move || {
                    let mut v = vec![Item::new("Automatic", SettingPick(Pick::OutputAuto)).checked(auto), Item::Separator, Item::new("System Default", SettingPick(Pick::Output(None))).checked(!auto && chosen.is_none())];
                    v.extend(outputs.iter().map(|n| Item::new(n.clone(), SettingPick(Pick::Output(Some(n.clone())))).checked(!auto && chosen.as_ref() == Some(n))));
                    v
                })
            }),
            row(
                "equalizer",
                ORANGE,
                "Equalizer",
                if eq_on { preset } else { "Off".into() },
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(button("st-eq-open", None, "Edit…").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Equalizer, cx))))
                    .child({
                        let desk = this.desk.clone();
                        switch("st-eq", eq_on, window, move |on, window, _| {
                            let mut d = lock(&desk);
                            let p = d.audio_view().prefs;
                            d.set_listen_eq(on, p.eq_gains, p.eq_preamp, &p.eq_preset);
                            window.refresh();
                        })
                    }),
            ),
            row(
                "preferences-system",
                GREY,
                "Booth sound",
                "Outputs by channel, the cue, the waveforms",
                button("st-booth-sound", None, "Booth Settings…").on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Settings, cx))),
            ),
        ],
    ));

    // downloads
    let n = wo_house::offline::index().len();
    let size = crate::downloads::human_bytes(wo_house::offline::size());
    col = col.child(group(
        "Downloads",
        vec![row(
            "folder-download",
            GREEN,
            "Downloaded songs",
            format!("{} · {size} on this computer", crate::downloads::songs(n)),
            button("st-dl", None, "Show…").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Downloads, cx))),
        )],
    ));

    // devices
    if this.link.devices.idle() {
        this.want_devices(cx);
    }
    let mut devs = vec![];
    if let Load::Ok(list) = this.link.devices.clone() {
        for (k, d) in list.into_iter().take(14).enumerate() {
            let id = d.id;
            let (sym, color) = match d.platform.as_deref().unwrap_or("") {
                "ios" | "android" => ("audio-headphones", INDIGO),
                "web" => ("network-server", TEAL),
                _ => ("audio-speakers", GREY),
            };
            let hint = if d.is_this {
                "This computer".to_string()
            } else if d.live {
                "Online now".to_string()
            } else {
                d.platform.clone().unwrap_or_default()
            };
            let what = if d.is_this {
                div().into_any_element()
            } else {
                button(SharedString::from(format!("st-forget-{k}")), None, "Forget")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ask_house(cx, move |h| h.forget_device(id), |this, r| match r {
                            Ok(()) => {
                                this.toast("Forgotten: it is signed out there".to_string());
                                this.link.devices = Load::Idle;
                            }
                            Err(e) => this.toast(format!("Not forgotten: {e}")),
                        });
                    }))
                    .into_any_element()
            };
            devs.push(row(sym, color, d.label(), hint, what));
        }
    }
    if !devs.is_empty() {
        col = col.child(group("Devices", devs).child(div().px(px(10.)).child(dim("Forgetting a device signs it out of the house.", 11.))));
    }

    // account
    let account = match house {
        Some((server, user)) => row(
            "system-users",
            BLUE,
            user.unwrap_or_else(|| "Signed in".into()),
            server,
            button("st-signout", None, "Sign Out").on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).sign_out();
                this.lib = Default::default();
                this.link = Default::default();
                cx.notify();
            })),
        ),
        None => row("system-users", GREY, "Not signed in", "Sign in from the booth to reach the house's music", button("st-signin", None, "Open Booth").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Booth, cx)))),
    };
    col = col.child(group("Account", vec![account]));

    // appearance
    let rek = theme::mode() == Mode::Rekordbox;
    col = col.child(group(
        "Appearance",
        vec![row(
            "weather-clear-night",
            PURPLE,
            "Look",
            "Lumen follows the system's light or dark",
            pop("st-look", if rek { "rekordbox".into() } else { "Lumen".into() }, move || vec![Item::new("Lumen", SettingPick(Pick::Look(false))).checked(!rek), Item::new("rekordbox", SettingPick(Pick::Look(true))).checked(rek)]),
        )],
    ));

    // about
    let state = crate::UPDATES.get().map(wo_update::Updater::state);
    let ready = matches!(state, Some(wo_update::State::Ready(_)));
    let busy = matches!(state, Some(wo_update::State::Checking | wo_update::State::Fetching(..)));
    let on = state.as_ref().is_some_and(|s| !matches!(s, wo_update::State::Off(_)));
    let said = state.as_ref().map_or_else(|| "updates off".into(), wo_update::State::words);
    col = col.child(group(
        "About",
        vec![row(
            "dialog-information",
            GREY,
            format!("WetOwl {}", env!("CARGO_PKG_VERSION")),
            format!("{} · {said}", wo_update::this_build().words()),
            if on {
                button("st-update", None, if ready { "Restart Now" } else if busy { "Checking…" } else { "Check for Updates" })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let Some(u) = crate::UPDATES.get() else { return };
                        if ready {
                            if u.restart() {
                                cx.quit();
                            }
                        } else if !busy {
                            u.check_now();
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div().into_any_element()
            },
        )],
    ));
    div().id("settings-page").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(col).into_any_element()
}
