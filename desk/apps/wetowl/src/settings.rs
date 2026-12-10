//! The music player's settings, in Lumen's look: playback, the equalizer, sound, downloads,
//! the devices, the account, the look, the build. The booth's own (routing, controllers,
//! rekordbox, the stage) stay in its sheet, a click away.
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::theme::{self, Mode, pal};

use crate::equalizer::switch;
use crate::library::{Load, dim, h1};
use crate::{Page, WetOwl, lock};

fn group(title: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().px(px(4.)).pb(px(6.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(pal().text_dim)).child(title.to_uppercase()))
}

fn row(name: &str, hint: impl Into<SharedString>, what: impl IntoElement) -> Div {
    let hint: SharedString = hint.into();
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(16.))
        .py(px(12.))
        .bg(rgba(pal().hover))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(14.)).child(name.to_owned())).when(!hint.is_empty(), |d| d.child(dim(hint, 12.))))
        .child(what)
}

/// Rows of a group: rounded as one card, hairlines between.
fn card(rows: Vec<Div>) -> Div {
    let n = rows.len();
    div().flex().flex_col().rounded(px(12.)).overflow_hidden().gap(px(1.)).children(rows.into_iter().enumerate().map(move |(i, r)| r.when(i + 1 < n, |r| r)))
}

/// A plain pill (no control glass: the page scrolls, and glass is not clipped by it).
fn pill(id: impl Into<SharedString>) -> gpui::Stateful<Div> {
    div().id(id.into()).h(px(26.)).flex().items_center().rounded_full().cursor_pointer().bg(rgba(pal().hover)).hover(|d| d.bg(rgba(pal().pressed)))
}

fn chip(id: impl Into<SharedString>, label: String, on: bool) -> gpui::Stateful<Div> {
    pill(id).px(px(10.)).when(on, |d| d.bg(rgb(pal().accent))).child(div().text_size(px(12.)).text_color(rgb(if on { 0xffffff } else { pal().text })).child(label))
}

fn link(id: &'static str, label: &str) -> gpui::Stateful<Div> {
    pill(id).px(px(12.)).child(div().text_size(px(12.)).text_color(rgb(pal().accent)).child(label.to_owned()))
}

