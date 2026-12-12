//! Search, as the Android app has it: what the house has (the best songs, albums, artists),
//! then what the other services found (YouTube Music, SoundCloud, Bandcamp…) by kind. A song
//! found elsewhere plays once the house has fetched it; a record or a list found elsewhere
//! opens, and can be taken whole as a playlist.
use std::collections::HashSet;

use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, img, prelude::*, px, rgb, rgba};
use lumen_ui::controls::symbol;
use lumen_ui::theme::*;
use wo_deskcore::{Record, Shelf, Snapshot};
use wo_house::{AlbumSummary, ArtistSummary, Found, FoundList};

use crate::library::{Load, big_button, card, cover_record, dim, h1, h2, shelf, track_rows};
use crate::music::{cover, mmss};
use crate::{Page, WetOwl, lock};

#[derive(Default)]
pub struct SearchState {
    /// What the answers below are for.
    q: String,
    albums: Load<Vec<AlbumSummary>>,
    artists: Load<Vec<ArtistSummary>>,
    /// What the other services found, and what those that could not be asked said.
    found: Load<(Vec<Found>, Vec<(String, String)>)>,
    /// Songs being fetched to play (by their key).
    pub fetching: HashSet<String>,
    /// A record or list found elsewhere, open (its page), and its songs.
    pub open: Option<(Found, Load<FoundList>)>,
}

/// What a service is called.
pub fn place_name(place: &str) -> &str {
    match place {
        "library" => "Library",
        "ytmusic" => "YouTube Music",
        "youtube" => "YouTube",
        "spotify" => "Spotify",
        "soundcloud" => "SoundCloud",
        "bandcamp" => "Bandcamp",
        p => p,
    }
}

impl WetOwl {
    /// The answers for `q`, asked once per search.
    fn want_search(&mut self, q: &str, cx: &mut Context<Self>) {
        if self.found.q == q {
            return;
        }
        self.found.q = q.to_owned();
        self.found.albums = Load::Busy;
        self.found.artists = Load::Busy;
        self.found.found = Load::Busy;
        let (q1, q2, q3) = (q.to_owned(), q.to_owned(), q.to_owned());
        let still = |this: &WetOwl, q: &str| this.found.q == q;
        let k = q.to_owned();
        self.ask_house(cx, move |h| h.albums(&q1, "name", 0, 24), move |this, r| {
            if still(this, &k) {
                this.found.albums = r.map(|l| l.items).map_or_else(Load::Err, Load::Ok);
            }
        });
        let k = q.to_owned();
        self.ask_house(cx, move |h| h.artists(&q2, "name", 0, 24), move |this, r| {
            if still(this, &k) {
                this.found.artists = r.map(|l| l.items).map_or_else(Load::Err, Load::Ok);
            }
        });
        let k = q.to_owned();
        let asked = self.ask_house(cx, move |h| h.everything(&q3, "all", "all"), move |this, r| {
            if still(this, &k) {
                this.found.found = r.map_or_else(Load::Err, Load::Ok);
            }
        });
        if !asked {
            self.found.found = Load::Err("Not signed in to the house".into());
        }
    }

    /// A song found elsewhere, played: at once when the house has it, else once it has
    /// fetched it (the row says so meanwhile).
    pub fn play_found(&mut self, f: Found, cx: &mut Context<Self>) {
        if let Some(t) = f.track.as_ref().filter(|t| t.ready()) {
            let r = Record::from_house(t);
            return self.play_records(r.title.clone(), vec![r], 0, false, cx);
        }
        let key = f.key();
        if !self.found.fetching.insert(key.clone()) {
            return;
        }
        let title = f.title.clone();
        self.ask_house_cx(cx, move |h| h.add_found(&f), move |this, r, cx| match r {
            Ok(t) if t.ready() => {
                this.found.fetching.remove(&key);
                let r = Record::from_house(&t);
                this.play_now(r.title.clone(), vec![r], 0, false);
            }
            Ok(t) => {
                this.toast(format!("Fetching “{title}”: it plays when the house has it"));
                this.wait_ready(t.id, key, 0, cx);
            }
            Err(e) => {
                this.found.fetching.remove(&key);
                this.toast(format!("Could not fetch “{title}”: {e}"));
            }
        });
        cx.notify();
    }

