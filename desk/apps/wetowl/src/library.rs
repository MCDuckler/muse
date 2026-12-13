//! The music player's library, as the Android app has it: Listen Now (the house's picks for
//! this person, what was played lately, the playlists), the albums and the artists, an album's
//! and an artist's page, Recently Played. What the house says is fetched off the window's
//! thread and kept here; a page asks for what it lacks.
use std::collections::{HashMap, HashSet};

use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb, rgba, uniform_list};
use lumen_ui::controls::{placeholder, symbol};
use lumen_ui::{list, theme::*};
use wo_deskcore::listens::Source;
use wo_deskcore::{Audio, Loudness, Record, Snapshot, Tags};
use wo_house::{AlbumSummary, ArtistSummary, House, Lyrics, PickSection};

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

/// A list the house pages (the albums, the artists).
pub struct Paged<T> {
    pub items: Vec<T>,
    pub total: Option<i64>,
    pub busy: bool,
    pub error: Option<String>,
    pub sort: &'static str,
}

impl<T> Default for Paged<T> {
    fn default() -> Self {
        Paged { items: vec![], total: None, busy: false, error: None, sort: "name" }
    }
}

impl<T> Paged<T> {
    fn more(&self) -> bool {
        !self.busy && self.error.is_none() && self.total.is_none_or(|t| (self.items.len() as i64) < t)
    }
}

