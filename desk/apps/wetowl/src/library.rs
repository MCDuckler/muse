//! The music player's library, as the Android app has it: the albums and the artists, an
//! album's and an artist's page. What the house says (Home's and Discover's lists too) is
//! fetched off the window's thread and kept here; a page asks for what it lacks.
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb, uniform_list};
use lumen_ui::controls::{placeholder, symbol};
use lumen_ui::{list, theme::*};
use wo_deskcore::listens::Source;
use wo_deskcore::{Audio, Loudness, Record, Snapshot, Tags};
use wo_house::{AlbumSummary, Among, ArtistSummary, House, Lyrics};

use crate::made::Made;
use crate::music::{cover, mmss};
use crate::{Page, WetOwl, lock};

/// Something asked of the house.
#[derive(Clone, Debug, Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Busy,
    Ok(T),
    Err(String),
}

impl<T> Load<T> {
    pub fn idle(&self) -> bool {
        matches!(self, Load::Idle)
    }
    pub fn ok(&self) -> Option<&T> {
        match self {
            Load::Ok(t) => Some(t),
            _ => None,
        }
    }
}

/// A list the house pages (the albums, the artists), in an order, narrowed by a filter.
pub struct Paged<T> {
    /// Those read in that show (the house's one-song albums, say, may be left out).
    pub items: Vec<T>,
    /// How many the house has, and how many of those were read.
    total: Option<i64>,
    read: i64,
    pub busy: bool,
    pub error: Option<String>,
    pub sort: &'static str,
    /// The filter asked of the house.
    q: String,
    /// Counts the starts over: an answer to what was asked before one is let go.
    turn: u64,
}

impl<T> Paged<T> {
    fn new(sort: &'static str) -> Self {
        Paged { items: vec![], total: None, read: 0, busy: false, error: None, sort, q: String::new(), turn: 0 }
    }

    fn done(&self) -> bool {
        self.total.is_some_and(|t| self.read >= t)
    }

    fn more(&self) -> bool {
        !self.busy && self.error.is_none() && !self.done()
    }

    /// Read again from the top (another order, filter, choice).
    fn restart(&mut self) {
        *self = Paged { sort: self.sort, q: std::mem::take(&mut self.q), turn: self.turn + 1, ..Paged::new(self.sort) };
    }

