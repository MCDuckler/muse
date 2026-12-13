//! Services: where else this person keeps music (Deezer, SoundCloud, Bandcamp, YouTube
//! Music, Spotify). A profile linked by its name; its playlists listed, each mirrored here
//! with a click (the house fetches it and keeps it in step).
use std::collections::HashMap;

use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{button, placeholder};
use lumen_ui::input::TextInput;
use lumen_ui::theme::pal;
use wo_house::{RemoteList, Service};

use crate::library::{Load, count, dim, h1, pill};
use crate::{Page, WetOwl, lock};

#[derive(Default)]
pub struct ServicesUi {
    list: Load<Vec<Service>>,
    /// The name field of each service not linked yet.
    fields: HashMap<String, Entity<TextInput>>,
    /// The service whose playlists are open, and them.
    open: Option<(String, Load<Vec<RemoteList>>)>,
    busy: bool,
}

impl WetOwl {
    fn want_services(&mut self, cx: &mut Context<Self>) {
        if self.lib.spotify.idle() && self.ask_house(cx, |h| h.spotify(), |this, r| this.lib.spotify = r.map_or_else(Load::Err, Load::Ok)) {
            self.lib.spotify = Load::Busy;
        }
        if self.services.list.idle() && self.ask_house(cx, |h| h.services(), |this, r| this.services.list = r.map_or_else(Load::Err, Load::Ok)) {
            self.services.list = Load::Busy;
        }
    }

    fn services_again(&mut self) {
        self.services.list = Load::Idle;
    }

    fn open_lists(&mut self, provider: String, cx: &mut Context<Self>) {
        if self.services.open.as_ref().is_some_and(|(p, _)| *p == provider) {
            self.services.open = None;
            return;
        }
        self.services.open = Some((provider.clone(), Load::Busy));
        let p2 = provider.clone();
        self.ask_house(cx, move |h| h.remote_lists(&p2), move |this, r| {
            if this.services.open.as_ref().is_some_and(|(p, _)| *p == provider) {
                this.services.open = Some((provider, r.map_or_else(Load::Err, Load::Ok)));
            }
        });
    }

    fn mirror(&mut self, provider: String, remote_id: String, name: String, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.mirror_list(&provider, &remote_id, &name), move |this, r| match r {
            Ok(()) => {
                this.toast("The house is fetching it: it shows under Playlists when done");
                lock(&this.desk).refresh_playlists();
            }
            Err(e) => this.toast(format!("Not mirrored: {e}")),
        });
    }
}

pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let _ = window;
    this.want_services(cx);
    let list = match this.services.list.clone() {
        Load::Ok(l) => l,
        Load::Err(e) => return placeholder(format!("The services could not be read: {e}")),
        _ => return placeholder("Loading…"),
    };
    let spotify = match &this.lib.spotify {
        Load::Ok(s) if s.configured => Some((s.linked, s.name.clone())),
        _ => None,
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(26.))
        .max_w(px(860.))
        .child(h1("Services"))
        .child(dim("Where else you keep music. Link a profile and its playlists can be mirrored here: the house finds each song and keeps the list in step.", 13.).mb(px(8.)));
    // Spotify (linked in Settings, from the browser) first, then the rest
    let mut rows: Vec<(String, String, Option<String>, String, String)> = vec![];
    if let Some((linked, name)) = spotify {
        rows.push(("spotify".into(), "Spotify".into(), linked.then(|| name.unwrap_or_else(|| "linked".into())), "Linked from Settings › Listening".into(), "browser".into()));
    }
    for s in &list {
        let who = s.linked.as_ref().map(|a| a.display_name.clone().unwrap_or_else(|| a.handle.clone()));
        rows.push((s.provider.clone(), s.label.clone(), who, s.hint.clone(), s.sign_in.clone()));
    }
    let open = this.services.open.clone();
    for (provider, label, who, hint, sign_in) in rows {
        let linked = who.is_some();
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
                    .child(dim(match &who {
                        Some(w) => format!("Linked: {w}"),
                        None => hint.clone(),
                    }, 12.)),
            );
        if linked {
            let p1 = provider.clone();
            let showing = open.as_ref().is_some_and(|(p, _)| *p == provider);
            head = head.child(button(SharedString::from(format!("svc-lists-{provider}")), None, if showing { "Hide Playlists" } else { "Playlists…" }).on_click(cx.listener(move |this, _, _, cx| {
                this.open_lists(p1.clone(), cx);
                cx.notify();
            })));
            if provider != "spotify" {
                let p2 = provider.clone();
                head = head.child(button(SharedString::from(format!("svc-unlink-{provider}")), None, "Unlink").on_click(cx.listener(move |this, _, _, cx| {
                    let p = p2.clone();
                    this.ask_house(cx, move |h| h.unlink_service(&p), |this, r| match r {
                        Ok(()) => this.services_again(),
                        Err(e) => this.toast(format!("Not unlinked: {e}")),
                    });
                })));
            }
        } else if sign_in == "name" {
            let field = this.services.fields.entry(provider.clone()).or_insert_with(|| cx.new(|cx| TextInput::new("", "Profile name or link", cx))).clone();
            let (p3, f3) = (provider.clone(), field.clone());
            let busy = this.services.busy;
            head = head
                .child(div().w(px(220.)).h(px(30.)).px(px(10.)).rounded(px(8.)).bg(rgba(pal().field_bg)).flex().items_center().child(field))
                .child(button(SharedString::from(format!("svc-link-{provider}")), None, if busy { "Linking…" } else { "Link" }).on_click(cx.listener(move |this, _, _, cx| {
                    let handle = f3.read(cx).text().trim().to_string();
                    if handle.is_empty() || this.services.busy {
                        return;
                    }
                    this.services.busy = true;
                    let p = p3.clone();
                    this.ask_house(cx, move |h| h.link_service(&p, &handle), |this, r| {
                        this.services.busy = false;
                        match r {
                            Ok(()) => this.services_again(),
                            Err(e) => this.toast(format!("Not linked: {e}")),
                        }
                    });
                    cx.notify();
                })));
        } else {
            head = head.child(dim(if sign_in == "browser" { "Link it in Settings" } else { "Needs a sign-in: link it from the phone app" }, 12.));
        }
        let mut card = div().flex().flex_col().gap(px(10.)).p(px(14.)).rounded(px(12.)).bg(rgb(pal().field_bg)).border_1().border_color(rgba(pal().hairline)).child(head);
        if let Some((_, lists)) = open.as_ref().filter(|(p, _)| *p == provider) {
            card = card.child(match lists {
                Load::Ok(ls) if ls.is_empty() => dim("No playlists there.", 12.).into_any_element(),
                Load::Ok(ls) => remote_rows(&provider, ls, cx),
                Load::Err(e) => dim(format!("Could not read them: {e}"), 12.).into_any_element(),
                _ => dim("Asking…", 12.).into_any_element(),
            });
        }
        col = col.child(card);
    }
    div().id("services-page").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(col).into_any_element()
}

fn remote_rows(provider: &str, lists: &[RemoteList], cx: &mut Context<WetOwl>) -> AnyElement {
    let mut col = div().flex().flex_col().border_t_1().border_color(rgba(pal().separator)).pt(px(6.));
    for (i, l) in lists.iter().enumerate() {
        let size = l.count.map(|n| count(n, "song")).unwrap_or_default();
        let status = match &l.mirror {
            Some(m) if m.unmatched > 0 => format!("Mirrored · {} here, {} not found yet", m.items, m.unmatched),
            Some(m) => format!("Mirrored · {} here", m.items),
            None => String::new(),
        };
        let (p, rid, name) = (provider.to_owned(), l.remote_id.clone(), l.name.clone());
        let mirrored = l.mirror.as_ref().map(|m| (m.playlist_id, l.name.clone()));
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(5.))
                .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(13.)).child(l.name.clone())).child(dim([size, l.owner.clone().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), 11.)))
                .when(!status.is_empty(), |d| d.child(dim(status.clone(), 11.).text_color(rgb(pal().accent))))
                .when_some(mirrored, |d, (pid, nm)| {
                    d.child(pill(SharedString::from(format!("svc-open-{i}"))).px(px(10.)).child(div().text_size(px(12.)).child("Open")).on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Playlist { id: pid, name: nm.clone() }, cx))))
                })
                .child(pill(SharedString::from(format!("svc-mirror-{i}"))).px(px(10.)).child(div().text_size(px(12.)).child(if l.mirror.is_some() { "Update" } else { "Mirror" })).on_click(cx.listener(move |this, _, _, cx| this.mirror(p.clone(), rid.clone(), name.clone(), cx)))),
        );
    }
    col.into_any_element()
}