#[derive(Default)]
pub struct Lib {
    pub home: Load<Vec<PickSection>>,
    /// The lists the house made overnight (this week's finds, the mixes, ListenBrainz's).
    pub made: Load<Vec<wo_house::MadeList>>,
    /// The listening diary and the Spotify link, for the settings.
    pub diary: Load<wo_house::Diary>,
    pub spotify: Load<wo_house::SpotifyLink>,
    pub diary_field: Option<gpui::Entity<lumen_ui::input::TextInput>>,
    pub recent: Load<Vec<Record>>,
    /// The library's newest records (for Listen Now).
    pub added: Load<Vec<Record>>,
    /// The hearts: the records' ids, and the playlist that keeps them.
    pub favs: HashSet<i64>,
    pub fav_list: Option<i64>,
    favs_asked: bool,
    pub albums: Paged<AlbumSummary>,
    pub artists: Paged<ArtistSummary>,
    /// Only the artists with an album of their own.
    pub artists_with_albums: bool,
    /// The album's or the artist's records open (by the page's title), as asked.
    pub detail: HashMap<String, Load<Vec<Record>>>,
    /// An artist's page beyond their songs (by name), as asked.
    pub artist_more: HashMap<String, Load<wo_house::ArtistDetail>>,
    /// Songs of yours that would sit well in a playlist (by its id), as asked.
    pub suggested: HashMap<i64, Load<Vec<Record>>>,
    pub lyrics: HashMap<i64, Load<Lyrics>>,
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
            Ok(now) if now != on => {
                if now {
                    this.lib.favs.insert(id);
                } else {
                    this.lib.favs.remove(&id);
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

    fn want_home(&mut self, cx: &mut Context<Self>) {
        if self.lib.home.idle() && self.ask_house(cx, |h| h.home(), |this, r| this.lib.home = r.map_or_else(Load::Err, Load::Ok)) {
            self.lib.home = Load::Busy;
        }
        if self.lib.made.idle() && self.ask_house(cx, |h| h.made_lists(), |this, r| this.lib.made = r.map_or_else(Load::Err, Load::Ok)) {
            self.lib.made = Load::Busy;
        }
        if self.lib.added.idle() && self.ask_house(cx, |h| h.tracks("added", 0, 24), |this, r| this.lib.added = r.map(|p| p.items.iter().map(Record::from_house).collect()).map_or_else(Load::Err, Load::Ok)) {
            self.lib.added = Load::Busy;
        }
        if self.lib.recent.idle() && self.ask_house(cx, |h| h.history(), |this, r| this.lib.recent = r.map(|t| t.iter().map(Record::from_house).collect()).map_or_else(Load::Err, Load::Ok)) {
            self.lib.recent = Load::Busy;
        }
    }

    pub(crate) fn more_albums(&mut self, cx: &mut Context<Self>) {
        if !self.lib.albums.more() {
            return;
        }
        let (off, sort) = (self.lib.albums.items.len() as i64, self.lib.albums.sort);
        if self.ask_house(cx, move |h| h.albums("", sort, off, 240), |this, r| {
            let p = &mut this.lib.albums;
            p.busy = false;
            match r {
                Ok(l) => {
                    p.total = Some(l.total.unwrap_or((p.items.len() + l.items.len()) as i64));
                    if l.items.is_empty() {
                        p.total = Some(p.items.len() as i64);
                    }
                    p.items.extend(l.items);
                }
                Err(e) => p.error = Some(e),
            }
        }) {
            self.lib.albums.busy = true;
        }
    }

    fn more_artists(&mut self, cx: &mut Context<Self>) {
        if !self.lib.artists.more() {
            return;
        }
        let (off, sort) = (self.lib.artists.items.len() as i64, self.lib.artists.sort);
        if self.ask_house(cx, move |h| h.artists("", sort, off, 300), |this, r| {
            let p = &mut this.lib.artists;
            p.busy = false;
            match r {
                Ok(l) => {
                    p.total = Some(l.total.unwrap_or((p.items.len() + l.items.len()) as i64));
                    if l.items.is_empty() {
                        p.total = Some(p.items.len() as i64);
                    }
                    p.items.extend(l.items);
                }
                Err(e) => p.error = Some(e),
            }
        }) {
            self.lib.artists.busy = true;
        }
    }

    /// The records of an album or an artist page, asked once.
    pub(crate) fn want_detail(&mut self, page: &Page, cx: &mut Context<Self>) -> Load<Vec<Record>> {
        let key = page.title();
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
            Page::ListenNow => Source::new("home", none),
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
            return;
        }
        let mut d = lock(&self.desk);
        d.list_set_shuffle(shuffle);
        let start = if shuffle { (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos()) as usize) % recs.len() } else { i.min(recs.len() - 1) };
        d.play_list(name, recs, start);
        d.set_list_source(source);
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

/// A row of cards that scrolls sideways, under its title.
pub(crate) fn shelf(id: &str, title: &str, hint: Option<String>, cards: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().flex().items_center().gap(px(4.)).px(px(6.)).child(h2(title.to_owned())).child(symbol("go-next", 14., pal().text_dim)).children(hint.map(|h| dim(h, 12.).ml(px(8.)))))
        .child(div().id(SharedString::from(id.to_owned())).overflow_x_scroll().child(div().flex().gap(px(6.)).children(cards)))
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

// ---- Listen Now --------------------------------------------------------------------------

pub fn listen_now(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_home(cx);
    this.want_favs(cx);
    let mut col = div().flex().flex_col().gap(px(28.)).px(px(22.)).pt(px(10.)).pb(px(30.)).child(h1("Listen Now").text_size(px(28.)).px(px(6.)));
    // what plays: the way back to it
    if let Some(p) = snap.player.clone() {
        let art = this.rec_cover(&p.record, 120., 10.);
        let bg = p.record.cover_rgb.unwrap_or(pal().accent);
        col = col.child(
            div()
                .id("now-hero")
                .flex()
                .items_center()
                .gap(px(20.))
                .p(px(16.))
                .rounded(px(16.))
                .bg(rgba((bg << 8) | 0x2e))
                .cursor_pointer()
                .hover(|d| d.bg(rgba((bg << 8) | 0x44)))
                .child(art)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(dim(if p.playing { "NOW PLAYING" } else { "PAUSED" }, 11.).font_weight(FontWeight::BOLD))
                        .child(div().truncate().text_size(px(20.)).font_weight(FontWeight::BOLD).child(p.record.title.clone()))
                        .child(div().truncate().text_size(px(14.)).text_color(rgb(pal().text_dim)).child(p.record.artist.clone()))
                        .child(dim(format!("{} · {} of {}", p.name, p.at + 1, p.len), 12.))
                        .when(!p.upcoming.is_empty(), |d| {
                            let next: Vec<String> = p.upcoming.iter().take(3).map(|(_, r)| r.title.clone()).collect();
                            d.child(dim(format!("Next: {}", next.join(" · ")), 12.).truncate())
                        }),
                )
                .child(
                    lumen_ui::controls::round_button("now-hero-play", if p.playing { "media-playback-pause" } else { "media-playback-start" }, 40., 16.).on_click({
                        let desk = this.desk.clone();
                        move |_, _, cx| {
                            cx.stop_propagation();
                            lock(&desk).list_toggle_play();
                            cx.refresh_windows();
                        }
                    }),
                )
                .child(symbol("go-next", 18., pal().text_dim))
                .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::NowPlaying, cx))),
        );
    } else if crate::toolbar::booth_mixing(snap) {
        // the booth mixing: what the room hears, and the way to the decks
        let m = snap.decks.iter().position(|d| d.master).unwrap_or(0);
        let r = snap.decks[m].record.clone();
        let art = this.rec_cover(&r, 120., 10.);
        let bg = r.cover_rgb.unwrap_or(pal().accent);
        let what = if snap.auto { "The Auto DJ is mixing in the booth" } else { "Mixing by hand in the booth" };
        col = col.child(
            div()
                .id("now-hero")
                .flex()
                .items_center()
                .gap(px(20.))
                .p(px(16.))
                .rounded(px(16.))
                .bg(rgba((bg << 8) | 0x2e))
                .cursor_pointer()
                .hover(|d| d.bg(rgba((bg << 8) | 0x44)))
                .child(art)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(dim("NOW MIXING", 11.).font_weight(FontWeight::BOLD))
                        .child(div().truncate().text_size(px(20.)).font_weight(FontWeight::BOLD).child(r.title.clone()))
                        .child(div().truncate().text_size(px(14.)).text_color(rgb(pal().text_dim)).child(r.artist.clone()))
                        .child(dim(format!("{what} · deck {}", m + 1), 12.)),
                )
                .child(dim("Open the Booth", 13.))
                .child(symbol("go-next", 18., pal().text_dim))
                .on_click(cx.listener(|this, _, _, cx| this.set_posture(crate::Posture::Perform, cx))),
        );
    }
    // nothing on: the queue last played, to go on with
    if snap.player.is_none() && !crate::toolbar::booth_mixing(snap) {
        this.want_queues(cx);
        if let Some(q) = this.queue_ui.others.iter().find(|q| q.items > 0).cloned() {
            let id = q.id;
            col = col.child(
                div()
                    .id("continue-hero")
                    .flex()
                    .items_center()
                    .gap(px(18.))
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(rgba((pal().accent << 8) | 0x22))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba((pal().accent << 8) | 0x38)))
                    .child(lumen_ui::controls::round_button("continue-play", "media-playback-start", 48., 20.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(dim("CONTINUE LISTENING", 11.).font_weight(FontWeight::BOLD))
                            .child(div().truncate().text_size(px(20.)).font_weight(FontWeight::BOLD).child(q.name.clone()))
                            .child(dim(format!("{} · where you left it", count(q.items, "song")), 12.)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).take_queue(id);
                        this.set_page(Page::NowPlaying, cx);
                    })),
            );
        }
    }
    // the house's picks
    match this.lib.home.clone() {
        Load::Ok(sections) => {
            for (si, s) in sections.iter().enumerate() {
                let recs: Vec<Record> = s.items.iter().filter_map(|p| p.track.as_ref()).map(Record::from_house).collect();
                if recs.is_empty() {
                    continue;
                }
                let whys: Vec<String> = s.items.iter().filter(|p| p.track.is_some()).map(|p| p.why.clone()).collect();
                let mut cards = vec![];
                for (i, r) in recs.iter().enumerate() {
                    let art = this.rec_cover(r, 156., 8.);
                    let (name, all, section) = (s.name.clone(), recs.clone(), s.id.clone());
                    let why = whys.get(i).cloned().unwrap_or_default();
                    let r2 = r.clone();
                    cards.push(
                        card(SharedString::from(format!("pick-{si}-{i}")), art, r.title.clone(), r.artist.clone(), 168.)
                            .when(!why.is_empty(), |d| d.tooltip(lumen_ui::controls::tip(why)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play_from_source(name.clone(), all.clone(), i, false, Source::new("home", Some(&section)));
                                cx.notify();
                            }))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx)))
                            .into_any_element(),
                    );
                }
                col = col.child(shelf(&format!("shelf-{si}"), &s.name, (!s.blurb.is_empty()).then(|| s.blurb.clone()), cards));
            }
        }
        Load::Busy | Load::Idle => col = col.child(dim("The house is picking…", 13.)),
        Load::Err(e) => col = col.child(dim(format!("No picks: {e}"), 13.)),
    }
    // the lists the house made overnight: each a shelf, played as that list
    if let Load::Ok(made) = this.lib.made.clone() {
        for (li, l) in made.iter().enumerate() {
            let recs: Vec<Record> = l.tracks.iter().map(Record::from_house).collect();
            if recs.is_empty() {
                continue;
            }
            let mut cards = vec![];
            for (i, r) in recs.iter().take(24).enumerate() {
                let art = this.rec_cover(r, 156., 8.);
                let (name, all, slug, r2) = (l.name.clone(), recs.clone(), l.slug.clone(), r.clone());
                cards.push(
                    card(SharedString::from(format!("made-{li}-{i}")), art, r.title.clone(), r.artist.clone(), 168.)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.play_from_source(name.clone(), all.clone(), i, false, Source::new("made_list", Some(&slug)));
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx)))
                        .into_any_element(),
                );
            }
            col = col.child(shelf(&format!("made-{li}"), &l.name, (!l.blurb.is_empty()).then(|| l.blurb.clone()), cards));
        }
    }
    // new in the library
    if let Some(added) = this.lib.added.ok().cloned()
        && !added.is_empty()
    {
        let mut cards = vec![];
        for (i, r) in added.iter().take(24).enumerate() {
            let art = this.rec_cover(r, 156., 8.);
            let (all, r2) = (added.clone(), r.clone());
            cards.push(
                card(("added", i), art, r.title.clone(), r.artist.clone(), 168.)
                    .on_click(cx.listener(move |this, _, _, cx| this.play_records("Recently Added".into(), all.clone(), i, false, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx)))
                    .into_any_element(),
            );
        }
        col = col.child(shelf("shelf-added", "Recently Added", None, cards).child(
            div().px(px(6.)).flex().child(crate::library::pill("all-added").px(px(12.)).child(div().text_size(px(12.)).child("See all")).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).set_library_sort("added");
                crate::prefs::set_word("songs_sort", "added");
                this.set_page(Page::Songs, cx);
            }))),
        ));
    }
    // played lately
    if let Some(recent) = this.lib.recent.ok().cloned()
        && !recent.is_empty()
    {
        let mut cards = vec![];
        for (i, r) in recent.iter().take(24).enumerate() {
            let art = this.rec_cover(r, 156., 8.);
            let (all, r2) = (recent.clone(), r.clone());
            cards.push(
                card(("recent", i), art, r.title.clone(), r.artist.clone(), 168.)
                    .on_click(cx.listener(move |this, _, _, cx| this.play_records("Recently Played".into(), all.clone(), i, false, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx)))
                    .into_any_element(),
            );
        }
        col = col.child(shelf("shelf-recent", "Recently Played", None, cards).child(
            div().px(px(6.)).flex().child(crate::library::pill("all-recent").px(px(12.)).child(div().text_size(px(12.)).child("See all")).on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Recent, cx)))),
        ));
    }
    // the playlists
    let playlists = lock(&this.desk).library().playlists.clone();
    if !playlists.is_empty() {
        let faces: Vec<Option<std::path::PathBuf>> = {
            let d = lock(&this.desk);
            playlists.iter().map(|p| p.cover_large().and_then(|u| this.covers.url(&d, &u))).collect()
        };
        let cards = playlists
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if let Some(path) = faces.get(i).cloned().flatten() {
                    let art = gpui::img(path).size(px(156.)).object_fit(gpui::ObjectFit::Cover).into_any_element();
                    let page = Page::Playlist { id: p.id, name: p.name.clone() };
                    return card(("pl-card", i), art, p.name.clone(), count(p.items as i64, "song"), 168.).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))).into_any_element();
                }
                let hue = [0xE5484D, 0x3E63DD, 0x30A46C, 0xF76B15, 0x8E4EC6, 0x12A594][p.id.unsigned_abs() as usize % 6];
                let art = div()
                    .size(px(156.))
                    .bg(gpui::linear_gradient(155., gpui::linear_color_stop(rgb(hue), 0.), gpui::linear_color_stop(rgb(dark(hue)), 1.)))
                    .flex()
                    .items_end()
                    .p(px(10.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(rgb(0xffffff)).line_clamp(3).child(p.name.clone()))
                    .into_any_element();
                let page = Page::Playlist { id: p.id, name: p.name.clone() };
                card(("pl-card", i), art, p.name.clone(), count(p.items as i64, "song"), 168.).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))).into_any_element()
            })
            .collect();
        col = col.child(shelf("shelf-playlists", "Your Playlists", None, cards));
    }
    div().id("listen-now").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(col).into_any_element()
}