    /// The house's next page, of which those `show` says show.
    fn take(&mut self, turn: u64, r: Result<wo_house::Listing<T>, String>, show: impl Fn(&T) -> bool) {
        if turn != self.turn {
            return;
        }
        self.busy = false;
        match r {
            Ok(l) => {
                self.read += l.items.len() as i64;
                self.total = Some(if l.items.is_empty() { self.read } else { l.total.unwrap_or(self.read) });
                self.items.extend(l.items.into_iter().filter(show));
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// "312 albums": known once all were read, or when none are left out.
    fn said(&self, one: &str, all: bool) -> String {
        match self.total {
            Some(t) if all => count(t, one),
            Some(_) if self.done() => count(self.items.len() as i64, one),
            _ => String::new(),
        }
    }

    /// Why nothing shows.
    fn nothing(&self, what: &str) -> String {
        match &self.error {
            Some(e) => e.clone(),
            None if !self.done() => format!("Loading {what}…"),
            None if !self.q.is_empty() => format!("No {what} match “{}”", self.q),
            None => format!("No {what} here yet"),
        }
    }
}

/// What the Library's albums and artists leave out, kept in the prefs.
#[derive(Clone, Copy, Default)]
pub struct Shown {
    /// The albums of one song too.
    pub singles: bool,
    /// Only what is downloaded to this computer.
    pub albums_kept: bool,
    pub artists_kept: bool,
    /// Only the artists with an album of their own.
    pub with_albums: bool,
    /// Only the albums saved on a linked service; only the artists followed.
    pub saved: bool,
    pub following: bool,
    /// The albums as a list, the artists as a grid (not the other way round).
    pub albums_list: bool,
    pub artists_grid: bool,
}

pub struct Lib {
    /// The house's picks of the moment, and the lists it made overnight (this week's finds,
    /// the mixes, ListenBrainz's).
    pub home: Load<Rc<Vec<Rc<Made>>>>,
    pub made: Load<Rc<Vec<Rc<Made>>>>,
    /// The made lists kept as playlists this run: the list's slug, the playlist.
    pub made_kept: HashMap<String, i64>,
    /// When what was played lately and what came in were last asked, and the made lists.
    asked_at: [Option<Instant>; 2],
    /// The listening diary, for the settings.
    pub diary: Load<wo_house::Diary>,
    pub diary_field: Option<gpui::Entity<lumen_ui::input::TextInput>>,
    pub recent: Load<Vec<Record>>,
    /// The albums that came in last (for Home).
    pub new_albums: Load<Vec<AlbumSummary>>,
    /// The hearts: the records' ids, and the playlist that keeps them.
    pub favs: HashSet<i64>,
    pub fav_list: Option<i64>,
    pub favs_asked: bool,
    pub albums: Paged<AlbumSummary>,
    pub artists: Paged<ArtistSummary>,
    pub shown: Shown,
    /// The downloads as the downloaded albums and artists were last made of.
    kept_mark: [(usize, usize, Option<String>); 2],
    /// The album's or the artist's records open (by the page), as asked.
    pub detail: HashMap<String, Load<Vec<Record>>>,
    /// An artist's page beyond their songs (by name), as asked.
    pub artist_more: HashMap<String, Load<wo_house::ArtistDetail>>,
    /// Songs of yours that would sit well in a playlist (by its id), as asked.
    pub suggested: HashMap<i64, Load<Vec<Record>>>,
    pub lyrics: HashMap<i64, Load<Lyrics>>,
}

const ALBUM_SORTS: [(&str, &str); 4] = [("added", "Recently Added"), ("name", "Name"), ("artist", "Artist"), ("year", "Year")];
const ARTIST_SORTS: [(&str, &str); 3] = [("tracks", "Most Songs"), ("name", "Name"), ("added", "Recently Added")];

impl Lib {
    /// As it was left: the orders and what shows.
    pub fn saved() -> Lib {
        let sort = |key: &str, of: &[(&'static str, &'static str)]| {
            let w = crate::prefs::word(key);
            of.iter().find(|s| Some(s.0) == w.as_deref()).unwrap_or(&of[0]).0
        };
        let on = |key: &str| crate::prefs::value(key).and_then(|v| v.as_bool()).unwrap_or(false);
        Lib {
            home: Load::Idle,
            made: Load::Idle,
            made_kept: HashMap::new(),
            asked_at: [None; 2],
            diary: Load::Idle,
            diary_field: None,
            recent: Load::Idle,
            new_albums: Load::Idle,
            favs: HashSet::new(),
            fav_list: None,
            favs_asked: false,
            albums: Paged::new(sort("albums_sort", &ALBUM_SORTS)),
            artists: Paged::new(sort("artists_sort", &ARTIST_SORTS)),
            shown: Shown {
                singles: on("albums_singles"),
                albums_kept: on("albums_kept"),
                artists_kept: on("artists_kept"),
                with_albums: on("artists_with_albums"),
                saved: on("albums_saved"),
                following: on("artists_following"),
                albums_list: crate::prefs::word("albums_view").as_deref() == Some("list"),
                artists_grid: crate::prefs::word("artists_view").as_deref() == Some("grid"),
            },
            kept_mark: Default::default(),
            detail: HashMap::new(),
            artist_more: HashMap::new(),
            suggested: HashMap::new(),
            lyrics: HashMap::new(),
        }
    }
}

/// The albums of the songs downloaded, the last downloaded first.
fn kept_albums(kept: &[Record]) -> Vec<AlbumSummary> {
    let mut out: Vec<AlbumSummary> = vec![];
    for r in kept.iter().filter(|r| !r.tags.album.is_empty()) {
        let artist = r.artist.split(", ").next().unwrap_or_default();
        match out.iter_mut().find(|a| a.name == r.tags.album && a.artist == artist) {
            Some(a) => a.tracks += 1,
            None => out.push(AlbumSummary { name: r.tags.album.clone(), artist: artist.into(), tracks: 1, cover_track_id: Some(r.id), ..Default::default() }),
        }
    }
    out
}

/// The artists of the songs downloaded, the last downloaded first.
fn kept_artists(kept: &[Record]) -> Vec<ArtistSummary> {
    let mut out: Vec<(ArtistSummary, HashSet<&str>)> = vec![];
    for r in kept {
        for name in r.artist.split(", ").filter(|n| !n.is_empty()) {
            let k = match out.iter().position(|(a, _)| a.name == name) {
                Some(k) => k,
                None => {
                    out.push((ArtistSummary { name: name.into(), cover_track_id: Some(r.id), ..Default::default() }, HashSet::new()));
                    out.len() - 1
                }
            };
            out[k].0.tracks += 1;
            if !r.tags.album.is_empty() {
                out[k].1.insert(&r.tags.album);
            }
        }
    }
    out.into_iter().map(|(a, albums)| ArtistSummary { albums: albums.len() as i64, ..a }).collect()
}

/// A record standing for a cover the house keeps (by the record whose cover it is).
pub fn cover_record(id: i64) -> Record {
    Record { id, title: String::new(), artist: String::new(), bpm: 0.0, key: String::new(), seconds: 0, audio: Audio::House { id }, cover: true, cover_rgb: None, loudness: Loudness::default(), tags: Tags::default() }
}

impl WetOwl {
    /// `f` asked of the house on a thread of its own; `put` takes its answer on the window's.
    pub fn ask_house<T: Send + 'static>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(House) -> Result<T, wo_house::Error> + Send + 'static, put: impl FnOnce(&mut WetOwl, Result<T, String>) + 'static) -> bool {
        let Some(house) = lock(&self.desk).house_client() else { return false };
        let task = cx.background_executor().spawn(async move { f(house).map_err(|e| e.to_string()) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                put(this, r);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// As [`ask_house`], with the window's context for the answer (to ask again, to wait).
    pub fn ask_house_cx<T: Send + 'static>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(House) -> Result<T, wo_house::Error> + Send + 'static, put: impl FnOnce(&mut WetOwl, Result<T, String>, &mut Context<WetOwl>) + 'static) -> bool {
        let Some(house) = lock(&self.desk).house_client() else { return false };
        let task = cx.background_executor().spawn(async move { f(house).map_err(|e| e.to_string()) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                put(this, r, cx);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// The hearts, asked once (and after each change).
    pub fn want_favs(&mut self, cx: &mut Context<Self>) {
        if self.lib.favs_asked {
            return;
        }
        self.lib.favs_asked = self.ask_house(cx, |h| h.favourites(), |this, r| {
            if let Ok((list, ids)) = r {
                this.lib.fav_list = Some(list);
                this.lib.favs = ids.into_iter().collect();
            }
        });
    }

    /// A heart on `id` or off it (at once here; the house told on a thread).
    pub fn toggle_fav(&mut self, id: i64, cx: &mut Context<Self>) {
        let on = !self.lib.favs.contains(&id);
        if on {
            self.lib.favs.insert(id);
        } else {
            self.lib.favs.remove(&id);
        }
        self.ask_house(cx, move |h| h.set_favourite(id, Some(on)), move |this, r| match r {
            Ok((now, there)) if (now || there) != on => {
                if now || there {
                    this.lib.favs.insert(id);
                } else {
                    this.lib.favs.remove(&id);
                }
                if there {
                    this.toast("Still liked on Spotify: Services can let hearts go there too".to_string());
                }
            }
            Err(e) => {
                this.toast(format!("The heart was not kept: {e}"));
                if on {
                    this.lib.favs.remove(&id);
                } else {
                    this.lib.favs.insert(id);
                }
            }
            _ => {}
        });
        cx.notify();
    }

    /// What Home and Discover show, asked of the house: the picks and the made lists (again
    /// after three hours), what was played lately and the albums that came in (again a minute
    /// on). What is shown stays until the new answer is here.
    pub(crate) fn want_home(&mut self, cx: &mut Context<Self>) {
        let due = |at: Option<Instant>, secs: u64| at.is_none_or(|t| t.elapsed() >= Duration::from_secs(secs));
        fn put<T>(to: &mut Load<T>, r: Result<T, String>) {
            match r {
                Ok(t) => *to = Load::Ok(t),
                Err(e) if to.ok().is_none() => *to = Load::Err(e),
                Err(_) => {}
            }
        }
        if due(self.lib.asked_at[0], 60) && self.ask_house(cx, |h| h.history(), |this, r| put(&mut this.lib.recent, r.map(|t| t.iter().map(Record::from_house).collect()))) {
            self.lib.asked_at[0] = Some(Instant::now());
            self.ask_house(cx, |h| h.albums("", "added", 0, 120, Among::Here), |this, r| put(&mut this.lib.new_albums, r.map(|l| newest(l.items, 14))));
        }
        if due(self.lib.asked_at[1], 3 * 3600) && self.ask_house(cx, |h| h.home(), |this, r| put(&mut this.lib.home, r.map(|l| Rc::new(l.iter().map(|s| Rc::new(Made::of_section(s))).collect())))) {
            self.lib.asked_at[1] = Some(Instant::now());
            self.ask_house(cx, |h| h.made_lists(), |this, r| put(&mut this.lib.made, r.map(|l| Rc::new(l.iter().map(|m| Rc::new(Made::of_list(m))).collect()))));
        }
    }

    /// Recently Played asked again at once (its history cleared).
    pub fn recent_stale(&mut self) {
        self.lib.recent = Load::Idle;
        self.lib.asked_at[0] = None;
    }

    /// The albums' next page. (The downloaded ones are at hand: all at once.)
    pub(crate) fn more_albums(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.lib.albums;
        if !p.more() {
            return;
        }
        let (off, sort, q, turn) = (p.read, p.sort, p.q.clone(), p.turn);
        if self.lib.shown.albums_kept {
            let mut all = kept_albums(&kept_records());
            all.retain(|a| a.name.to_lowercase().contains(&q) || a.artist.to_lowercase().contains(&q));
            match sort {
                "name" => all.sort_by_key(|a| a.name.to_lowercase()),
                "artist" => all.sort_by_key(|a| (a.artist.to_lowercase(), a.name.to_lowercase())),
                _ => {}
            }
            return p.take(turn, Ok(wo_house::Listing { total: Some(all.len() as i64), items: all }), |_| true);
        }
        // (looked for by name, a single is an answer too)
        let singles = self.lib.shown.singles || !q.is_empty();
        let which = if self.lib.shown.saved { Among::Theirs } else { Among::All };
        if self.ask_house(cx, move |h| h.albums(&q, sort, off, 240, which), move |this, r| this.lib.albums.take(turn, r, |a| singles || a.tracks > 1 || a.saved_on.is_some())) {
            self.lib.albums.busy = true;
        }
    }

    fn more_artists(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.lib.artists;
        if !p.more() {
            return;
        }
        let (off, sort, q, turn) = (p.read, p.sort, p.q.clone(), p.turn);
        let only = self.lib.shown.with_albums;
        if self.lib.shown.artists_kept {
            let mut all = kept_artists(&kept_records());
            all.retain(|a| a.name.to_lowercase().contains(&q));
            match sort {
                "name" => all.sort_by_key(|a| a.name.to_lowercase()),
                "tracks" => all.sort_by_key(|a| -a.tracks),
                _ => {}
            }
            return p.take(turn, Ok(wo_house::Listing { total: Some(all.len() as i64), items: all }), |a| !only || a.albums > 0);
        }
        let which = if self.lib.shown.following { Among::Theirs } else { Among::All };
        if self.ask_house(cx, move |h| h.artists(&q, sort, off, 300, which), move |this, r| this.lib.artists.take(turn, r, |a| !only || a.albums > 0 || a.following)) {
            self.lib.artists.busy = true;
        }
    }

    /// The records of an album or an artist page, asked once.
    pub(crate) fn want_detail(&mut self, page: &Page, cx: &mut Context<Self>) -> Load<Vec<Record>> {
        // (not its title: an artist and an album, or two albums, can share a name)
        let key = format!("{page:?}");
        if let Some(l) = self.lib.detail.get(&key) {
            return l.clone();
        }
        let k2 = key.clone();
        let put = move |this: &mut WetOwl, r: Result<Vec<wo_house::Track>, String>| {
            this.lib.detail.insert(k2, r.map(|t| t.iter().map(Record::from_house).collect()).map_or_else(Load::Err, Load::Ok));
        };
        let asked = match page.clone() {
            Page::Album { name, artist } => self.ask_house(cx, move |h| h.album_tracks(&name, (!artist.is_empty()).then_some(artist.as_str())), put),
            Page::Artist { name } => self.ask_house(cx, move |h| h.artist_tracks(&name), put),
            _ => false,
        };
        let l = if asked { Load::Busy } else { Load::Err("Not signed in to the house".into()) };
        self.lib.detail.insert(key, l.clone());
        l
    }

    /// Songs of an artist's found on YouTube Music, asked once: what their page has beside
    /// (or without) the library's.
    fn want_found_by(&mut self, name: &str, cx: &mut Context<Self>) -> Vec<Record> {
        let key = format!("found by {name}");
        if let Some(l) = self.lib.detail.get(&key) {
            let d = lock(&self.desk);
            return l.ok().map(|l| l.iter().map(|r| d.as_known(r)).collect()).unwrap_or_default();
        }
        let (n, k) = (name.to_owned(), key.clone());
        let asked = self.ask_house(cx, move |h| h.everything(&n, "song", "ytmusic"), {
            let n = crate::search::plain(name);
            move |this: &mut WetOwl, r: Result<(Vec<wo_house::Found>, Vec<(String, String)>), String>| {
                let theirs = |r: &Record| r.artist.split(", ").any(|a| crate::search::plain(a) == n);
                let got = r.map(|(l, _)| l.iter().filter(|f| f.plays()).map(Record::from_found).filter(theirs).collect());
                this.lib.detail.insert(k, got.map_or_else(Load::Err, Load::Ok));
            }
        });
        self.lib.detail.insert(key, if asked { Load::Busy } else { Load::Idle });
        vec![]
    }

    /// The lyrics of record `id`, asked once.
    pub fn want_lyrics(&mut self, id: i64, cx: &mut Context<Self>) -> Load<Lyrics> {
        if let Some(l) = self.lib.lyrics.get(&id) {
            return l.clone();
        }
        let asked = self.ask_house(cx, move |h| h.lyrics(id), move |this, r| {
            this.lib.lyrics.insert(id, r.map_or_else(Load::Err, Load::Ok));
        });
        let l = if asked { Load::Busy } else { Load::Idle };
        self.lib.lyrics.insert(id, l.clone());
        l
    }

    /// Plays `recs` in order from `i`, named `name` (Up Next says it).
    pub fn play_records(&mut self, name: String, recs: Vec<Record>, i: usize, shuffle: bool, cx: &mut Context<Self>) {
        self.play_now(name, recs, i, shuffle);
        cx.notify();
    }

    /// As [`play_records`], for an answer from the house (its caller redraws).
    pub fn play_now(&mut self, name: String, recs: Vec<Record>, i: usize, shuffle: bool) {
        let source = self.page_source();
        self.play_from_source(name, recs, i, shuffle, source);
    }

    /// What put a list on, by the page it was started from: what the house's listens say.
    pub fn page_source(&self) -> Source {
        use crate::Page;
        let none = None::<String>;
        match &self.page {
            Page::Home => Source::new("home", none),
            Page::Made { slug, .. } => self.made(slug).map_or_else(|| Source::new("made_list", Some(slug)), |m| m.source()),
            Page::Songs => Source::new("library", none),
            Page::Playlist { id, .. } => Source::new("playlist", Some(id)),
            Page::Search(_) | Page::SearchSongs(_) => Source::new("search", none),
            Page::Smart { id, .. } => Source::new("smart", Some(id)),
            Page::Found { key, .. } => Source::new("elsewhere", Some(key)),
            Page::Album { name, artist } => Source::new("album", Some(format!("{artist} — {name}"))),
            Page::Albums => Source::new("album", none),
            Page::Artist { name } => Source::new("artist", Some(name)),
            Page::Artists => Source::new("artist", none),
            Page::Recent => Source::new("recent", none),
            Page::Downloads => Source::new("downloads", none),
            Page::Jam => Source::new("jam", none),
            _ => Source::new("player", none),
        }
    }

    /// As [`play_now`], named by what put it on.
    pub fn play_from_source(&mut self, name: String, recs: Vec<Record>, i: usize, shuffle: bool, source: Source) {
        // (a record that cannot play is skipped: `i` counts the playable)
        let i = recs.iter().take(i).filter(|r| r.playable()).count();
        let recs: Vec<Record> = recs.into_iter().filter(Record::playable).collect();
        if recs.is_empty() {
            return self.toast(format!("Nothing in “{name}” can be played"));
        }
        let mut d = lock(&self.desk);
        d.list_set_shuffle(shuffle);
        let start = if shuffle { (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos()) as usize) % recs.len() } else { i.min(recs.len() - 1) };
        d.play_list(name, recs.clone(), start);
        d.set_list_source(source);
        drop(d);
        // started on a list's own page: that list is one played lately
        let page = self.page.clone();
        self.remember(&page, &recs);
    }
}

// ---- pieces ------------------------------------------------------------------------------

/// "1 song", "2 songs".
pub fn count(n: i64, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

pub(crate) fn h1(t: impl Into<SharedString>) -> Div {
    div().text_size(px(26.)).font_weight(FontWeight::BOLD).child(t.into())
}

pub(crate) fn h2(t: impl Into<SharedString>) -> Div {
    div().text_size(px(19.)).font_weight(FontWeight::BOLD).child(t.into())
}

pub(crate) fn dim(t: impl Into<SharedString>, size: f32) -> Div {
    div().text_size(px(size)).text_color(rgb(pal().text_dim)).child(t.into())
}

/// A card: its cover, two lines under it; under the pointer the cover lifts (a shadow).
pub(crate) fn card(id: impl Into<gpui::ElementId>, art: AnyElement, title: String, sub: String, w: f32) -> Stateful<Div> {
    div()
        .id(id)
        .group("card")
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(6.))
        .cursor_pointer()
        .child(div().mb(px(6.)).rounded(px(10.)).overflow_hidden().shadow_sm().group_hover("card", |s| s.shadow_lg()).child(art))
        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title))
        .child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(sub))
}

/// Of the albums that came in last, those that are records rather than one song off one;
/// filled up with the rest when there are few.
fn newest(all: Vec<AlbumSummary>, most: usize) -> Vec<AlbumSummary> {
    let (mut out, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|a| a.tracks > 1);
    if out.len() < 6 {
        out.extend(rest);
    }
    out.truncate(most);
    out
}

/// An album as a card.
pub(crate) fn album_card(this: &mut WetOwl, id: &str, i: usize, a: &AlbumSummary, w: f32, cx: &mut Context<WetOwl>) -> AnyElement {
    let art = match (a.cover_track_id, a.cover_url.as_deref()) {
        (None, Some(u)) => this.url_cover(Some(u), w - 12., 8.),
        (id, _) => this.id_cover(id, w - 12., 8.),
    };
    let sub = match a.year {
        Some(y) => format!("{} · {y}", a.artist),
        None => a.artist.clone(),
    };
    // saved elsewhere, none of it here: nothing to play or to do with it but open it
    if a.tracks == 0 {
        let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
        return card(SharedString::from(format!("{id}-{i}")), art, a.name.clone(), sub, w).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))).into_any_element();
    }
    let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
    crate::places::place_card(format!("{id}-{i}").into(), art, page, a.cover_track_id, sub, w, false, cx)
}