    /// A song found elsewhere, kept in the library (not played).
    fn keep_found(&mut self, f: Found, cx: &mut Context<Self>) {
        let title = f.title.clone();
        self.ask_house(cx, move |h| h.add_found(&f), move |this, r| match r {
            Ok(t) if t.ready() => this.toast(format!("“{title}” is in your library")),
            Ok(_) => this.toast(format!("“{title}” is being fetched into your library")),
            Err(e) => this.toast(format!("Not added: {e}")),
        });
    }

    /// Asks the house every two seconds (four minutes at most) whether record `id` is
    /// fetched; plays it once it is.
    fn wait_ready(&mut self, id: i64, key: String, tries: u32, cx: &mut Context<Self>) {
        if tries >= 120 {
            self.found.fetching.remove(&key);
            return self.toast("The house is still fetching it: find it in Songs once it is in".to_string());
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                this.ask_house_cx(cx, move |h| h.track(id), move |this, r, cx| match r {
                    Ok(t) if t.ready() => {
                        this.found.fetching.remove(&key);
                        let r = Record::from_house(&t);
                        this.play_now(r.title.clone(), vec![r], 0, false);
                    }
                    Ok(t) if t.state == "failed" || t.state == "error" => {
                        this.found.fetching.remove(&key);
                        this.toast(format!("“{}” could not be fetched{}", t.title, t.fail_reason.map(|w| format!(": {w}")).unwrap_or_default()));
                    }
                    // still coming (or the house did not answer this time): again
                    _ => this.wait_ready(id, key, tries + 1, cx),
                });
            });
        })
        .detach();
    }

    /// A record or a list found elsewhere, opened: its page, its songs asked of the house.
    fn open_found(&mut self, f: Found, cx: &mut Context<Self>) {
        let f2 = f.clone();
        self.found.open = Some((f.clone(), Load::Busy));
        let key = f.key();
        self.ask_house(cx, move |h| h.found_list(&f2), move |this, r| {
            if let Some((o, l)) = &mut this.found.open
                && o.key() == key
            {
                *l = r.map_or_else(Load::Err, Load::Ok);
            }
        });
        self.set_page(Page::Found { key: f.key(), title: f.title.clone() }, cx);
    }

    /// A list found elsewhere, taken whole as a playlist of this person's.
    fn take_found(&mut self, f: Found, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.take_list(&f), |this, r| match r {
            Ok(name) => {
                lock(&this.desk).refresh_playlists();
                this.toast(format!("“{name}” added to your playlists: its songs are being fetched"));
            }
            Err(e) => this.toast(format!("Not added: {e}")),
        });
    }

    fn url_cover(&mut self, url: Option<&str>, side: f32, radius: f32) -> AnyElement {
        let path = url.filter(|u| !u.is_empty()).and_then(|u| self.covers.url(&lock(&self.desk), u));
        match path {
            Some(p) => img(p).size(px(side)).rounded(px(radius)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => cover(None, &cover_record(0), side, radius),
        }
    }
}

fn badge(place: &str) -> Div {
    div().flex_none().px(px(6.)).py(px(1.)).rounded(px(4.)).bg(rgba(pal().hover)).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(pal().text_dim)).child(place_name(place).to_owned())
}

/// One song found elsewhere: a click plays it (fetched first when need be); + keeps it.
fn found_row(this: &mut WetOwl, id: impl Into<gpui::ElementId>, f: &Found, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let art = this.url_cover(f.cover_url.as_deref(), 40., 6.);
    let fetching = this.found.fetching.contains(&f.key());
    let gone = f.unavailable.clone();
    let (fp, fk) = (f.clone(), f.clone());
    div()
        .id(id)
        .group("found-row")
        .flex()
        .items_center()
        .gap(px(10.))
        .p(px(6.))
        .rounded(px(8.))
        .hover(|d| d.bg(rgba(pal().hover)))
        .when(gone.is_some(), |d| d.opacity(0.45))
        .child(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(f.title.clone()))
                .child(div().flex().items_center().gap(px(6.)).min_w_0().child(badge(&f.place)).child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(gone.clone().unwrap_or_else(|| f.subtitle.clone())))),
        )
        .when(f.known, |d| d.child(dim("In library", 11.)))
        .when(fetching, |d| d.child(dim("Fetching…", 11.)))
        .child(dim(f.duration_ms.map(|ms| mmss(ms as f64 / 1000.)).unwrap_or_default(), 12.).w(px(44.)).flex().justify_end())
        .when(gone.is_none(), |d| {
            d.child(
                div()
                    .id("keep")
                    .size(px(24.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .invisible()
                    .group_hover("found-row", |s| s.visible())
                    .hover(|d| d.bg(rgba(pal().pressed)))
                    .tooltip(lumen_ui::controls::tip("Add to Library"))
                    .child(symbol("list-add", 12., pal().text_dim))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.keep_found(fk.clone(), cx);
                    })),
            )
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.play_found(fp.clone(), cx)))
        })
}