// ---- Albums, Artists ---------------------------------------------------------------------

const TILE: f32 = 172.;

pub fn albums(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if this.lib.albums.items.is_empty() {
        this.more_albums(cx);
    }
    let sorts = [("name", "Name"), ("artist", "Artist"), ("added", "Recently Added"), ("year", "Year")];
    let flow_view = this.album_flow.on;
    let me = cx.entity();
    let bar = sort_bar("albums", "Albums", &sorts, this.lib.albums.sort, this.lib.albums.total.map(|t| format!("{t} albums")).unwrap_or_default())
        .child(div().w(px(14.)))

        .child(lumen_ui::controls::segmented_text("albums-view", &["Grid", "Cover Flow"], 86., usize::from(flow_view), move |i, _, cx| {
            me.update(cx, |this, cx| {
                this.album_flow.on = i == 1;
                crate::prefs::set_word("albums_view", if i == 1 { "flow" } else { "grid" });
                cx.notify();
            });
        }, window));
    if this.lib.albums.items.is_empty() {
        let p = &this.lib.albums;
        return div().size_full().flex().flex_col().child(bar).child(placeholder(p.error.clone().unwrap_or_else(|| "Loading albums…".into()))).into_any_element();
    }
    if flow_view {
        let flow = crate::album_flow::view(this, window, cx);
        return div().size_full().flex().flex_col().child(bar).child(flow).into_any_element();
    }
    // the tiles stretch to fill the row (the sidebar, the window's insets and the row's
    // padding taken off)
    let w = window.viewport_size().width.as_f32() - if this.sidebar_shown() { lumen_ui::theme::SIDEBAR_W } else { 0. } - 3. * lumen_ui::theme::INSET - 44.;
    let cols = (((w + 12.) / (TILE + 12.)) as usize).max(1);
    let tile = ((w - 12. * (cols as f32 - 1.)) / cols as f32).max(120.);
    let rows = this.lib.albums.items.len().div_ceil(cols);
    let grid = uniform_list(
        "albums-grid",
        rows,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, _, cx| {
            if range.end + 4 >= rows {
                this.more_albums(cx);
            }
            let mut out = vec![];
            for r in range {
                let mut row = div().flex().gap(px(12.)).px(px(22.)).pb(px(14.));
                for i in r * cols..((r + 1) * cols).min(this.lib.albums.items.len()) {
                    let a = this.lib.albums.items[i].clone();
                    let art = this.id_cover(a.cover_track_id, tile - 12., 8.);
                    let sub = match a.year {
                        Some(y) => format!("{} · {y}", a.artist),
                        None => a.artist.clone(),
                    };
                    let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
                    row = row.child(card(("album", i), art, a.name.clone(), sub, tile).on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx))));
                }
                out.push(row.into_any_element());
            }
            out
        }),
    )
    .flex_1();
    div().size_full().flex().flex_col().child(bar).child(grid).into_any_element()
}