/// "12 songs", "Following" of one with none here.
fn artist_word(a: &ArtistSummary) -> String {
    match a.tracks {
        0 => "Following".into(),
        n => count(n, "song"),
    }
}

/// An artist as a card, round.
pub(crate) fn artist_card(this: &mut WetOwl, id: &str, i: usize, a: &ArtistSummary, w: f32, cx: &mut Context<WetOwl>) -> AnyElement {
    let side = w - 12.;
    let art = match (a.cover_track_id, a.cover_url.as_deref()) {
        (None, Some(u)) => this.url_cover(Some(u), side, side / 2.),
        (id, _) => this.id_cover(id, side, side / 2.),
    };
    crate::places::place_card(format!("{id}-{i}").into(), art, Page::Artist { name: a.name.clone() }, a.cover_track_id, artist_word(a), w, true, cx)
}

/// A row of cards `w` wide each that scrolls sideways, under its title.
pub(crate) fn shelf(this: &mut WetOwl, id: &str, title: &str, hint: Option<String>, w: f32, cards: Vec<AnyElement>, cx: &mut Context<WetOwl>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().flex().items_center().gap(px(4.)).px(px(6.)).child(h2(title.to_owned())).children(hint.map(|h| dim(h, 12.).ml(px(8.)))))
        .child(strip(this, id, 0., w, cards, cx))
}