fn section(title: &str, body: impl IntoElement) -> Div {
    div().flex().flex_col().gap(px(8.)).child(div().px(px(6.)).child(h2(title.to_owned()))).child(body)
}

pub fn view(this: &mut WetOwl, q: &str, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_search(q, cx);
    this.want_favs(cx);
    let mut col = div().flex().flex_col().gap(px(28.)).p(px(26.)).child(h1(format!("“{q}”")));

    // in the library: the best songs (all of them a click away), its albums, its artists
    let (songs, total, loading) = {
        let d = lock(&this.desk);
        let l = d.library();
        let mine = matches!(&l.shelf, Shelf::Search(s) if s == q);
        (if mine { l.rows.iter().take(6).cloned().collect::<Vec<_>>() } else { vec![] }, if mine { l.total } else { 0 }, l.loading || !mine)
    };
    // no title matched, but an artist did (a band searched by its name): their songs
    let mut by: Option<String> = None;
    let (songs, total) = match (&songs[..], this.found.artists.ok().and_then(|a| a.iter().find(|a| a.name.eq_ignore_ascii_case(q.trim())).or(a.first()).cloned())) {
        ([], Some(a)) if !loading => {
            let page = Page::Artist { name: a.name.clone() };
            by = Some(a.name.clone());
            match this.want_detail(&page, cx) {
                Load::Ok(recs) => (recs.iter().take(6).cloned().collect(), recs.len() as i64),
                _ => (vec![], 0),
            }
        }
        _ => (songs, total),
    };
    if !songs.is_empty() {
        let rows = track_rows(this, snap, "search-songs", &format!("Search “{q}”"), &songs, true, window, cx);
        let q2 = q.to_owned();
        let to = match &by {
            Some(name) => Page::Artist { name: name.clone() },
            None => Page::SearchSongs(q2.clone()),
        };
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .px(px(6.))
                        .child(h2("Songs"))
                        .child(dim(match &by {
                            Some(name) => format!("by {name} · {total} in your library"),
                            None => format!("{total} in your library"),
                        }, 12.))
                        .child(div().flex_1())
                        .when(total > songs.len() as i64, |d| {
                            d.child(
                                div().id("search-all").text_size(px(13.)).text_color(rgb(pal().accent)).cursor_pointer().child("Show All").on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx))),
                            )
                        }),
                )
                .child(rows),
        );
    } else if loading {
        col = col.child(dim("Looking in your library…", 13.));
    }
    if let Load::Ok(albums) = this.found.albums.clone()
        && !albums.is_empty()
    {
        let cards = albums
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let art = match a.cover_track_id {
                    Some(id) => this.id_cover(Some(id), 156., 8.),
                    None => this.url_cover(a.cover_url.as_deref(), 156., 8.),
                };
                let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
                card(("s-album", i), art, a.name.clone(), a.artist.clone(), 168.).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))).into_any_element()
            })
            .collect();
        col = col.child(shelf("s-albums", "Albums", None, cards));
    }
    if let Load::Ok(artists) = this.found.artists.clone()
        && !artists.is_empty()
    {
        let cards = artists
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let art = match a.cover_track_id {
                    Some(id) => this.id_cover(Some(id), 156., 78.),
                    None => this.url_cover(a.cover_url.as_deref(), 156., 78.),
                };
                let page = Page::Artist { name: a.name.clone() };
                card(("s-artist", i), art, a.name.clone(), crate::library::count(a.tracks as i64, "song"), 168.).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))).into_any_element()
            })
            .collect();
        col = col.child(shelf("s-artists", "Artists", None, cards));
    }

    // elsewhere: what the other services found, by kind
    match this.found.found.clone() {
        Load::Busy | Load::Idle => col = col.child(section("Elsewhere", dim("Asking YouTube Music, SoundCloud, Bandcamp…", 13.).px(px(6.)))),
        Load::Err(e) => col = col.child(section("Elsewhere", dim(format!("The other services could not be asked: {e}"), 13.).px(px(6.)))),
        Load::Ok((found, notes)) => {
            let away: Vec<Found> = found.into_iter().filter(|f| f.place != "library").collect();
            let songs: Vec<Found> = away.iter().filter(|f| f.plays()).take(12).cloned().collect();
            if !songs.is_empty() {
                let mut list = div().flex().flex_col();
                for (i, f) in songs.iter().enumerate() {
                    list = list.child(found_row(this, ("found", i), f, cx));
                }
                col = col.child(section("Songs Elsewhere", list));
            }
            for (kind, title) in [("album", "Albums Elsewhere"), ("playlist", "Playlists Elsewhere")] {
                let lists: Vec<Found> = away.iter().filter(|f| f.kind == kind).take(16).cloned().collect();
                if lists.is_empty() {
                    continue;
                }
                let cards = lists
                    .into_iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let art = this.url_cover(f.cover_url.as_deref(), 156., 8.);
                        let sub = format!("{} · {}", place_name(&f.place), f.subtitle);
                        card(SharedString::from(format!("f-{kind}-{i}")), art, f.title.clone(), sub, 168.).on_click(cx.listener(move |this, _, _, cx| this.open_found(f.clone(), cx))).into_any_element()
                    })
                    .collect();
                col = col.child(shelf(&format!("f-{kind}s"), title, None, cards));
            }
            if away.is_empty() {
                col = col.child(section("Elsewhere", dim("Nothing found elsewhere", 13.).px(px(6.))));
            }
            if !notes.is_empty() {
                let said = notes.iter().map(|(p, n)| format!("{}: {n}", place_name(p))).collect::<Vec<_>>().join(" · ");
                col = col.child(dim(said, 11.).px(px(6.)));
            }
        }
    }
    div().id("search-page").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(col).into_any_element()
}