pub fn artists(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if this.lib.artists.items.is_empty() {
        this.more_artists(cx);
    }
    let sorts = [("name", "Name"), ("tracks", "Most Songs"), ("added", "Recently Added")];
    let only = this.lib.artists_with_albums;
    let bar = sort_bar("artists", "Artists", &sorts, this.lib.artists.sort, this.lib.artists.total.map(|t| format!("{t} artists")).unwrap_or_default())
        .child(div().w(px(14.)))
        .child(dim("With albums only", 12.).pb(px(5.)))
        .child(div().pb(px(3.)).child(lumen_ui::controls::switch("artists-albums", only, window, {
            let me = cx.entity();
            move |on, _, cx| {
                me.update(cx, |this, cx| {
                    this.lib.artists_with_albums = on;
                    cx.notify();
                })
            }
        })));
    if this.lib.artists.items.is_empty() {
        let p = &this.lib.artists;
        return div().size_full().flex().flex_col().child(bar).child(placeholder(p.error.clone().unwrap_or_else(|| "Loading artists…".into()))).into_any_element();
    }
    let shown: std::rc::Rc<Vec<usize>> = std::rc::Rc::new(this.lib.artists.items.iter().enumerate().filter(|(_, a)| !only || a.albums > 0).map(|(i, _)| i).collect());
    let n = shown.len();
    let rows = uniform_list(
        "artists-list",
        n,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, window, cx| {
            if range.end + 40 >= n {
                this.more_artists(cx);
            }
            let g = list::glide(window, "artists", None);
            let active = window.is_window_active();
            let mut out = vec![];
            for i in range {
                let Some(a) = shown.get(i).and_then(|&k| this.lib.artists.items.get(k)).cloned() else { continue };
                let art = this.id_cover(a.cover_track_id, 32., 16.);
                let page = Page::Artist { name: a.name.clone() };
                let sub = format!("{}{}", count(a.tracks as i64, "song"), if a.albums > 0 { format!(" · {}", count(a.albums as i64, "album")) } else { String::new() });
                out.push(
                    list::glide_row(&g, i, false, active, false)
                        .h(px(44.))
                        .px(px(10.))
                        .gap(px(12.))
                        .cursor_pointer()
                        .child(art)
                        .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(a.name.clone()))
                        .child(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(sub))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx)))
                        .into_any_element(),
                );
            }
            out
        }),
    )
    .flex_1()
    .px(px(18.));
    div().size_full().flex().flex_col().child(bar).child(rows).into_any_element()
}