/// Cards `w` wide side by side (`pad` to the row's edges), more of them than fit: scrolled
/// sideways, by an arrow at either end too while the pointer is over them.
pub(crate) fn strip(this: &mut WetOwl, id: &str, pad: f32, w: f32, cards: Vec<AnyElement>, cx: &mut Context<WetOwl>) -> AnyElement {
    const GAP: f32 = 6.;
    let scroll = this.strip_scroll(id);
    let seen = match scroll.bounds().size.width.as_f32() {
        0. => this.page_w(0.),
        w => w,
    };
    let whole = 2. * pad + cards.len() as f32 * (w + GAP) - GAP;
    let over = whole - seen;
    let at = -scroll.offset().x.as_f32();
    let arrow = |left: bool, cx: &mut Context<WetOwl>| {
        let scroll = scroll.clone();
        // as many whole cards on as are seen
        let by = ((seen / (w + GAP)).floor() - 1.).max(1.) * (w + GAP);
        let to = if left { (at - by).max(0.) } else { (at + by).min(over) };
        div()
            .absolute()
            .top(px(6. + (w - 12.) / 2. - 17.))
            .map(|d| if left { d.left(px(8.)) } else { d.right(px(8.)) })
            .invisible()
            .group_hover("strip", |s| s.visible())
            .child(
                // (solid: it lies over the covers)
                div()
                    .id(SharedString::from(format!("{id}-{}", if left { "back" } else { "on" })))
                    .size(px(34.))
                    .rounded_full()
                    .bg(rgb(pal().popover_bg))
                    .border_1()
                    .border_color(gpui::rgba(pal().hairline))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(symbol(if left { "go-previous" } else { "go-next" }, 14., pal().text))
                    // (the card under it opens on a click: not on this one)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    scroll.set_offset(gpui::point(px(-to), px(0.)));
                    cx.notify();
                })),
            )
    };
    div()
        .relative()
        .group("strip")
        .child(
            div()
                .id(SharedString::from(id.to_owned()))
                .flex()
                .overflow_x_scroll()
                // (the wheel over it still scrolls the page)
                .restrict_scroll_to_axis()
                .track_scroll(&scroll)
                // (as wide as all its cards: else nothing is there to scroll to)
                .child(div().w(px(whole)).flex_none().flex().gap(px(GAP)).px(px(pad)).children(cards)),
        )
        .when(at > 2., |d| d.child(arrow(true, cx)))
        .when(over - at > 2., |d| d.child(arrow(false, cx)))
        .into_any_element()
}

/// A page with nothing on it: a symbol, what is (not) here, how it fills, and one button
/// that does something about it.
pub(crate) fn empty_state(sym: &str, title: &str, hint: &str, action: Option<Stateful<Div>>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .px(px(40.))
        .child(symbol(sym, 44., pal().text_dim))
        .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title.to_owned()))
        .child(div().max_w(px(420.)).text_center().text_size(px(13.)).text_color(rgb(pal().text_dim)).child(hint.to_owned()))
        .children(action.map(|a| div().mt(px(8.)).child(a)))
        .into_any_element()
}

/// A glass pill (Lumen control glass, clipped to the page it scrolls in).
pub fn pill(id: impl Into<SharedString>) -> Stateful<Div> {
    lumen_ui::controls::capsule(id).h(px(28.)).flex_none().cursor_pointer()
}

/// A page's action button: Play is the prominent one (accent glass), the rest plain glass.
pub(crate) fn big_button(id: &'static str, sym: &str, label: &str, primary: bool) -> Stateful<Div> {
    if primary { lumen_ui::controls::button_prominent(id, Some(sym), label.to_owned()) } else { lumen_ui::controls::button(id, Some(sym), label.to_owned()) }
}

impl WetOwl {
    pub(crate) fn rec_cover(&mut self, rec: &Record, side: f32, radius: f32) -> AnyElement {
        let path = self.covers.get(&mut lock(&self.desk), rec);
        cover(path, rec, side, radius)
    }

    pub(crate) fn id_cover(&mut self, id: Option<i64>, side: f32, radius: f32) -> AnyElement {
        match id {
            Some(id) => {
                let r = cover_record(id);
                self.rec_cover(&r, side, radius)
            }
            None => cover(None, &cover_record(0), side, radius),
        }
    }
}

// ---- Albums, Artists ---------------------------------------------------------------------

const TILE: f32 = 172.;

/// The songs downloaded to this computer, the last first.
fn kept_records() -> Vec<Record> {
    wo_house::offline::index().iter().map(Record::from_house).collect()
}

/// `n` cards in as many columns as fit, read in as they scroll by.
fn card_grid(this: &mut WetOwl, id: &'static str, n: usize, more: fn(&mut WetOwl, &mut Context<WetOwl>), make: fn(&mut WetOwl, usize, f32, &mut Context<WetOwl>) -> Option<AnyElement>, cx: &mut Context<WetOwl>) -> AnyElement {
    let (cols, tile) = crate::places::columns(this.page_w(22.), TILE, 12., 99);
    let rows = n.div_ceil(cols);
    uniform_list(
        id,
        rows,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, _, cx| {
            if range.end + 4 >= rows {
                more(this, cx);
            }
            let mut out = vec![];
            for r in range {
                let mut row = div().flex().gap(px(12.)).px(px(22.)).pb(px(14.));
                for i in r * cols..((r + 1) * cols).min(n) {
                    row = row.children(make(this, i, tile, cx));
                }
                out.push(row.into_any_element());
            }
            out
        }),
    )
    .track_scroll(&this.nav.grid)
    .flex_1()
    .into_any_element()
}

/// One row of a list of albums or artists: what it opens, its cover, a word by its name, and
/// what is said at its end.
struct Line {
    page: Page,
    cover: Option<i64>,
    /// Its picture elsewhere, with no cover here.
    url: Option<String>,
    by: String,
    end: String,
}

