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

impl WetOwl {
    /// The token typed into the settings, sent to the house to connect ListenBrainz.
    fn connect_diary(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.lib.diary_field.clone() else { return };
        let token = field.read(cx).text().trim().to_owned();
        if token.is_empty() {
            return;
        }
        self.toast("Connecting ListenBrainz…");
        self.ask_house_cx(cx, move |h| h.connect_diary(&token), move |this, r, cx| match r {
            Ok((d, history)) => {
                field.update(cx, |f, cx| f.set_text("", cx));
                this.toast(if history > 0 { format!("ListenBrainz connected: {history} earlier listens on their way") } else { "ListenBrainz connected".to_string() });
                this.lib.diary = Load::Ok(d);
            }
            Err(e) => this.toast(format!("Not connected: {e}")),
        });
    }
}

/// The Listening group: ListenBrainz (a token pasted in, or who it writes for and how far
/// it has got) and Spotify (linked, or linked before it was asked what is played there).
fn listening(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    if this.lib.diary.idle() && this.ask_house(cx, |h| h.diary(), |this, r| this.lib.diary = r.map_or_else(Load::Err, Load::Ok)) {
        this.lib.diary = Load::Busy;
    }
    if this.lib.spotify.idle() && this.ask_house(cx, |h| h.spotify(), |this, r| this.lib.spotify = r.map_or_else(Load::Err, Load::Ok)) {
        this.lib.spotify = Load::Busy;
    }
    let field = match this.lib.diary_field.clone() {
        Some(f) => f,
        None => {
            let f = cx.new(|cx| lumen_ui::input::TextInput::new("", "Paste your user token", cx).secret());
            cx.subscribe_in(&f, window, |this: &mut WetOwl, _, ev: &lumen_ui::input::InputEvent, _, cx| {
                if matches!(ev, lumen_ui::input::InputEvent::Submit) {
                    this.connect_diary(cx);
                }
                cx.notify();
            })
            .detach();
            this.lib.diary_field = Some(f.clone());
            f
        }
    };
    let lb = match this.lib.diary.clone() {
        Load::Ok(d) if d.connected => {
            let hint = match (&d.error, d.owed) {
                (Some(e), _) => format!("{} sent · not sending: {e}", d.sent),
                (None, 0) => format!("{} listens sent", d.sent),
                (None, n) => format!("{} sent · {n} on their way", d.sent),
            };
            row(
                "media-record",
                ORANGE,
                format!("ListenBrainz: {}", d.name.unwrap_or_else(|| "connected".into())),
                hint,
                button("st-lb-off", None, "Disconnect").on_click(cx.listener(|this, _, _, cx| {
                    this.ask_house(cx, |h| h.disconnect_diary(), |this, r| match r {
                        Ok(()) => this.lib.diary = Load::Idle,
                        Err(e) => this.toast(format!("Not disconnected: {e}")),
                    });
                })),
            )
        }
        Load::Err(e) => row("media-record", GREY, "ListenBrainz", format!("Not known: {e}"), div()),
        _ => row(
            "media-record",
            ORANGE,
            "ListenBrainz",
            "A diary of what you play; weekly lists from it",
            div()
                .flex()
                .gap(px(8.))
                .child(div().w(px(220.)).h(px(28.)).child(field))
                .child(button("st-lb-on", None, "Connect").on_click(cx.listener(|this, _, _, cx| this.connect_diary(cx))))
                .child(button("st-lb-get", None, "Get Token").on_click(|_, _, cx| cx.open_url("https://listenbrainz.org/settings/"))),
        ),
    };
    let link_spotify = |label: &'static str| {
        button(SharedString::from(format!("st-sp-{label}")), None, label).on_click(cx.listener(|this, _, _, cx| {
            this.ask_house_cx(cx, |h| h.spotify_authorize(), |this, r, cx| match r {
                Ok(url) => {
                    cx.open_url(&url);
                    this.toast("Finish in the browser, then come back".to_string());
                    this.lib.spotify = Load::Idle;
                }
                Err(e) => this.toast(format!("No link: {e}")),
            });
        }))
    };
    let sp = match this.lib.spotify.clone() {
        Load::Ok(s) if !s.configured => row("audio-x-generic", GREY, "Spotify", "The house has no Spotify app set up", div()),
        Load::Ok(s) if s.linked && s.needs_relink => row(
            "audio-x-generic",
            GREEN,
            format!("Spotify: {}", s.name.unwrap_or_default()),
            "Linked before WetOwl asked what you play there: link again for your top artists and songs",
            link_spotify("Link Again"),
        ),
        Load::Ok(s) if s.linked => row("audio-x-generic", GREEN, format!("Spotify: {}", s.name.unwrap_or_default()), "What you play there counts for your picks", link_spotify("Link Again")),
        Load::Ok(_) => row("audio-x-generic", GREEN, "Spotify", "Not linked", link_spotify("Link")),
        Load::Err(e) => row("audio-x-generic", GREY, "Spotify", format!("Not known: {e}"), div()),
        _ => row("audio-x-generic", GREY, "Spotify", "…", div()),
    };
    let more = row(
        "network-server",
        TEAL,
        "Other services",
        "Deezer, SoundCloud, Bandcamp, YouTube Music: link a profile, mirror its playlists",
        button("st-services", None, "Services…").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Services, cx))),
    );
    group("Listening", vec![lb, sp, more])
}

