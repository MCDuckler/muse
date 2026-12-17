//! Search, as the Android app has it: what the house has — the one thing most likely meant,
//! the best songs, playlists, albums, artists — then what the other services found (YouTube
//! Music, SoundCloud, Bandcamp…); all of it, or one kind. A song found elsewhere plays once
//! the house has fetched it; a record or a list found elsewhere opens, and can be taken
//! whole as a playlist.
use std::collections::HashSet;

use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, img, prelude::*, px, rgb, rgba};
use lumen_ui::controls::symbol;
use lumen_ui::theme::*;
use wo_deskcore::{Record, Shelf, Snapshot};
use wo_house::{AlbumSummary, ArtistSummary, Found, FoundList, PlaylistSummary};

use crate::library::{Load, album_card, artist_card, big_button, card, count, cover_record, dim, h1, h2, shelf, track_rows_why};
use crate::places::{TILE_ART, columns, tile};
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
    /// Which kind of answer shows.
    kind: Kind,
    /// Those opened before it (to come back to).
    opened: Vec<Found>,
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
        self.found.kind = Kind::All;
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

    /// A song of a list here that the house has not fetched yet: fetched before the others,
    /// played once it is in.
    pub fn fetch_to_play(&mut self, r: &Record, cx: &mut Context<Self>) {
        let (id, title, key) = (r.id, r.title.clone(), fetch_key(r));
        if !self.found.fetching.insert(key.clone()) {
            return;
        }
        let asked = self.ask_house_cx(cx, move |h| h.promote(&[id]), move |this, r, cx| match r {
            Ok(()) => {
                this.toast(format!("Fetching “{title}”: it plays when the house has it"));
                this.wait_ready(id, key, 0, cx);
            }
            Err(e) => {
                this.found.fetching.remove(&key);
                this.toast(format!("Could not fetch “{title}”: {e}"));
            }
        });
        if !asked {
            self.found.fetching.remove(&fetch_key(r));
        }
        cx.notify();
    }

    /// `r` is on its way (see [`Self::fetch_to_play`]).
    pub fn fetching(&self, r: &Record) -> bool {
        self.found.fetching.contains(&fetch_key(r))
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
        let page = Page::Found { key: f.key(), title: f.title.clone() };
        self.read_found(f, cx);
        self.set_page(page, cx);
    }

    fn read_found(&mut self, f: Found, cx: &mut Context<Self>) {
        let key = f.key();
        self.found.opened.retain(|o| o.key() != key);
        self.found.opened.push(f.clone());
        self.found.open = Some((f.clone(), Load::Busy));
        self.ask_house(cx, move |h| h.found_list(&f), move |this, r| {
            if let Some((o, l)) = &mut this.found.open
                && o.key() == key
            {
                *l = r.map_or_else(Load::Err, Load::Ok);
            }
        });
    }

    /// Back on the page of the one called `key`: read again when another was open since.
    pub fn reopen_found(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.found.open.as_ref().is_some_and(|(o, _)| o.key() == key) {
            return;
        }
        if let Some(f) = self.found.opened.iter().find(|o| o.key() == key).cloned() {
            self.read_found(f, cx);
        }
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

    pub(crate) fn url_cover(&mut self, url: Option<&str>, side: f32, radius: f32) -> AnyElement {
        let path = url.filter(|u| !u.is_empty()).and_then(|u| self.covers.url(&lock(&self.desk), u));
        match path {
            Some(p) => img(p).size(px(side)).rounded(px(radius)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => cover(None, &cover_record(0), side, radius),
        }
    }
}

fn fetch_key(r: &Record) -> String {
    format!("track {}", r.id)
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

/// The chips over the answers: all of them, or one kind.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Kind {
    #[default]
    All,
    Songs,
    Albums,
    Artists,
    Playlists,
    Elsewhere,
}

const KINDS: [(Kind, &str); 6] = [(Kind::All, "All"), (Kind::Songs, "Songs"), (Kind::Albums, "Albums"), (Kind::Artists, "Artists"), (Kind::Playlists, "Playlists"), (Kind::Elsewhere, "Elsewhere")];

/// How well `name` answers `q` (both as typed): its whole name, its start, a word's start,
/// somewhere in it; 0: not at all.
fn fits(name: &str, q: &str) -> u32 {
    let (name, q) = (name.trim().to_lowercase(), q.trim().to_lowercase());
    if q.is_empty() {
        0
    } else if name == q {
        4
    } else if name.starts_with(&q) {
        3
    } else if name.split_whitespace().any(|w| w.starts_with(&q)) {
        2
    } else {
        u32::from(name.contains(&q))
    }
}

/// The one thing most likely meant: the best fit, an artist before a playlist, an album and
/// a song that fit as well. `None`: nothing fits by its name.
fn top_result(q: &str, artists: &[ArtistSummary], playlists: &[PlaylistSummary], albums: &[AlbumSummary], songs: &[Record]) -> Option<Top> {
    let best = |n: Option<(u32, usize)>, at: fn(usize) -> Top| n.filter(|x| x.0 > 0).map(|(f, i)| (f, at(i)));
    fn first(fits: impl Iterator<Item = u32>) -> Option<(u32, usize)> {
        // (of those that fit as well, the first)
        fits.enumerate().map(|(i, f)| (f, i)).max_by_key(|&(f, i)| (f, std::cmp::Reverse(i)))
    }
    [
        best(first(artists.iter().map(|a| fits(&a.name, q))), Top::Artist),
        best(first(playlists.iter().map(|p| fits(&p.name, q))), Top::Playlist),
        best(first(albums.iter().map(|a| fits(&a.name, q))), Top::Album),
        best(first(songs.iter().map(|r| fits(&r.title, q))), Top::Song),
    ]
    .into_iter()
    .flatten()
    .rev()
    .max_by_key(|x| x.0)
    .map(|x| x.1)
}

/// A place in the answers' lists.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Top {
    Artist(usize),
    Playlist(usize),
    Album(usize),
    Song(usize),
}

