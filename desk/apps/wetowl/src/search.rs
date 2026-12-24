//! Search: the one thing most likely meant, then songs, playlists, albums and artists — the
//! library's and what YouTube Music, YouTube, SoundCloud, Bandcamp and Spotify have, in one
//! list of each kind. A song plays at once wherever it is; one not in the library has a +
//! where the library's have a ✓. In Library shows only what is.
//!
//! Each service is asked by itself and comes in when it answers: what is on the page stays
//! where it is, what comes later goes after it.
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Stateful, Window, div, img, prelude::*, px, rgb, rgba};
use lumen_ui::theme::*;
use wo_deskcore::{Record, Shelf, Snapshot};
use wo_house::{AlbumSummary, ArtistSummary, Found, FoundList, PlaylistSummary};

use crate::library::{Load, album_card, artist_card, card, count, cover_record, dim, h1, h2, shelf, track_rows_why};
use crate::places::{TILE_ART, columns, tile};
use crate::music::cover;
use crate::{Page, WetOwl, lock};

#[derive(Default)]
pub struct SearchState {
    /// What the answers below are for.
    q: String,
    albums: Load<Vec<AlbumSummary>>,
    artists: Load<Vec<ArtistSummary>>,
    /// What the services found, in the order it goes on the page.
    away: Vec<Found>,
    /// Answers held back until YouTube Music's (the best there is) has its place before them.
    held: Vec<Found>,
    /// What those that could not be asked said.
    notes: Vec<(String, String)>,
    /// Services still to answer, whether YouTube Music has, and when they were asked.
    left: usize,
    led: bool,
    asked_at: Option<Instant>,
    /// A record or list found elsewhere, open (its page), and its songs.
    pub open: Option<(Found, Load<FoundList>)>,
    /// The song the pointer rests on.
    pub resting: Option<i64>,
    /// Which kind of answer shows.
    kind: Kind,
    /// Those opened before it (to come back to).
    opened: Vec<Found>,
}

/// The services asked, each by itself.
const PLACES: [&str; 5] = ["ytmusic", "youtube", "soundcloud", "bandcamp", "spotify"];
/// So long the others' answers wait for YouTube Music's.
const LEAD: Duration = Duration::from_millis(2500);

impl SearchState {
    /// A service's answer: after what is on the page already, what is there not again.
    fn came(&mut self, place: &str, items: Vec<Found>) {
        self.left = self.left.saturating_sub(1);
        self.led |= place == "ytmusic";
        if place == "ytmusic" {
            self.put(items);
        } else {
            self.held.extend(items);
        }
        self.release();
    }

    /// The answers held back put on the page, once they need not wait any more.
    fn release(&mut self) {
        if self.led || self.left == 0 || self.asked_at.is_some_and(|t| t.elapsed() >= LEAD) {
            let held = std::mem::take(&mut self.held);
            self.put(held);
        }
    }

    fn put(&mut self, items: Vec<Found>) {
        for f in items.into_iter().filter(|f| f.place != "library" && f.unavailable.is_none()) {
            if !self.away.iter().any(|x| x.key() == f.key() || same_found(x, &f)) {
                self.away.push(f);
            }
        }
    }

    /// The best of what the services have is on the page (or they have none).
    fn settled(&self) -> bool {
        self.held.is_empty() && (self.led || self.left == 0 || self.asked_at.is_some_and(|t| t.elapsed() >= LEAD))
    }

    /// Who the open record or list is by, as its own page says.
    pub fn by(&self) -> Option<String> {
        self.open.as_ref().and_then(|(_, l)| l.ok()).and_then(|l| l.artist.clone()).filter(|a| !a.is_empty())
    }
}

/// Letters and digits only, small: names compared by them.
pub fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The same song (or record) from two services: its name and who it is by; a song's length
/// within a few seconds.
pub fn same(a: (&str, &str, i64), b: (&str, &str, i64)) -> bool {
    let who = |s: &str| plain(s.split(" · ").next().unwrap_or("").split(", ").next().unwrap_or(""));
    plain(a.0) == plain(b.0) && who(a.1) == who(b.1) && (a.2 == 0 || b.2 == 0 || (a.2 - b.2).abs() <= 4)
}

fn same_found(a: &Found, b: &Found) -> bool {
    let secs = |f: &Found| f.duration_ms.unwrap_or(0) / 1000;
    (a.plays() && b.plays() || a.kind == b.kind) && same((&a.title, &a.subtitle, secs(a)), (&b.title, &b.subtitle, secs(b)))
}