pub fn view(this: &mut WetOwl, snap: &wo_deskcore::Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let autoplay;
    let (fade, prefs, house, audio, level) = {
        let d = lock(&this.desk);
        let v = d.audio_view();
        autoplay = d.autoplay();
        (d.listen_fade(), v.prefs.clone(), d.house().map(|(s, u)| (s.trim_start_matches("https://").to_owned(), u.map(str::to_owned))), v, snap.master_level)
    };
    let mut col: Vec<(&'static str, Div)> = vec![("", div().text_size(px(26.)).font_weight(FontWeight::BOLD).child("Settings"))];

    // playback
    let fade_label = if fade < 0.5 { "Off".to_string() } else { format!("{fade:.0} seconds") };
    sec(&mut col, "Playback", group(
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
                "media-playlist-repeat",
                ORANGE,
                "Autoplay",
                "When the songs you put on run out, a station from the last one plays on",
                switch("st-autoplay", autoplay, window, {
                    let desk = this.desk.clone();
                    move |on, window, _| {
                        lock(&desk).set_autoplay(on);
                        crate::prefs::set_word("autoplay", if on { "on" } else { "off" });
                        window.refresh();
                    }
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
        sec(&mut col, "In the Background", group(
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
    sec(&mut col, "Sound", group(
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
    sec(&mut col, "Downloads", group(
        "Downloads",
        vec![row(
            "folder-download",
            GREEN,
            "Downloaded songs",
            format!("{} · {size} on this computer", crate::downloads::songs(n)),
            button("st-dl", None, "Show…").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Downloads, cx))),
        ), {
            let gb = crate::downloads::cap_gb();
            row(
                "drive-harddisk",
                GREY,
                "Keep at most",
                "Past this, the songs downloaded longest ago make room for new ones",
                pop("st-dl-cap", if gb == 0 { "No limit".into() } else { format!("{gb} GB") }, move || {
                    [0u32, 1, 2, 5, 10, 20, 50]
                        .iter()
                        .map(|&g| Item::new(if g == 0 { "No limit".to_string() } else { format!("{g} GB") }, crate::downloads::DlCap(g)).checked(g == gb))
                        .collect()
                }),
            )
        }],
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
        sec(&mut col, "Devices", group("Devices", devs).child(div().px(px(10.)).child(dim("Forgetting a device signs it out of the house.", 11.))));
    }

    // listening: the diary kept elsewhere, and what Spotify knows is played there — both
    // feed the house's picks (ListenBrainz's own lists, the taste)
    if house.is_some() {
        sec(&mut col, "Listening", listening(this, window, cx));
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
                this.lib = crate::library::Lib::saved();
                this.link = Default::default();
                cx.notify();
            })),
        ),
        None => row("system-users", GREY, "Not signed in", "Sign in from the booth to reach the house's music", button("st-signin", None, "Open Booth").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Booth, cx)))),
    };
    sec(&mut col, "Account", group("Account", vec![account]));

    // appearance
    let rek = theme::mode() == Mode::Rekordbox;
    sec(&mut col, "Appearance", group(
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
    sec(&mut col, "About", group(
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
    // the keys, as the window binds them (main.rs)
    let keys: [(&str, &str); 14] = [
        ("Space", "Play or pause"),
        ("Ctrl →  /  Ctrl ←", "Next song, back a song"),
        ("Ctrl F", "Search"),
        ("↑  ↓", "Move through a song list"),
        ("Enter", "Play the song picked"),
        ("Shift ↑  /  Shift ↓", "Pick a run of songs"),
        ("Ctrl A", "Pick every song read in"),
        ("Ctrl / Shift click", "Pick more songs; a bar does something with them all"),
        ("Esc", "Pick none"),
        ("Delete", "Take the picked row off Playing Next"),
        ("Ctrl ,", "Settings"),
        ("Ctrl 1  /  Ctrl 2", "Listen, Perform"),
        ("K", "The booth's show (performing)"),
        ("Ctrl Q", "Quit"),
    ];
    let key_rows: Vec<Div> = keys
        .iter()
        .map(|(k, what)| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(7.))
                .child(div().w(px(170.)).flex_none().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(k.to_string()))
                .child(div().flex_1().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(what.to_string()))
        })
        .collect();
    sec(&mut col, "Keyboard", group("Keyboard", key_rows));
    // the songs said Not For Me, each to be taken back
    this.want_not_for_me(cx);
    let nfm: Vec<Div> = match &this.not_for_me.songs {
        Some(Ok(songs)) if !songs.is_empty() => songs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (id, title) = (t.id, t.title.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(6.))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(format!("{} — {}", t.title, t.artists.join(", "))))
                    .child(button(SharedString::from(format!("st-nfm-{i}")), None, "Undo").on_click(cx.listener(move |this, _, _, cx| this.not_for_me(id, title.clone(), true, cx))))
            })
            .collect(),
        Some(Err(e)) => vec![div().px(px(14.)).py(px(8.)).child(dim(format!("Could not read them: {e}"), 12.))],
        _ => vec![div().px(px(14.)).py(px(8.)).child(dim("None: a song's menu › Not For Me keeps it out of stations, mixes and Discover", 12.))],
    };
    sec(&mut col, "Not For Me", group("Not For Me", nfm));
    // each section a child of the scrolled page (the index jumps to it); wide, the index
    // stands in the room left of the column
    let handle = this.settings_scroll.clone();
    let wide = this.win_w - if this.sidebar_shown() { lumen_ui::theme::SIDEBAR_W } else { 0. } >= 1100.;
    let names: Vec<&'static str> = col.iter().map(|(n, _)| *n).collect();
    let page = div()
        .id("settings-page")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&handle)
        .pt(px(crate::TOP))
        .pb(px(40.))
        .flex()
        .flex_col()
        .children(col.into_iter().map(|(_, d)| div().w_full().flex().justify_center().px(px(28.)).pb(px(22.)).child(d.w_full().max_w(px(624.)))));
    let mut index = div().absolute().top(px(crate::TOP + 52.)).left(px(24.)).w(px(150.)).flex().flex_col().gap(px(2.));
    for (i, n) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
        let h = handle.clone();
        index = index.child(
            div()
                .id(("st-index", i))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(rgb(pal().text_dim))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(pal().hover)).text_color(rgb(pal().text)))
                .child(n.to_string())
                .on_click(cx.listener(move |_, _, _, cx| {
                    h.scroll_to_item(i);
                    cx.notify();
                })),
        );
    }
    div().relative().size_full().child(page).when(wide, |d| d.child(index)).into_any_element()
}

fn sec(col: &mut Vec<(&'static str, Div)>, name: &'static str, d: Div) {
    col.push((name, d));
}