/// The Top Result: large, a click opens it (a song plays).
fn top_card(id: &'static str, art: AnyElement, name: String, kind: String, page: Option<Page>, w: f32, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    div()
        .id(id)
        .group("top")
        .relative()
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(14.))
        .p(px(18.))
        .rounded(px(14.))
        .bg(rgba(pal().hover))
        .hover(|d| d.bg(rgba(pal().pressed)))
        .cursor_pointer()
        .child(art)
        .child(div().flex().flex_col().gap(px(4.)).child(div().truncate().text_size(px(22.)).font_weight(FontWeight::BOLD).child(name)).child(dim(kind, 13.).truncate()))
        .children(page.map(|p| div().absolute().right(px(16.)).bottom(px(16.)).child(crate::places::hover_play("top-play".into(), "top", 44., p, cx))))
}

/// The playlists named like `q`, the best fits first.
fn named(lists: &[PlaylistSummary], q: &str) -> Vec<PlaylistSummary> {
    let mut out: Vec<PlaylistSummary> = lists.iter().filter(|p| fits(&p.name, q) > 0).cloned().collect();
    out.sort_by_key(|p| std::cmp::Reverse(fits(&p.name, q)));
    out
}

pub fn view(this: &mut WetOwl, q: &str, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_search(q, cx);
    this.want_favs(cx);
    let kind = this.found.kind;
    let on = |k: Kind| kind == Kind::All || kind == k;
    let me = cx.entity();
    let at = KINDS.iter().position(|k| k.0 == kind).unwrap_or(0);
    let chips = lumen_ui::controls::segmented_text("search-kinds", &KINDS.map(|k| k.1), 84., at, move |i, _, cx| {
        me.update(cx, |this, cx| {
            this.found.kind = KINDS[i].0;
            cx.notify();
        })
    }, window);
    let mut col = div().flex().flex_col().gap(px(28.)).px(px(22.)).pt(px(10.)).pb(px(30.)).child(
        div().flex().flex_col().gap(px(14.)).px(px(6.)).child(h1(format!("“{q}”"))).child(div().flex().child(chips)),
    );

    // what is here: the best songs, the albums, the artists, the playlists by their names
    let (songs, total, loading, playlists) = {
        let d = lock(&this.desk);
        let l = d.library();
        let mine = matches!(&l.shelf, Shelf::Search(s) if s == q);
        (if mine { l.rows.clone() } else { vec![] }, if mine { l.total } else { 0 }, l.loading || !mine, named(&l.playlists, q))
    };
    let albums = this.found.albums.ok().cloned().unwrap_or_default();
    let artists = this.found.artists.ok().cloned().unwrap_or_default();
    // no title matched, but an artist did (a band searched by its name): their songs
    let mut by: Option<String> = None;
    let (songs, total) = match (&songs[..], artists.iter().find(|a| a.name.eq_ignore_ascii_case(q.trim())).or(artists.first())) {
        ([], Some(a)) if !loading => {
            let page = Page::Artist { name: a.name.clone() };
            by = Some(a.name.clone());
            match this.want_detail(&page, cx) {
                Load::Ok(recs) => (recs.clone(), recs.len() as i64),
                _ => (vec![], 0),
            }
        }
        _ => (songs, total),
    };
    let waiting = loading || matches!(this.found.albums, Load::Busy) || matches!(this.found.artists, Load::Busy);

    // the one most likely meant, beside the songs
    let w = this.page_w(28.);
    let beside = w > 760.;
    let top = (kind == Kind::All && !waiting).then(|| top_result(q, &artists, &playlists, &albums, &songs)).flatten().map(|t| {
        let tw = if beside { 300. } else { w };
        match t {
            Top::Artist(i) => {
                let a = &artists[i];
                let art = match (a.cover_track_id, a.cover_url.as_deref()) {
                    (None, Some(u)) => this.url_cover(Some(u), 96., 48.),
                    (id, _) => this.id_cover(id, 96., 48.),
                };
                let page = Page::Artist { name: a.name.clone() };
                let menu = crate::places::menu_on(page.clone(), a.cover_track_id, cx);
                let to = page.clone();
                top_card("top-result", art, a.name.clone(), format!("Artist · {}", count(a.tracks, "song")), Some(page), tw, cx).on_mouse_down(MouseButton::Right, menu).on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
            }
            Top::Album(i) => {
                let a = &albums[i];
                let art = match (a.cover_track_id, a.cover_url.as_deref()) {
                    (None, Some(u)) => this.url_cover(Some(u), 96., 8.),
                    (id, _) => this.id_cover(id, 96., 8.),
                };
                let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
                let menu = crate::places::menu_on(page.clone(), a.cover_track_id, cx);
                let to = page.clone();
                top_card("top-result", art, a.name.clone(), format!("Album · {}", a.artist), Some(page), tw, cx).on_mouse_down(MouseButton::Right, menu).on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
            }
            Top::Playlist(i) => {
                let p = &playlists[i];
                let art = this.playlist_face(p, 96., 8., true);
                let page = Page::Playlist { id: p.id, name: p.name.clone() };
                let menu = crate::places::menu_on(page.clone(), None, cx);
                let to = page.clone();
                top_card("top-result", art, p.name.clone(), format!("Playlist · {}", count(p.items, "song")), Some(page), tw, cx).on_mouse_down(MouseButton::Right, menu).on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
            }
            Top::Song(i) => {
                let r = songs[i].clone();
                let art = this.rec_cover(&r, 96., 8.);
                let (r1, r2) = (r.clone(), r.clone());
                top_card("top-result", art, r.title.clone(), format!("Song · {}", r.artist), None, tw, cx)
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx)))
                    .on_click(cx.listener(move |this, _, _, cx| this.play_records(r1.title.clone(), vec![r1.clone()], 0, false, cx)))
            }
        }
    });
    let songs_part = (on(Kind::Songs) && !songs.is_empty()).then(|| {
        let most = if kind == Kind::Songs { 100 } else if top.is_some() { 5 } else { 6 };
        let some: Vec<Record> = songs.iter().take(most).cloned().collect();
        // (the Top Result is beside them)
        let room = if top.is_some() && beside { w - 324. } else { w };
        let rows = track_rows_why(this, snap, "search-songs", &format!("Search “{q}”"), &some, true, &[], room, window, cx);
        let to = match &by {
            Some(name) => Page::Artist { name: name.clone() },
            None => Page::SearchSongs(q.to_owned()),
        };
        div()
            .flex_1()
            .min_w_0()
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
                    .when(total > some.len() as i64, |d| {
                        d.child(div().id("search-all").text_size(px(13.)).text_color(rgb(pal().accent)).cursor_pointer().child("See All").on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx))))
                    }),
            )
            .child(rows)
    });
    let nothing = |what: &str| dim(format!("No {what} in your library match “{q}”"), 13.).px(px(6.));
    match (top, songs_part) {
        (Some(t), s) => {
            let t = div().flex().flex_col().gap(px(8.)).flex_none().child(div().px(px(6.)).child(h2("Top Result"))).child(div().px(px(6.)).child(t));
            let pair = div().flex().gap(px(24.)).child(t).children(s);
            col = col.child(if beside { pair } else { pair.flex_col() });
        }
        (None, Some(s)) => col = col.child(s.flex_none()),
        (None, None) if waiting && kind != Kind::Elsewhere => col = col.child(dim("Looking in your library…", 13.).px(px(6.))),
        (None, None) if kind == Kind::Songs => col = col.child(nothing("songs")),
        _ => {}
    }
    if on(Kind::Playlists) && !playlists.is_empty() {
        let (cols, tw) = columns(w, 220., 12., 4);
        let most = if kind == Kind::All { cols } else { playlists.len() };
        let mut grid = div().px(px(6.)).flex().flex_wrap().gap(px(12.));
        for p in playlists.iter().take(most) {
            let art = this.playlist_face(p, TILE_ART.0, TILE_ART.1, false);
            grid = grid.child(tile(format!("s-pl-{}", p.id).into(), art, Page::Playlist { id: p.id, name: p.name.clone() }, None, count(p.items, "song"), tw, cx));
        }
        col = col.child(section("Playlists", grid));
    } else if kind == Kind::Playlists {
        col = col.child(nothing("playlists"));
    }
    // one kind alone fills the page; among the rest each is a row
    let cw = if kind == Kind::All { 168. } else { columns(this.page_w(22.), 172., 6., 99).1 };
    if on(Kind::Albums) && !albums.is_empty() {
        let cards: Vec<_> = albums.iter().enumerate().map(|(i, a)| album_card(this, "s-album", i, a, cw, cx)).collect();
        col = col.child(if kind == Kind::All { shelf(this, "s-albums", "Albums", None, cw, cards, cx) } else { section("Albums", div().flex().flex_wrap().gap(px(6.)).children(cards)) });
    } else if kind == Kind::Albums && !waiting {
        col = col.child(nothing("albums"));
    }
    if on(Kind::Artists) && !artists.is_empty() {
        let cards: Vec<_> = artists.iter().enumerate().map(|(i, a)| artist_card(this, "s-artist", i, a, cw, cx)).collect();
        col = col.child(if kind == Kind::All { shelf(this, "s-artists", "Artists", None, cw, cards, cx) } else { section("Artists", div().flex().flex_wrap().gap(px(6.)).children(cards)) });
    } else if kind == Kind::Artists && !waiting {
        col = col.child(nothing("artists"));
    }
    if on(Kind::Elsewhere) {
        col = elsewhere(this, col, kind == Kind::Elsewhere, cx);
    }
    div().id("search-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}

/// What the other services found, by kind (`whole`: all of it, else its best).
fn elsewhere(this: &mut WetOwl, mut col: Div, whole: bool, cx: &mut Context<WetOwl>) -> Div {
    match this.found.found.clone() {
        Load::Busy | Load::Idle => col = col.child(section("Elsewhere", dim("Asking YouTube Music, SoundCloud, Bandcamp…", 13.).px(px(6.)))),
        Load::Err(e) => col = col.child(section("Elsewhere", dim(format!("The other services could not be asked: {e}"), 13.).px(px(6.)))),
        Load::Ok((found, notes)) => {
            let away: Vec<Found> = found.into_iter().filter(|f| f.place != "library").collect();
            let songs: Vec<Found> = away.iter().filter(|f| f.plays()).take(if whole { 40 } else { 6 }).cloned().collect();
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
                col = col.child(shelf(this, &format!("f-{kind}s"), title, None, 168., cards, cx));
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
    col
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
    div().id("found-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(div().flex().flex_col().gap(px(24.)).p(px(26.)).child(head).child(body)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_result_is_the_best_fit() {
        let ar = |n: &str| ArtistSummary { name: n.into(), ..Default::default() };
        let al = |n: &str| AlbumSummary { name: n.into(), ..Default::default() };
        let pl = |n: &str| serde_json::from_value::<PlaylistSummary>(serde_json::json!({ "id": 1, "name": n })).unwrap();
        let so = |n: &str| Record { title: n.into(), ..cover_record(1) };
        // a whole name before a part of one; an artist before an album that fits as well
        assert_eq!(top_result("awake", &[ar("Awakening")], &[pl("Awake")], &[al("Awake")], &[]), Some(Top::Playlist(0)));
        assert_eq!(top_result("Jungle", &[ar("The Jungle Boys"), ar("jungle")], &[], &[al("Jungle")], &[so("Jungle")]), Some(Top::Artist(1)));
        // the first of those that fit as well
        assert_eq!(top_result("rude", &[], &[], &[], &[so("Boy"), so("Rude Boy"), so("Rude Girl")]), Some(Top::Song(1)));
        assert_eq!(top_result("xyz", &[ar("A")], &[pl("B")], &[al("C")], &[so("D")]), None);
        assert_eq!(top_result(" ", &[ar("A")], &[], &[], &[]), None);
    }

    #[test]
    fn playlists_by_name_the_best_fit_first() {
        let pl = |n: &str| serde_json::from_value::<PlaylistSummary>(serde_json::json!({ "id": 1, "name": n })).unwrap();
        let got = named(&[pl("Hard techno"), pl("Pop"), pl("Techno"), pl("technoid")], "techno");
        assert_eq!(got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Techno", "technoid", "Hard techno"]);
    }
}