/// `n` rows, read in as they scroll by.
fn line_list(this: &mut WetOwl, id: &'static str, n: usize, more: fn(&mut WetOwl, &mut Context<WetOwl>), line: fn(&WetOwl, usize) -> Option<Line>, cx: &mut Context<WetOwl>) -> AnyElement {
    uniform_list(
        id,
        n,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, window, cx| {
            if range.end + 40 >= n {
                more(this, cx);
            }
            let g = list::glide(window, id, None);
            let active = window.is_window_active();
            let mut out = vec![];
            for i in range {
                let Some(l) = line(this, i) else { continue };
                let round = matches!(l.page, Page::Artist { .. });
                let r = if round { 16. } else { 5. };
                let art = match (l.cover, l.url.as_deref()) {
                    (None, Some(u)) => this.url_cover(Some(u), 32., r),
                    (id, _) => this.id_cover(id, 32., r),
                };
                let to = l.page.clone();
                out.push(
                    list::glide_row(&g, i, false, active, false)
                        .group("line")
                        .h(px(44.))
                        .px(px(10.))
                        .gap(px(12.))
                        .cursor_pointer()
                        .child(art)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_baseline()
                                .gap(px(8.))
                                .child(div().min_w_0().truncate().text_size(px(14.)).child(l.page.title()))
                                .when(!l.by.is_empty(), |d| d.child(dim(l.by.clone(), 12.).flex_none().max_w(px(260.)).truncate())),
                        )
                        .child(crate::places::hover_play(format!("{id}-{i}-play").into(), "line", 26., l.page.clone(), cx))
                        .child(dim(l.end, 12.).flex_none())
                        .on_mouse_down(gpui::MouseButton::Right, crate::places::menu_on(l.page, l.cover, cx))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
                        .into_any_element(),
                );
            }
            out
        }),
    )
    .track_scroll(&this.nav.grid)
    .flex_1()
    .px(px(18.))
    .into_any_element()
}

pub fn albums(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    // (typed in a moment ago: asked of the house now)
    if this.lib.albums.q != this.filter_q.trim() && this.filter_rested() {
        this.lib.albums.q = this.filter_q.trim().to_owned();
        this.lib.albums.restart();
        this.nav.grid = Default::default();
    }
    // (a song came in, or went)
    if this.lib.shown.albums_kept {
        let mark = this.dl.mark();
        if this.lib.kept_mark[0] != mark {
            this.lib.kept_mark[0] = mark;
            this.lib.albums.restart();
        }
    }
    if this.lib.albums.items.is_empty() {
        this.more_albums(cx);
    }
    let show = this.lib.shown;
    let view = if this.album_flow.on { 2 } else { usize::from(show.albums_list) };
    let me = cx.entity();
    let said = this.lib.albums.said("album", show.singles || show.albums_kept) + if show.albums_kept { " · downloaded" } else { "" };
    let field = this.filter_field(cx);
    let bar = crate::mylib::bar(this, said, window, cx)
        .child(field)
        .child(sort_button("albums", &ALBUM_SORTS, this.lib.albums.sort, vec![("singles", "Show One-Song Albums", show.singles), ("saved", "Saved on a Service Only", show.saved), ("kept", "Downloaded Only", show.albums_kept)]))
        .child(
            lumen_ui::controls::segmented("albums-view", &["view-grid", "view-list", "media-optical"], view, move |i, _, cx| {
                me.update(cx, |this, cx| {
                    this.album_flow.on = i == 2;
                    this.lib.shown.albums_list = i == 1;
                    this.nav.grid = Default::default();
                    crate::prefs::set_word("albums_view", ["grid", "list", "flow"][i.min(2)]);
                    cx.notify();
                });
            }, window)
            .flex_none()
            .tooltip(lumen_ui::controls::tip("Grid · List · Cover Flow")),
        );
    let n = this.lib.albums.items.len();
    let body = if n == 0 {
        placeholder(if show.albums_kept && this.lib.albums.q.is_empty() { "Nothing is downloaded to this computer yet".into() } else { this.lib.albums.nothing("albums") }).into_any_element()
    } else if view == 2 {
        crate::album_flow::view(this, window, cx)
    } else if view == 1 {
        line_list(this, "albums-list", n, WetOwl::more_albums, |this, i| {
            let a = this.lib.albums.items.get(i)?;
            let songs = if a.tracks > 0 { count(a.tracks, "song") } else { "Saved, not here yet".into() };
            let end = match a.year {
                Some(y) => format!("{y} · {songs}"),
                None => songs,
            };
            Some(Line { page: Page::Album { name: a.name.clone(), artist: a.artist.clone() }, cover: a.cover_track_id, url: a.cover_url.clone(), by: a.artist.clone(), end })
        }, cx)
    } else {
        card_grid(this, "albums-grid", n, WetOwl::more_albums, |this, i, w, cx| {
            let a = this.lib.albums.items.get(i).cloned()?;
            Some(album_card(this, "album", i, &a, w, cx))
        }, cx)
    };
    div().size_full().flex().flex_col().child(bar).child(body).into_any_element()
}

pub fn artists(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if this.lib.artists.q != this.filter_q.trim() && this.filter_rested() {
        this.lib.artists.q = this.filter_q.trim().to_owned();
        this.lib.artists.restart();
        this.nav.grid = Default::default();
    }
    // (a song came in, or went)
    if this.lib.shown.artists_kept {
        let mark = this.dl.mark();
        if this.lib.kept_mark[1] != mark {
            this.lib.kept_mark[1] = mark;
            this.lib.artists.restart();
        }
    }
    if this.lib.artists.items.is_empty() {
        this.more_artists(cx);
    }
    let show = this.lib.shown;
    let me = cx.entity();
    let said = this.lib.artists.said("artist", !show.with_albums) + if show.artists_kept { " · downloaded" } else { "" };
    let field = this.filter_field(cx);
    let bar = crate::mylib::bar(this, said, window, cx)
        .child(field)
        .child(sort_button("artists", &ARTIST_SORTS, this.lib.artists.sort, vec![("with-albums", "With Albums Only", show.with_albums), ("following", "Following Only", show.following), ("kept", "Downloaded Only", show.artists_kept)]))
        .child(
            lumen_ui::controls::segmented("artists-view", &["view-grid", "view-list"], usize::from(!show.artists_grid), move |i, _, cx| {
                me.update(cx, |this, cx| {
                    this.lib.shown.artists_grid = i == 0;
                    this.nav.grid = Default::default();
                    crate::prefs::set_word("artists_view", if i == 0 { "grid" } else { "list" });
                    cx.notify();
                });
            }, window)
            .flex_none()
            .tooltip(lumen_ui::controls::tip("Grid · List")),
        );
    let n = this.lib.artists.items.len();
    let body = if n == 0 {
        placeholder(if show.artists_kept && this.lib.artists.q.is_empty() { "Nothing is downloaded to this computer yet".into() } else { this.lib.artists.nothing("artists") }).into_any_element()
    } else if show.artists_grid {
        card_grid(this, "artists-grid", n, WetOwl::more_artists, |this, i, w, cx| {
            let a = this.lib.artists.items.get(i).cloned()?;
            Some(artist_card(this, "artist", i, &a, w, cx))
        }, cx)
    } else {
        line_list(this, "artists-list", n, WetOwl::more_artists, |this, i| {
            let a = this.lib.artists.items.get(i)?;
            let end = format!("{}{}", artist_word(a), if a.albums > 0 { format!(" · {}", count(a.albums, "album")) } else { String::new() });
            Some(Line { page: Page::Artist { name: a.name.clone() }, cover: a.cover_track_id, url: a.cover_url.clone(), by: String::new(), end })
        }, cx)
    };
    div().size_full().flex().flex_col().child(bar).child(body).into_any_element()
}

/// The "Sort by" pop-up of one of the Library's tabs: the order now, the others in its menu,
/// and under them what else it leaves out or lets in (`opts`: key, words, on).
pub(crate) fn sort_button(what: &'static str, sorts: &[(&'static str, &'static str)], now: &'static str, opts: Vec<(&'static str, &'static str, bool)>) -> Stateful<Div> {
    let label = sorts.iter().find(|s| s.0 == now).map_or("Name", |s| s.1);
    let items: Vec<(&'static str, &'static str)> = sorts.to_vec();
    lumen_ui::controls::popup_button(SharedString::from(format!("{what}-sort")), label.to_owned()).flex_none().tooltip(lumen_ui::controls::tip("Sort, and what shows")).on_click(move |e, window, cx| {
        use lumen_ui::menu::Item;
        let mut list: Vec<Item> = items.iter().map(|&(key, label)| Item::new(label, SortPick { what, key }).checked(key == now)).collect();
        if !opts.is_empty() {
            list.push(Item::Separator);
            list.extend(opts.iter().map(|&(key, label, on)| Item::new(label, SortPick { what, key }).checked(on)));
        }
        lumen_ui::menu::open(window, e.position(), list, cx);
    })
}