/// A grid's or a list's head: its big title, how many, and a "Sort by" pop-up.
fn sort_bar(id: &'static str, title: &str, sorts: &[(&'static str, &'static str)], now: &'static str, count: String) -> Div {
    let label = sorts.iter().find(|s| s.0 == now).map_or("Name", |s| s.1);
    let items: Vec<(&'static str, &'static str)> = sorts.to_vec();
    let what = id;
    div()
        .flex_none()
        .flex()
        .items_end()
        .gap(px(10.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(14.))
        .child(h1(title.to_owned()).text_size(px(28.)))
        .child(dim(count, 13.).pb(px(5.)))
        .child(div().flex_1())
        .child(dim("Sort by", 12.).pb(px(5.)))
        .child(lumen_ui::controls::popup_button(SharedString::from(format!("{id}-sort")), label.to_owned()).on_click(move |e, window, cx| {
            let list = items.iter().map(|&(key, label)| lumen_ui::menu::Item::new(label, SortPick { what, key }).checked(key == now)).collect();
            lumen_ui::menu::open(window, e.position(), list, cx);
        }))
}

/// A sort picked for the albums or the artists.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SortPick {
    pub what: &'static str,
    pub key: &'static str,
}

impl WetOwl {
    pub fn on_sort_pick(&mut self, a: &SortPick, _: &mut Window, cx: &mut Context<Self>) {
        match a.what {
            "albums" if self.lib.albums.sort != a.key => self.lib.albums = Paged { sort: a.key, ..Default::default() },
            "artists" if self.lib.artists.sort != a.key => self.lib.artists = Paged { sort: a.key, ..Default::default() },
            _ => return,
        }
        cx.notify();
    }
}