pub fn view(this: &mut WetOwl, _window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let (fade, eq, house, audio) = {
        let d = lock(&this.desk);
        let v = d.audio_view();
        (d.listen_fade(), (v.prefs.eq_on, v.prefs.eq_preset.clone()), d.house().map(|(s, u)| (s.trim_start_matches("https://").to_owned(), u.map(str::to_owned))), v)
    };
    let mut col = div().flex().flex_col().gap(px(26.)).p(px(26.)).max_w(px(760.)).child(h1("Settings"));

    // playback
    let mut fades = div().flex().gap(px(4.));
    for s in [0u8, 2, 4, 6, 8, 12] {
        fades = fades.child(chip(format!("st-fade-{s}"), if s == 0 { "Gapless".into() } else { format!("{s} s") }, (fade - s as f64).abs() < 0.5).on_click(cx.listener(move |this, _, _, cx| {
            lock(&this.desk).list_set_fade(s as f64);
            cx.notify();
        })));
    }
    col = col.child(group("Playback").child(card(vec![row("Crossfade", "How long one song fades into the next", fades)])));

    // the equalizer
    let (eq_on, preset) = eq;
    col = col.child(
        group("Equalizer").child(card(vec![
            row(
                "Equalizer",
                if eq_on { format!("On · {}", if preset.is_empty() { "Custom".into() } else { preset }) } else { "Off".into() },
                switch("st-eq", eq_on).on_click(cx.listener(|this, _, _, cx| {
                    let mut d = lock(&this.desk);
                    let p = d.audio_view().prefs;
                    d.set_listen_eq(!p.eq_on, p.eq_gains, p.eq_preamp, &p.eq_preset);
                    cx.notify();
                })),
            ),
            row("Bands and presets", "", link("st-eq-open", "Open Equalizer").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Equalizer, cx)))),
        ])),
    );

    // sound
    let out = audio.route.as_ref().and_then(|r| r.master.clone()).unwrap_or_else(|| "The system's own".into());
    col = col.child(
        group("Sound").child(card(vec![row(
            "Output",
            format!("{}{}", if audio.prefs.auto { "Automatic · " } else { "" }, out),
            link("st-sound", "Sound Settings…").on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Settings, cx))),
        )])),
    );

    // downloads
    let n = wo_house::offline::index().len();
    let size = crate::downloads::human_bytes(wo_house::offline::size());
    col = col.child(
        group("Downloads").child(card(vec![row(
            "Downloaded songs",
            format!("{} · {size}", crate::downloads::songs(n)),
            link("st-dl", "Show Downloads").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Downloads, cx))),
        )])),
    );

    // the devices
    if this.link.devices.idle() {
        this.want_devices(cx);
    }
    let mut devs = vec![];
    if let Load::Ok(list) = this.link.devices.clone() {
        for (k, d) in list.into_iter().take(12).enumerate() {
            let id = d.id;
            let hint = if d.is_this {
                "This computer".to_string()
            } else if d.live {
                "Around now".to_string()
            } else {
                d.platform.clone().unwrap_or_default()
            };
            devs.push(row(&d.label(), hint, if d.is_this { div().into_any_element() } else {
                link(Box::leak(format!("st-forget-{k}").into_boxed_str()), "Forget")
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
            }));
        }
    }
    if !devs.is_empty() {
        col = col.child(group("Devices").child(card(devs)).child(div().pt(px(6.)).px(px(4.)).child(dim("Forgetting a device signs it out of the house.", 11.))));
    }

    // the account
    let account = match house {
        Some((server, user)) => row(
            &user.unwrap_or_else(|| "Signed in".into()),
            server,
            link("st-signout", "Sign Out").on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).sign_out();
                this.lib = Default::default();
                this.link = Default::default();
                cx.notify();
            })),
        ),
        None => row("Not signed in", "Sign in from the booth's browser to reach the house's music", link("st-signin", "Open Booth").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Booth, cx)))),
    };
    col = col.child(group("Account").child(card(vec![account])));

    // the look
    let rek = theme::mode() == Mode::Rekordbox;
    col = col.child(
        group("Appearance").child(card(vec![row(
            "Look",
            "Lumen (light or dark as the system), or rekordbox's greys",
            div()
                .flex()
                .gap(px(4.))
                .child(chip("st-look-l", "Lumen".into(), !rek).on_click(cx.listener(|_, _, _, cx| {
                    theme::set_mode(Mode::System);
                    crate::prefs::set_look(false);
                    cx.notify();
                })))
                .child(chip("st-look-r", "rekordbox".into(), rek).on_click(cx.listener(|_, _, _, cx| {
                    theme::set_mode(Mode::Rekordbox);
                    crate::prefs::set_look(true);
                    cx.notify();
                }))),
        )])),
    );

    // the build
    let state = crate::UPDATES.get().map(wo_update::Updater::state);
    let ready = matches!(state, Some(wo_update::State::Ready(_)));
    let busy = matches!(state, Some(wo_update::State::Checking | wo_update::State::Fetching(..)));
    let on = state.as_ref().is_some_and(|s| !matches!(s, wo_update::State::Off(_)));
    let said = state.as_ref().map_or_else(|| "updates off".into(), wo_update::State::words);
    col = col.child(
        group("About").child(card(vec![row(
            &format!("WetOwl {}", env!("CARGO_PKG_VERSION")),
            format!("{} · {said}", wo_update::this_build().words()),
            if on {
                link("st-update", if ready { "Restart Now" } else if busy { "Checking…" } else { "Check for Updates" })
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
        )])),
    );
    div().id("settings-page").size_full().overflow_y_scroll().child(col).into_any_element()
}