/// A sort picked for the albums or the artists.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SortPick {
    pub what: &'static str,
    pub key: &'static str,
}

impl Lib {
    /// What is saved and followed on the services changed: read anew, unless `page` shows it.
    pub fn services_changed(&mut self, page: &Page) {
        if *page != Page::Albums {
            self.albums.restart();
        }
        if *page != Page::Artists {
            self.artists.restart();
        }
    }

    /// An album listed for being saved on a service, none of its songs here: its picture.
    pub fn only_saved(&self, name: &str, artist: &str) -> Option<Option<String>> {
        self.albums.items.iter().find(|a| a.tracks == 0 && a.name == name && a.artist == artist).map(|a| a.cover_url.clone())
    }
}

impl WetOwl {
    /// The albums in the order `key`, from the top.
    pub fn sort_albums(&mut self, key: &'static str) {
        if self.lib.albums.sort != key {
            self.lib.albums.sort = key;
            self.lib.albums.restart();
            self.nav.grid = Default::default();
            crate::prefs::set_word("albums_sort", key);
        }
    }

    pub fn on_sort_pick(&mut self, a: &SortPick, _: &mut Window, cx: &mut Context<Self>) {
        let turn = |on: &mut bool, key: &str| {
            *on = !*on;
            crate::prefs::set_value(key, serde_json::json!(*on));
        };
        let show = &mut self.lib.shown;
        match (a.what, a.key) {
            ("albums", "singles" | "kept" | "saved") => {
                match a.key {
                    "kept" => turn(&mut show.albums_kept, "albums_kept"),
                    "saved" => turn(&mut show.saved, "albums_saved"),
                    _ => turn(&mut show.singles, "albums_singles"),
                }
                // (what is downloaded is read off this computer, which knows of no service)
                if show.albums_kept && show.saved {
                    if a.key == "kept" { turn(&mut show.saved, "albums_saved") } else { turn(&mut show.albums_kept, "albums_kept") }
                }
                self.lib.albums.restart();
            }
            ("artists", "with-albums" | "kept" | "following") => {
                match a.key {
                    "kept" => turn(&mut show.artists_kept, "artists_kept"),
                    "following" => turn(&mut show.following, "artists_following"),
                    _ => turn(&mut show.with_albums, "artists_with_albums"),
                }
                if show.artists_kept && show.following {
                    if a.key == "kept" { turn(&mut show.following, "artists_following") } else { turn(&mut show.artists_kept, "artists_kept") }
                }
                self.lib.artists.restart();
            }
            ("albums", key) => self.sort_albums(key),
            ("artists", key) if self.lib.artists.sort != key => {
                self.lib.artists.sort = key;
                self.lib.artists.restart();
                crate::prefs::set_word("artists_sort", key);
            }
            // (picked again: every source shows)
            ("playlists", key) if key.starts_with("from:") => {
                let now = crate::prefs::word("playlists_from");
                crate::prefs::set_word("playlists_from", if now.as_deref() == Some(key) { "" } else { key });
            }
            ("playlists", key) => crate::prefs::set_word("playlists_sort", key),
            _ => return,
        }
        self.nav.grid = Default::default();
        cx.notify();
    }
}

// ---- an album's, an artist's page; Recently Played ---------------------------------------