// ---- an album's, an artist's page; Recently Played ---------------------------------------

pub fn detail(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_favs(cx);
    let page = this.page.clone();
    let load = match &page {
        Page::Recent => {
            this.want_home(cx);
            this.lib.recent.clone()
        }
        _ => this.want_detail(&page, cx),
    };
    let recs = match load {
        Load::Ok(r) => r,
        Load::Err(e) => return placeholder(e),
        _ => return placeholder("Loading…"),
    };
    let title = page.title();
    let (kind, sub) = match &page {
        Page::Album { artist, .. } => {
            let secs: u32 = recs.iter().map(|r| r.seconds).sum();
            ("ALBUM", format!("{artist} · {} · {} min", count(recs.len() as i64, "song"), secs / 60))
        }
        Page::Artist { .. } => {
            let mut albums: Vec<&str> = recs.iter().map(|r| r.tags.album.as_str()).filter(|a| !a.is_empty()).collect();
            albums.sort_unstable();
            albums.dedup();
            ("ARTIST", format!("{} · {}", count(recs.len() as i64, "song"), count(albums.len() as i64, "album")))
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
    let art = match (&first_cover, photo) {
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
                        .child({
                            let r3 = recs.clone();
                            big_button("d-download", "folder-download", "Download", false).on_click(cx.listener(move |this, _, _, cx| {
                                this.download(&r3);
                                cx.notify();
                            }))
                        }),
                ),
        );
    let more = match &page {
        Page::Artist { name } => artist_more(this, name, cx),
        _ => None,
    };
    let rows = track_rows(this, snap, "detail", &title, &recs, !matches!(page, Page::Album { .. }), window, cx);
    let your_songs = more.is_some().then(|| div().px(px(28.)).pb(px(6.)).child(h2("Your Songs")));
    div()
        .id("detail")
        .size_full()
        .overflow_y_scroll()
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
            let (t, ar, have) = (a.title.clone(), artist.clone(), a.have > 0);
            let c = card(("am-rec", i), art, a.title.clone(), sub, 162.)
                .when(!have, |c| c.opacity(0.75))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // kept: its album page; else what the search finds of it
                    let page = if have { Page::Album { name: t.clone(), artist: ar.clone() } } else { Page::Search(format!("{ar} {t}")) };
                    this.set_page(page, cx);
                }));
            cards.push(c.into_any_element());
        }
        let hint = format!("{} · faded ones are not here yet", count(d.albums.len() as i64, "record"));
        col = col.child(shelf("am-records", "Discography", Some(hint), cards));
    } else if let Some(why) = &d.artist.unavailable {
        col = col.child(dim(format!("Their records could not be looked up: {why}"), 12.));
    }
    Some(col)
}