/// Every word of `q` is in the song's name, its artists' or its album's: what was meant,
/// rather than something like it.
fn meant(r: &Record, q: &str) -> bool {
    let all = format!("{} {} {}", r.title, r.artist, r.tags.album).to_lowercase();
    let all_plain = plain(&all);
    q.to_lowercase().split_whitespace().all(|w| all.contains(w) || (!plain(w).is_empty() && all_plain.contains(&plain(w))))
}

/// The songs as they go on the page: the library's that were meant (`few`: the first of
/// them only, so there is room for the rest), then the services', then the library's that
/// are only like it (once the services' are in: nothing moves when they come).
fn merged(here: &[Record], away: &[Record], q: &str, few: Option<usize>, settled: bool) -> Vec<Record> {
    let (sure, like): (Vec<&Record>, Vec<&Record>) = here.iter().partition(|r| meant(r, q));
    let mut out: Vec<Record> = sure.into_iter().take(few.unwrap_or(usize::MAX)).cloned().collect();
    let secs = |r: &Record| r.seconds as i64;
    for r in away {
        if !here.iter().chain(&out).any(|x| x.id == r.id || same((&x.title, &x.artist, secs(x)), (&r.title, &r.artist, secs(r)))) {
            out.push(r.clone());
        }
    }
    if settled {
        out.extend(like.into_iter().cloned());
    }
    out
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
        self.found.away.clear();
        self.found.held.clear();
        self.found.notes.clear();
        self.found.left = PLACES.len();
        self.found.led = false;
        self.found.asked_at = Some(Instant::now());
        let (q1, q2) = (q.to_owned(), q.to_owned());
        let still = |this: &WetOwl, q: &str| this.found.q == q;
        let k = q.to_owned();
        self.ask_house(cx, move |h| h.albums(&q1, "name", 0, 24, wo_house::Among::Here), move |this, r| {
            if still(this, &k) {
                this.found.albums = r.map(|l| l.items).map_or_else(Load::Err, Load::Ok);
            }
        });
        let k = q.to_owned();
        self.ask_house(cx, move |h| h.artists(&q2, "name", 0, 24, wo_house::Among::Here), move |this, r| {
            if still(this, &k) {
                this.found.artists = r.map(|l| l.items).map_or_else(Load::Err, Load::Ok);
            }
        });
        for place in PLACES {
            let (q3, k) = (q.to_owned(), q.to_owned());
            let asked = self.ask_house(cx, move |h| h.everything(&q3, "all", place), move |this, r| {
                if still(this, &k) {
                    let items = match r {
                        Ok((items, notes)) => {
                            this.found.notes.extend(notes);
                            items
                        }
                        Err(e) => {
                            this.found.notes.push((place.to_owned(), e));
                            vec![]
                        }
                    };
                    this.found.came(place, items);
                }
            });
            if !asked {
                self.found.left = 0;
            }
        }
        // (those that waited for YouTube Music go on the page without it)
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAD + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                this.found.release();
                cx.notify();
            });
        })
        .detach();
    }

    /// The songs of the record or list open, as records.
    pub fn found_records(&self) -> Load<Vec<Record>> {
        let Some((f, l)) = &self.found.open else { return Load::Idle };
        match l {
            Load::Ok(l) => {
                let d = lock(&self.desk);
                Load::Ok(
                    l.tracks
                        .iter()
                        .map(|t| {
                            // (what the list leaves out of its songs it says of itself)
                            let mut t = t.clone();
                            t.cover_url = t.cover_url.or(f.cover_url.clone());
                            if f.kind == "album" {
                                t.album = t.album.or(Some(l.title.clone().unwrap_or(f.title.clone())));
                            }
                            if t.subtitle.is_empty() {
                                t.subtitle = l.artist.clone().unwrap_or_default();
                            }
                            d.as_known(&Record::from_found(&t))
                        })
                        .collect(),
                )
            }
            Load::Err(e) => Load::Err(format!("Its songs could not be had: {e}")),
            _ => Load::Busy,
        }
    }

    /// An artist's record that is not here, opened as YouTube Music has it: its page at once,
    /// its songs as they come.
    pub fn open_album_named(&mut self, title: &str, artist: &str, cover: Option<String>, cx: &mut Context<Self>) {
        let f = Found { kind: "album".into(), place: "ytmusic".into(), id: format!("{BY_NAME}{artist}\n{title}"), title: title.into(), subtitle: artist.into(), cover_url: cover, ..Default::default() };
        self.open_found(f, cx);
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
        self.ask_house(cx, move |h| h.found_list(&real(&h, &f)?), move |this, r| {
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
    pub fn take_found(&mut self, f: Found, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.take_list(&real(&h, &f)?), |this, r| match r {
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

/// Before the artist and title of a record known only by them.
const BY_NAME: &str = "?";

/// The record itself, where it is known only by its name: looked for on YouTube Music.
fn real(h: &wo_house::House, f: &Found) -> Result<Found, wo_house::Error> {
    let Some((artist, title)) = f.id.strip_prefix(BY_NAME).and_then(|n| n.split_once('\n')) else { return Ok(f.clone()) };
    let (hits, _) = h.everything(&format!("{artist} {title}"), "album", &f.place)?;
    let by = |x: &&Found| plain(&x.subtitle).contains(&plain(artist));
    let named = |x: &&Found| plain(&x.title) == plain(title);
    let near = |x: &&Found| !plain(title).is_empty() && (plain(&x.title).starts_with(&plain(title)) || plain(title).starts_with(&plain(&x.title)));
    let hits: Vec<&Found> = hits.iter().filter(|x| x.kind == "album" && x.place != "library").collect();
    hits.iter()
        .copied()
        .find(|x| named(x) && by(x))
        .or_else(|| hits.iter().copied().find(|x| near(x) && by(x)))
        .or_else(|| hits.iter().copied().find(named))
        .cloned()
        .ok_or_else(|| wo_house::Error::Net(format!("YouTube Music has no “{title}” by {artist}")))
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
    /// Only what is in the library, of every kind.
    Here,
}

const KINDS: [(Kind, &str); 6] = [(Kind::All, "All"), (Kind::Songs, "Songs"), (Kind::Albums, "Albums"), (Kind::Artists, "Artists"), (Kind::Playlists, "Playlists"), (Kind::Here, "In Library")];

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

/// The artist `q` names, by the songs found: one the library has nothing by is an artist all
/// the same. (More than one song: a single one may be anybody's.)
fn artist_by_songs(q: &str, songs: &[Record]) -> Option<ArtistSummary> {
    let name = |r: &Record| r.artist.split(", ").next().unwrap_or("").trim().to_owned();
    let theirs: Vec<&Record> = songs.iter().take(20).filter(|r| !plain(q).is_empty() && plain(&name(r)) == plain(q)).collect();
    (theirs.len() > 1).then(|| ArtistSummary { name: name(theirs[0]), cover_url: theirs.iter().find_map(|r| r.tags.cover_url.clone()), ..Default::default() })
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
    let all = matches!(kind, Kind::All | Kind::Here);
    let on = |k: Kind| all || kind == k;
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
    // what the services have beside it
    let (away, settled) = if kind == Kind::Here { (vec![], true) } else { (this.found.away.clone(), this.found.settled()) };
    let away_songs: Vec<Record> = {
        let d = lock(&this.desk);
        away.iter().filter(|f| f.plays()).map(|f| d.as_known(&Record::from_found(f))).collect()
    };
    let lists = |kind: &str| away.iter().filter(|f| f.kind == kind).cloned().collect::<Vec<Found>>();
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
    let mut artists = artists;
    if !artists.iter().any(|a| plain(&a.name) == plain(q)) {
        artists.extend(artist_by_songs(q, &away_songs));
    }
    let waiting = loading || matches!(this.found.albums, Load::Busy) || matches!(this.found.artists, Load::Busy);

    let here = songs;
    let songs = if loading { vec![] } else { merged(&here, &away_songs, q, all.then_some(if kind == Kind::Here { 8 } else { 4 }), settled) };

    // the one most likely meant, beside the songs
    let w = this.page_w(28.);
    let beside = w > 760.;
    let top = (all && !waiting).then(|| top_result(q, &artists, &playlists, &albums, &songs[..songs.len().min(8)])).flatten().map(|t| {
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
                top_card("top-result", art, a.name.clone(), if a.tracks > 0 { format!("Artist · {}", count(a.tracks, "song")) } else { "Artist".into() }, Some(page), tw, cx).on_mouse_down(MouseButton::Right, menu).on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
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
        let most = if kind == Kind::Songs { 100 } else { 8 };
        let some: Vec<Record> = songs.iter().take(most).cloned().collect();
        // (the Top Result is beside them)
        let room = if top.is_some() && beside { w - 324. } else { w };
        let rows = track_rows_why(this, snap, "search-songs", &format!("Search “{q}”"), &some, true, &[], room, window, cx);
        let to = by.as_ref().map(|name| Page::Artist { name: name.clone() });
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
                        Some(name) if total > 0 => format!("by {name} · {total} in your library"),
                        _ if total > 0 => format!("{total} in your library"),
                        _ => String::new(),
                    }, 12.))
                    .child(div().flex_1())
                    .when(kind != Kind::Songs && songs.len() > some.len(), |d| {
                        d.child(div().id("search-all").text_size(px(13.)).text_color(rgb(pal().accent)).cursor_pointer().child("See All").on_click(cx.listener(move |this, _, _, cx| match &to {
                            Some(p) => this.set_page(p.clone(), cx),
                            None => {
                                this.found.kind = Kind::Songs;
                                cx.notify();
                            }
                        })))
                    }),
            )
            .child(rows)
    });
    let busy = kind != Kind::Here && this.found.left > 0;
    let nothing = |what: &str| dim(if busy { format!("Looking for {what}…") } else { format!("No {what} match “{q}”") }, 13.).px(px(6.));
    match (top, songs_part) {
        (Some(t), s) => {
            let t = div().flex().flex_col().gap(px(8.)).flex_none().child(div().px(px(6.)).child(h2("Top Result"))).child(div().px(px(6.)).child(t));
            let pair = div().flex().gap(px(24.)).child(t).children(s);
            col = col.child(if beside { pair } else { pair.flex_col() });
        }
        (None, Some(s)) => col = col.child(s.flex_none()),
        (None, None) if waiting || busy => col = col.child(dim("Looking…", 13.).px(px(6.))),
        (None, None) if kind == Kind::Songs => col = col.child(nothing("songs")),
        _ => {}
    }
    let away_lists = lists("playlist");
    if on(Kind::Playlists) && !(playlists.is_empty() && away_lists.is_empty()) {
        let (cols, tw) = columns(w, 220., 12., 4);
        let most = if all { cols } else { usize::MAX };
        let mut grid = div().px(px(6.)).flex().flex_wrap().gap(px(12.));
        for p in playlists.iter().take(most) {
            let art = this.playlist_face(p, TILE_ART.0, TILE_ART.1, false);
            grid = grid.child(tile(format!("s-pl-{}", p.id).into(), art, Page::Playlist { id: p.id, name: p.name.clone() }, None, count(p.items, "song"), tw, cx));
        }
        // (the services' after them, two rows in all among the other kinds)
        let room = if all { (2 * cols).saturating_sub(playlists.len().min(most)) } else { usize::MAX };
        for (i, f) in away_lists.iter().take(room).enumerate() {
            let art = this.url_cover(f.cover_url.as_deref(), TILE_ART.0, TILE_ART.1);
            let sub = [place_name(&f.place), &f.subtitle].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            grid = grid.child(found_tile(i, art, f.clone(), sub, tw, cx));
        }
        col = col.child(section("Playlists", grid));
    } else if kind == Kind::Playlists {
        col = col.child(nothing("playlists"));
    }
    // one kind alone fills the page; among the rest each is a row
    let cw = if all { 168. } else { columns(this.page_w(22.), 172., 6., 99).1 };
    let away_albums: Vec<Found> = lists("album").into_iter().filter(|f| !albums.iter().any(|a| same((&a.name, &a.artist, 0), (&f.title, &f.subtitle, 0)))).collect();
    if on(Kind::Albums) && !(albums.is_empty() && away_albums.is_empty()) {
        let mut cards: Vec<_> = albums.iter().enumerate().map(|(i, a)| album_card(this, "s-album", i, a, cw, cx)).collect();
        for (i, f) in away_albums.into_iter().enumerate() {
            let art = this.url_cover(f.cover_url.as_deref(), cw - 12., 8.);
            cards.push(card(("f-album", i), art, f.title.clone(), f.subtitle.clone(), cw).on_click(cx.listener(move |this, _, _, cx| this.open_found(f.clone(), cx))).into_any_element());
        }
        col = col.child(if all { shelf(this, "s-albums", "Albums", None, cw, cards, cx) } else { section("Albums", div().flex().flex_wrap().gap(px(6.)).children(cards)) });
    } else if kind == Kind::Albums && !waiting {
        col = col.child(nothing("albums"));
    }
    let mut artists = artists;
    for f in lists("artist") {
        if !artists.iter().any(|a| plain(&a.name) == plain(&f.title)) {
            artists.push(ArtistSummary { name: f.title, cover_url: f.cover_url, ..Default::default() });
        }
    }
    if on(Kind::Artists) && !artists.is_empty() {
        let cards: Vec<_> = artists.iter().enumerate().map(|(i, a)| artist_card(this, "s-artist", i, a, cw, cx)).collect();
        col = col.child(if all { shelf(this, "s-artists", "Artists", None, cw, cards, cx) } else { section("Artists", div().flex().flex_wrap().gap(px(6.)).children(cards)) });
    } else if kind == Kind::Artists && !waiting {
        col = col.child(nothing("artists"));
    }
    if kind != Kind::Here && !this.found.notes.is_empty() {
        let said = this.found.notes.iter().map(|(p, n)| format!("{}: {n}", place_name(p))).collect::<Vec<_>>().join(" · ");
        col = col.child(dim(said, 11.).px(px(6.)));
    }
    div().id("search-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}

/// A playlist found on a service, as the library's own tiles: a click opens it.
fn found_tile(i: usize, art: AnyElement, f: Found, sub: String, w: f32, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    div()
        .id(("f-list", i))
        .flex_none()
        .w(px(w))
        .h(px(56.))
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(6.))
        .pr(px(10.))
        .rounded(px(10.))
        .bg(rgba(pal().hover))
        .hover(|d| d.bg(rgba(pal().pressed)))
        .cursor_pointer()
        .child(art)
        .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(f.title.clone())).child(dim(sub, 11.).truncate()))
        .on_click(cx.listener(move |this, _, _, cx| this.open_found(f.clone(), cx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_artist_the_library_lacks_is_found_by_their_songs() {
        let so = |by: &str| Record { artist: by.into(), ..cover_record(1) };
        let a = artist_by_songs("radio head", &[so("Santi"), so("Radiohead"), so("Radiohead, Björk")]).unwrap();
        assert_eq!((a.name.as_str(), a.tracks), ("Radiohead", 0));
        assert!(artist_by_songs("radiohead", &[so("Santi"), so("Radiohead")]).is_none(), "one song says nothing");
        assert!(artist_by_songs("", &[so(""), so("")]).is_none());
    }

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
    fn one_list_of_songs_and_nothing_twice() {
        let so = |id: i64, t: &str, by: &str, secs: u32| Record { title: t.into(), artist: by.into(), seconds: secs, ..cover_record(id) };
        let here = [so(1, "Awake", "Tycho", 283), so(2, "Awakening", "Someone", 200), so(3, "Wake", "Other", 100)];
        let away = [so(-2000, "Awake", "Tycho", 284), so(-2001, "Awake (Live)", "Tycho", 300), so(-2002, "AWAKE", "Tycho", 420)];
        let ids = |v: Vec<Record>| v.iter().map(|r| r.id).collect::<Vec<_>>();
        // before the services have answered, and after: what is there stays where it is
        assert_eq!(ids(merged(&here, &[], "awake", None, false)), [1, 2]);
        assert_eq!(ids(merged(&here, &away, "awake", None, true)), [1, 2, -2001, -2002, 3]);
        assert_eq!(ids(merged(&here, &away, "awake", Some(1), true)), [1, -2001, -2002, 3]);
        assert_eq!(ids(merged(&here, &away, "tycho awake", None, true)), [1, -2001, -2002, 2, 3]);
    }

    #[test]
    fn a_service_that_answers_later_goes_after() {
        let f = |place: &str, id: &str, t: &str| Found { kind: "song".into(), place: place.into(), id: id.into(), title: t.into(), subtitle: "A".into(), ..Default::default() };
        let mut s = SearchState { left: 3, asked_at: Some(Instant::now()), ..Default::default() };
        s.came("soundcloud", vec![f("soundcloud", "1", "One")]);
        assert!(s.away.is_empty() && !s.settled(), "waits for YouTube Music");
        s.came("ytmusic", vec![f("ytmusic", "a", "Two"), f("ytmusic", "b", "one")]);
        assert_eq!(s.away.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["a", "b"], "the same song once");
        s.came("youtube", vec![f("youtube", "c", "Three")]);
        assert_eq!(s.away.len(), 3);
        assert!(s.settled());
    }

    #[test]
    fn playlists_by_name_the_best_fit_first() {
        let pl = |n: &str| serde_json::from_value::<PlaylistSummary>(serde_json::json!({ "id": 1, "name": n })).unwrap();
        let got = named(&[pl("Hard techno"), pl("Pop"), pl("Techno"), pl("technoid")], "techno");
        assert_eq!(got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Techno", "technoid", "Hard techno"]);
    }
}