pub fn detail(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_favs(cx);
    let page = this.page.clone();
    let found = this.found.open.clone().map(|o| o.0).filter(|_| matches!(page, Page::Found { .. }));
    let recs = match if found.is_some() { this.found_records() } else { this.want_detail(&page, cx) } {
        Load::Ok(r) => r,
        Load::Err(e) => return placeholder(e),
        // (found elsewhere: its cover and name are here already, its songs come)
        _ if found.is_some() => vec![],
        _ => return placeholder("Loading…"),
    };
    // an artist's songs: the library's, and after them those found
    let own = recs.len();
    let mut recs = recs;
    if let Page::Artist { name } = &page {
        for r in this.want_found_by(name, cx) {
            let new = |x: &Record| x.id != r.id && !crate::search::same((&x.title, &x.artist, x.seconds as i64), (&r.title, &r.artist, r.seconds as i64));
            if recs.iter().all(new) {
                recs.push(r);
            }
        }
    }
    let title = page.title();
    let (kind, sub) = match &page {
        Page::Album { artist, .. } => {
            let secs: u32 = recs.iter().map(|r| r.seconds).sum();
            ("ALBUM", format!("{artist} · {} · {} min", count(recs.len() as i64, "song"), secs / 60))
        }
        Page::Artist { .. } if own == 0 => ("ARTIST", "Not in your library yet".to_owned()),
        Page::Artist { .. } => {
            let mut albums: Vec<&str> = recs[..own].iter().map(|r| r.tags.album.as_str()).filter(|a| !a.is_empty()).collect();
            albums.sort_unstable();
            albums.dedup();
            ("ARTIST", format!("{} · {}", count(own as i64, "song"), count(albums.len() as i64, "album")))
        }
        Page::Found { .. } if found.is_some() => {
            let f = found.as_ref().unwrap();
            let by = this.found.by().unwrap_or_else(|| f.subtitle.clone());
            let of = if recs.is_empty() { String::new() } else { format!(" · {} · {} min", count(recs.len() as i64, "song"), recs.iter().map(|r| r.seconds).sum::<u32>() / 60) };
            (if f.kind == "album" { "ALBUM" } else { "PLAYLIST" }, format!("{by}{of}"))
        }
        _ => ("", count(recs.len() as i64, "song")),
    };
    let first_cover = recs.iter().find(|r| r.cover).cloned();
    let round = matches!(page, Page::Artist { .. });
    // an artist: their photo (as the world lists them), else a cover of theirs
    let photo = match &page {
        Page::Artist { name } => match this.lib.artist_more.get(name) {
            Some(Load::Ok(d)) => d.artist.image.clone().and_then(|u| this.covers.url(&lock(&this.desk), &u)),
            _ => None,
        },
        _ => None,
    };
    let found_art = found.as_ref().filter(|f| f.cover_url.is_some()).map(|f| this.url_cover(f.cover_url.as_deref(), 220., 12.));
    let art = match (&first_cover, photo) {
        _ if found_art.is_some() => found_art.unwrap(),
        (_, Some(p)) => gpui::img(p).size(px(220.)).rounded(px(110.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
        (Some(r), None) => this.rec_cover(r, 220., if round { 110. } else { 12. }),
        (None, None) => cover(None, &cover_record(0), 220., if round { 110. } else { 12. }),
    };
    let art = div().flex_none().rounded(px(if round { 110. } else { 12. })).shadow_lg().child(art);
    let (n1, r1, n2, r2) = (title.clone(), recs.clone(), title.clone(), recs.clone());
    let station = match &page {
        Page::Album { name, artist } => Some(("album", None, Some(name.clone()), Some(artist.clone()))),
        Page::Artist { name } => Some(("artist", None, None, Some(name.clone()))),
        _ => None,
    };
    let follow = match &page {
        Page::Artist { name } => {
            let name = name.clone();
            this.follow_of(&name, cx).map(|f| {
                // (followed only over there: shown, and followed here too when pressed)
                let there = f.as_ref().filter(|f| !f.here).map(|_| "Followed on a linked service. Follow here too for new releases");
                let word = if f.as_ref().is_some_and(|f| f.here) || there.is_some() { "Following" } else { "Follow" };
                big_button("d-follow", if word == "Follow" { "list-add" } else { "object-select" }, word, false)
                    .when_some(there, |d, t| d.tooltip(lumen_ui::controls::tip(t)))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_follow(name.clone(), f.clone(), cx)))
            })
        }
        _ => None,
    };
    let head = div()
        .flex()
        .items_end()
        .gap(px(26.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(22.))
        .child(art)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .min_w_0()
                .child(dim(kind, 11.).font_weight(FontWeight::BOLD))
                .child(h1(title.clone()).line_clamp(2))
                .child(dim(sub, 13.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .pt(px(10.))
                        .child(big_button("d-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_records(n1.clone(), r1.clone(), 0, false, cx))))
                        .child(big_button("d-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| this.play_records(n2.clone(), r2.clone(), 0, true, cx))))
                        .when_some(station, |d, (kind, track, album, artist)| {
                            d.child(big_button("d-station", "radio", "Station", false).on_click(cx.listener(move |this, _, _, cx| this.start_station(kind, track, album.clone(), artist.clone(), cx))))
                        })
                        .children(follow)
                        .when_some(found.clone(), |d, f| d.child(big_button("d-take", "list-add", "Add to Playlists", false).on_click(cx.listener(move |this, _, _, cx| this.take_found(f.clone(), cx)))))
                        .when(found.is_none(), |d| d.child({
                            let r3 = recs.clone();
                            big_button("d-download", "folder-download", "Download", false).on_click(cx.listener(move |this, _, _, cx| {
                                this.download(&r3);
                                cx.notify();
                            }))
                        })),
                ),
        );
    let more = match &page {
        Page::Artist { name } => artist_more(this, name, cx),
        _ => None,
    };
    let rows = track_rows(this, snap, "detail", &title, &recs, !matches!(page, Page::Album { .. }) && found.as_ref().is_none_or(|f| f.kind != "album"), window, cx);
    let your_songs = (more.is_some() && !recs.is_empty()).then(|| div().px(px(28.)).pb(px(6.)).child(h2(if own == recs.len() { "Your Songs" } else { "Songs" })));
    div()
        .id("detail")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&this.nav.scroll)
        .pt(px(crate::TOP))
        .child(head)
        .children(more)
        .children(your_songs)
        .child(div().px(px(16.)).pb(px(20.)).child(rows))
        .into_any_element()
}

/// An artist's page past its head: how you (and the others here) play them, who they turn
/// up with, and their records as the world lists them, each with how much is here.
fn artist_more(this: &mut WetOwl, name: &str, cx: &mut Context<WetOwl>) -> Option<Div> {
    if !this.lib.artist_more.contains_key(name) {
        let (n1, n2) = (name.to_owned(), name.to_owned());
        let asked = this.ask_house(cx, move |h| h.artist_detail(&n1), move |this, r| {
            this.lib.artist_more.insert(n2, r.map_or_else(Load::Err, Load::Ok));
        });
        this.lib.artist_more.insert(name.to_owned(), if asked { Load::Busy } else { Load::Idle });
    }
    let Some(Load::Ok(d)) = this.lib.artist_more.get(name).cloned() else { return None };
    let y = &d.yours;
    let mut col = div().flex().flex_col().gap(px(18.)).px(px(28.)).pb(px(22.));
    // you, and the others here
    let mut you = div().flex().flex_wrap().items_center().gap(px(8.));
    let said = match (y.plays, &y.last_played) {
        (0, _) => "You have not played them yet".to_string(),
        (n, Some(t)) => format!("You played them {} · last {}", count(n, "time"), crate::people::ago(t)),
        (n, None) => format!("You played them {}", count(n, "time")),
    };
    you = you.child(dim(said, 13.));
    if let Some(f) = d.artist.fans.filter(|f| *f > 0) {
        you = you.child(dim(format!("· {f} fans on Deezer"), 13.));
    }
    col = col.child(you);
    if !y.house.is_empty() || !y.with.is_empty() {
        let mut chips = div().flex().flex_wrap().items_center().gap(px(6.));
        if !y.house.is_empty() {
            chips = chips.child(dim("Also here:", 12.));
            for (i, o) in y.house.iter().enumerate() {
                let (id, nm) = (o.id, o.name.clone());
                chips = chips.child(
                    pill(SharedString::from(format!("am-house-{i}")))
                        .px(px(10.))
                        .child(div().text_size(px(12.)).child(format!("{} · {}", o.name, count(o.plays, "play"))))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Person { id, name: nm.clone() }, cx))),
                );
            }
        }
        if !y.with.is_empty() {
            chips = chips.child(dim(if y.house.is_empty() { "Often with:" } else { "  Often with:" }, 12.));
            for (i, b) in y.with.iter().take(8).enumerate() {
                let nm = b.name.clone();
                chips = chips.child(
                    pill(SharedString::from(format!("am-with-{i}")))
                        .px(px(10.))
                        .child(div().text_size(px(12.)).child(b.name.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Artist { name: nm.clone() }, cx))),
                );
            }
        }
        col = col.child(chips);
    }
    // their records
    if !d.albums.is_empty() {
        let mut cards = vec![];
        let artist = d.artist.name.clone();
        for (i, a) in d.albums.iter().take(40).enumerate() {
            let path = a.cover.as_deref().and_then(|u| this.covers.url(&lock(&this.desk), u));
            let art = match path {
                Some(p) => gpui::img(p).size(px(150.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
                None => cover(None, &cover_record(i as i64 + 1), 150., 0.),
            };
            let year = a.release_date.as_deref().and_then(|d| d.get(..4)).unwrap_or("");
            let kind = match a.record_type.as_deref() {
                Some("ep") => "EP",
                Some("single") => "Single",
                Some("compile") => "Compilation",
                _ => "Album",
            };
            let here = match (a.have, a.tracks) {
                (0, _) => String::new(),
                (h, Some(t)) if h >= t => " · all here".into(),
                (h, Some(t)) => format!(" · {h} of {t} here"),
                (h, None) => format!(" · {h} here"),
            };
            let sub = [year, kind].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ") + &here;
            let (t, ar, have, art_url) = (a.title.clone(), artist.clone(), a.have > 0, a.cover.clone());
            let c = card(("am-rec", i), art, a.title.clone(), sub, 162.)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // kept: its album page; else the album as a service has it
                    if have {
                        this.set_page(Page::Album { name: t.clone(), artist: ar.clone() }, cx);
                    } else {
                        this.open_album_named(&t, &ar, art_url.clone(), cx);
                    }
                }));
            cards.push(c.into_any_element());
        }
        let hint = count(d.albums.len() as i64, "record");
        col = col.child(shelf(this, "am-records", "Discography", Some(hint), 162., cards, cx));
    } else if let Some(why) = &d.artist.unavailable {
        col = col.child(dim(format!("Their records could not be looked up: {why}"), 12.));
    }
    Some(col)
}

/// A list of records (an album's, an artist's, the played): number or the speaker, title
/// (and artist), album, heart, time; a click selects, a double click plays from there, a
/// right click its menu.
pub fn track_rows(this: &mut WetOwl, snap: &Snapshot, key: &'static str, name: &str, recs: &[Record], artists: bool, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    track_rows_why(this, snap, key, name, recs, artists, &[], this.page_w(28.), window, cx)
}