/// A list of records (an album's, an artist's, the played): number or the speaker, title
/// (and artist), album, heart, time; a click selects, a double click plays from there, a
/// right click its menu.
pub fn track_rows(this: &mut WetOwl, snap: &Snapshot, key: &'static str, name: &str, recs: &[Record], artists: bool, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let playing = snap.player.as_ref().or(snap.booth_view.as_ref()).map(|p| p.record.id);
    let active = window.is_window_active();
    let sel = this.lib_sel.filter(|(k, _)| *k == key).map(|(_, i)| i);
    // (drawn in one go: the glide steps here)
    let g = list::glide(window, key, sel);
    let mut col = div().flex().flex_col();
    for (i, r) in recs.iter().enumerate() {
        let selected = sel == Some(i);
        let now = playing == Some(r.id);
        let fav = this.lib.favs.contains(&r.id);
        let (all, nm, id, r2) = (recs.to_vec(), name.to_owned(), r.id, r.clone());
        col = col.child(
            list::glide_row(&g, i, selected, active, i % 2 == 1)
                .px(px(10.))
                .gap(px(6.))
                .when(!r.playable(), |d| d.opacity(0.5))
                .child(div().w(px(30.)).flex().justify_center().text_size(px(11.)).text_color(rgb(if selected { pal().text } else { pal().text_dim })).child(if now { symbol("audio-volume-high", 13., if selected { pal().text } else { pal().accent }) } else { div().child(format!("{}", i + 1)).into_any_element() }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(8.))
                        .child(div().min_w_0().truncate().when(now && !selected, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .when(artists, |d| d.child(div().flex_none().max_w(px(260.)).truncate().text_color(rgb(if selected { pal().text } else { pal().text_dim })).child(r.artist.clone()))),
                )
                .child(list::cell(220., selected).child(r.tags.album.clone()))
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
                            this.toggle_fav(id, cx);
                        })),
                )
                .child(list::cell(56., selected).flex().justify_end().child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.lib_sel = Some((key, i));
                    this.record_menu(r2.clone(), None, e.position, window, cx)
                }))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.lib_sel = Some((key, i));
                    if e.click_count() >= 2 {
                        this.play_records(nm.clone(), all.clone(), i, false, cx);
                    }
                    cx.notify();
                })),
        );
    }
    col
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

/// A colour a good deal darker (the foot of a playlist's gradient).
fn dark(c: u32) -> u32 {
    let ch = |s: u32| (((c >> s) & 0xff) * 55 / 100) << s;
    ch(16) | ch(8) | ch(0)
}