/// A record or a list found elsewhere: its songs (each plays as a found song) and a way to
/// take it whole as a playlist.
pub fn found_page(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> AnyElement {
    let Some((f, list)) = this.found.open.clone() else {
        return lumen_ui::controls::placeholder("Nothing open".to_string());
    };
    let art = this.url_cover(f.cover_url.as_deref(), 180., 12.);
    let (ft, fp) = (f.clone(), f.clone());
    let head = div()
        .flex()
        .items_end()
        .gap(px(22.))
        .child(art)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .min_w_0()
                .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(rgb(pal().text_dim)).child(format!("{} · {}", if f.kind == "album" { "ALBUM" } else { "PLAYLIST" }, place_name(&f.place).to_uppercase())))
                .child(h1(list.ok().and_then(|l| l.title.clone()).unwrap_or(f.title.clone())))
                .child(dim(list.ok().and_then(|l| l.artist.clone()).unwrap_or(f.subtitle.clone()), 14.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .pt(px(8.))
                        .child(big_button("fl-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| {
                            // the first song now; the list kept as a playlist plays on from the sidebar
                            if let Some(first) = this.found.open.as_ref().and_then(|(_, l)| l.ok()).and_then(|l| l.tracks.iter().find(|t| t.plays() && t.unavailable.is_none()).cloned()) {
                                this.play_found(first, cx);
                            } else {
                                this.toast(format!("Nothing in “{}” plays", fp.title));
                            }
                        })))
                        .child(big_button("fl-take", "list-add", "Add to Playlists", false).on_click(cx.listener(move |this, _, _, cx| this.take_found(ft.clone(), cx)))),
                ),
        );
    let body = match list {
        Load::Ok(l) if l.tracks.is_empty() => dim("No songs listed", 13.).into_any_element(),
        Load::Ok(l) => {
            let mut col = div().flex().flex_col();
            for (i, t) in l.tracks.iter().enumerate() {
                col = col.child(found_row(this, ("fl-song", i), t, cx));
            }
            col.into_any_element()
        }
        Load::Err(e) => dim(format!("Its songs could not be had: {e}"), 13.).into_any_element(),
        _ => dim("Loading its songs…", 13.).into_any_element(),
    };
    div().id("found-page").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(div().flex().flex_col().gap(px(24.)).p(px(26.)).child(head).child(body)).on_mouse_down(MouseButton::Navigate(gpui::NavigationDirection::Back), cx.listener(|this, _, _, cx| {
        let q = this.found.q.clone();
        this.set_page(Page::Search(q), cx);
    })).into_any_element()
}