/// [`track_rows`] in `room` px (too few: no album), with why each is there in the album's
/// place, when `whys` says so for any.
#[allow(clippy::too_many_arguments)]
pub fn track_rows_why(this: &mut WetOwl, snap: &Snapshot, key: &'static str, name: &str, recs: &[Record], artists: bool, whys: &[String], room: f32, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let says = whys.iter().any(|w| !w.is_empty());
    let playing = snap.player.as_ref().or(snap.booth_view.as_ref()).map(|p| p.record.id);
    let active = window.is_window_active();
    let sel = this.lib_sel.filter(|(k, _)| *k == key).map(|(_, i)| i);
    // (drawn in one go: the glide steps here)
    let g = list::glide(window, key, sel);
    // (among songs of elsewhere each says whether it is in the library, and a search has the
    // room for it before they come; a list of the library's own does not)
    let mixed = matches!(this.page, Page::Search(_) | Page::SearchSongs(_)) || recs.iter().any(|r| !r.tags.place.is_empty());
    let mut col = div().flex().flex_col();
    for (i, r) in recs.iter().enumerate() {
        // songs of many records: each its own cover
        let art = artists.then(|| this.rec_cover(r, 20., 3.));
        let selected = sel == Some(i);
        let now = playing == Some(r.id);
        let fav = this.lib.favs.contains(&r.id);
        let (all, nm, rf, rh, r2) = (recs.to_vec(), name.to_owned(), r.clone(), r.clone(), r.clone());
        col = col.child(
            list::glide_row(&g, i, selected, active, i % 2 == 1)
                .px(px(10.))
                .gap(px(6.))
                .when(!r.playable(), |d| d.opacity(0.5))
                .child(div().w(px(30.)).flex().justify_center().text_size(px(11.)).text_color(rgb(if selected { pal().text } else { pal().text_dim })).child(if now { symbol("audio-volume-high", 13., if selected { pal().text } else { pal().accent }) } else { div().child(format!("{}", i + 1)).into_any_element() }))
                .children(art)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(8.))
                        .child(div().min_w_0().truncate().when(now && !selected, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .when(artists, |d| d.child(div().flex_none().max_w(px(260.)).truncate().text_color(rgb(if selected { pal().text } else { pal().text_dim })).child(r.artist.clone()))),
                )
                .when(room > 620., |d| d.child(list::cell(220., selected).child(if says { whys.get(i).cloned().unwrap_or_default() } else { r.tags.album.clone() })))
                .child(
                    div()
                        .id(("heart", i))
                        .w(px(26.))
                        .flex()
                        .justify_center()
                        .child(heart(fav, 13.))
                        .when(!fav, |d| d.opacity(0.35).hover(|d| d.opacity(1.)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.housed(&rf, cx, |this, r, cx| this.toggle_fav(r.id, cx));
                        })),
                )
                .when(mixed, |d| d.child(kept_mark(i, r, selected, cx)))
                .child(list::cell(56., selected).flex().justify_end().child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.lib_sel = Some((key, i));
                    this.record_menu(r2.clone(), None, e.position, window, cx)
                }))
                // (on a layer of its own: the row's hover is the glide's)
                .child(div().id(("rest", i)).absolute().inset_0().on_hover(cx.listener(move |this, on: &bool, _, cx| this.rest_on(&rh, *on, cx))))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.lib_sel = Some((key, i));
                    if e.click_count() >= 2 {
                        // out of a search: that song, and a station from it (Autoplay), not
                        // the other answers one after the other
                        if matches!(this.page, Page::Search(_)) && lock(&this.desk).autoplay() {
                            this.play_records(all[i].title.clone(), vec![all[i].clone()], 0, false, cx);
                        } else {
                            this.play_records(nm.clone(), all.clone(), i, false, cx);
                        }
                    }
                    cx.notify();
                })),
        );
    }
    col
}

/// Whether a song is in the library: ✓, or + to put it there.
fn kept_mark(i: usize, r: &Record, selected: bool, cx: &mut Context<WetOwl>) -> AnyElement {
    let at = div().id(("kept", i)).flex_none().size(px(22.)).rounded_full().flex().items_center().justify_center();
    if !r.tags.outside {
        return at.opacity(0.55).tooltip(lumen_ui::controls::tip("In your library")).child(symbol("object-select", 11., if selected { pal().text } else { pal().text_dim })).into_any_element();
    }
    let rec = r.clone();
    let from = crate::search::place_name(&r.tags.place);
    at.hover(|d| d.bg(gpui::rgba(pal().pressed)))
        .tooltip(lumen_ui::controls::tip(if from.is_empty() { "Add to Library".to_owned() } else { format!("Add to Library · from {from}") }))
        .child(symbol("list-add", 11., if selected { pal().text } else { pal().accent }))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.keep(&rec, cx);
        }))
        .into_any_element()
}

impl WetOwl {
    /// A station from a record, an album or an artist: the house makes it, it plays.
    pub fn start_station(&mut self, kind: &'static str, track: Option<i64>, album: Option<String>, artist: Option<String>, cx: &mut Context<Self>) {
        self.toast("Starting a station…");
        self.ask_house(cx, move |h| h.station(kind, track, album.as_deref(), artist.as_deref()), |this, r| match r {
            Ok(p) => {
                let recs: Vec<Record> = p.items.iter().map(Record::from_house).collect();
                let source = match &p.station {
                    Some(s) => Source::new("station", Some(s.id)),
                    None => Source::new("station", None::<String>),
                };
                this.play_from_source(p.name.clone(), recs, 0, false, source);
            }
            Err(e) => this.toast(format!("No station: {e}")),
        });
    }
}

/// A heart: full and red when it is a favourite, an outline otherwise (a glyph: drawn the
/// same without an icon theme, as on Windows).
pub fn heart(on: bool, size: f32) -> Div {
    div().text_size(px(size)).line_height(px(size + 2.)).text_color(rgb(if on { 0xE5484D } else { pal().text_dim })).child(if on { "♥" } else { "♡" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_albums_leave_single_songs_out_while_there_are_enough() {
        let al = |n: &str, tracks: i64| AlbumSummary { name: n.into(), tracks, ..Default::default() };
        let many: Vec<_> = (0..10).flat_map(|i| [al(&format!("s{i}"), 1), al(&format!("a{i}"), 9)]).collect();
        let got = newest(many, 8);
        assert_eq!(got.len(), 8);
        assert!(got.iter().all(|a| a.tracks > 1));
        assert_eq!(got[0].name, "a0");
        // few: the records first, then the single songs
        let got = newest(vec![al("s", 1), al("a", 5), al("t", 1)], 8);
        assert_eq!(got.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a", "s", "t"]);
    }

    #[test]
    fn the_downloaded_songs_make_albums_and_artists() {
        let rec = |id: i64, artist: &str, album: &str| Record { artist: artist.into(), tags: Tags { album: album.into(), ..Tags::default() }, ..cover_record(id) };
        let kept = [rec(4, "B", "X"), rec(3, "C", ""), rec(2, "A", "X"), rec(1, "A, B", "X")];
        let al = kept_albums(&kept);
        assert_eq!(al.iter().map(|a| (a.name.as_str(), a.artist.as_str(), a.tracks)).collect::<Vec<_>>(), [("X", "B", 1), ("X", "A", 2)]);
        let ar = kept_artists(&kept);
        assert_eq!(ar.iter().map(|a| (a.name.as_str(), a.tracks, a.albums)).collect::<Vec<_>>(), [("B", 2, 1), ("C", 1, 0), ("A", 2, 1)]);
    }

    #[test]
    fn a_paged_list_lets_old_answers_go_and_knows_its_end() {
        let page = |items: Vec<i64>, total| Ok(wo_house::Listing { items, total: Some(total) });
        let mut p = Paged::new("name");
        p.take(0, page(vec![1, 2, 3], 5), |n| *n != 2);
        assert_eq!((p.items.clone(), p.more(), p.said("album", false)), (vec![1, 3], true, String::new()));
        assert_eq!(p.said("album", true), "5 albums");
        p.q = "x".into();
        p.restart();
        assert_eq!((p.items.len(), p.q.as_str(), p.turn), (0, "x", 1));
        // an answer to the page before
        p.take(0, page(vec![4], 5), |_| true);
        assert!(p.items.is_empty() && p.more());
        p.take(1, page(vec![7, 2], 2), |n| *n != 2);
        assert_eq!((p.more(), p.said("album", false)), (false, "1 album".to_string()));
        // fewer than the house said: an empty page is the end
        let mut p = Paged::new("name");
        p.take(0, page(vec![], 9), |_: &i64| true);
        assert!(!p.more());
    }
}
