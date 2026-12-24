//! Music, the old Listen page grown into a player (plan P3): the songs table (all records, a
//! playlist, a search), Listen Now (what plays, big, and up next) and the player bar along
//! the bottom. Playing is the Desk's list in order (wo-deskcore player.rs): the same engine
//! as the booth, so the Auto DJ can take a record over.
use std::path::PathBuf;

use gpui::{AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, ObjectFit, Pixels, SharedString, Window, div, img, prelude::*, px, rgb, rgba, uniform_list};
use lumen_ui::{
    controls::{placeholder, symbol},
    list,
    theme::*,
};
use wo_deskcore::{Record, Snapshot};
use crate::library::Load;

use crate::{WetOwl, lock};

/// A record dragged from a song list (onto a deck, a playlist).
#[derive(Clone)]
pub struct Dragged(pub Record);

impl gpui::Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(gpui::rgba(pal().menu_solid))
            .border_1()
            .border_color(gpui::rgba(pal().separator))
            .shadow_md()
            .text_size(px(12.))
            .text_color(rgb(pal().text))
            .child(format!("{} — {}", self.0.title, self.0.artist))
    }
}

/// What the track menu does with the record it was opened on (WetOwl::menu_target).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    PlayNow,
    PlayNext,
    AddToQueue,
    /// Onto deck 1 (0) or 2 (1) in the booth: only a deck standing still (the one heard is
    /// never replaced from here).
    Load(usize),
    AddToPlaylist(i64),
    /// Into this person's library.
    Keep,
    /// The heart on or off.
    Fav,
    Station,
    GoAlbum,
    GoArtist,
    RemoveFromPlaylist(i64),
    AddToJam,
    JamNext,
    Download,
    RemoveDownload,
    /// Never offered again (the house's dislike).
    NotForMe,
    /// Its title, artists, album, year put right.
    EditDetails,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct TrackDo(pub Do);

impl WetOwl {
    pub fn on_track_do(&mut self, a: &TrackDo, window: &mut Window, cx: &mut Context<Self>) {
        let Some((i, rec)) = self.menu_target.clone() else { return };
        let a = TrackDo(a.0);
        // what needs the house's own number for it: told to the house first
        let needs = matches!(a.0, Do::Fav | Do::Station | Do::AddToPlaylist(_) | Do::AddToJam | Do::JamNext | Do::Download | Do::NotForMe);
        if needs && rec.id <= 0 && rec.away() {
            return self.housed(&rec, cx, move |this, rec, cx| this.track_do(&a, i, rec, None, cx));
        }
        self.track_do(&a, i, rec, Some(window), cx);
    }

    /// `then` with the record as the house has it: told to the house first where it does not
    /// know it (which puts it in this person's library).
    pub fn housed(&mut self, rec: &Record, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Record, &mut Context<Self>) + 'static) {
        let rec = lock(&self.desk).as_known(rec);
        let found = match &rec.audio {
            wo_deskcore::Audio::Away { found: Some(f), .. } if rec.id <= 0 => (**f).clone(),
            _ => return then(self, rec, cx),
        };
        let asked = self.ask_house_cx(cx, move |h| h.add_found(&found), move |this, r, cx| match r {
            Ok(t) => {
                let rec = {
                    let mut d = lock(&this.desk);
                    d.away_known(rec.id, Ok(t));
                    d.as_known(&rec)
                };
                then(this, rec, cx);
            }
            Err(e) => this.toast(format!("The house did not take “{}”: {e}", rec.title)),
        });
        if !asked {
            self.toast("Not signed in to the house".to_string());
        }
    }

    /// The pointer on a song (or off it): resting there, its sound is looked up already.
    pub fn rest_on(&mut self, rec: &Record, on: bool, cx: &mut Context<Self>) {
        if !on || !rec.away() {
            if self.found.resting == Some(rec.id) {
                self.found.resting = None;
            }
            return;
        }
        self.found.resting = Some(rec.id);
        let rec = rec.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            let _ = this.update(cx, |this, _| {
                if this.found.resting == Some(rec.id) {
                    lock(&this.desk).away_look(&rec);
                }
            });
        })
        .detach();
    }

    /// A song put in this person's library (not played).
    pub fn keep(&mut self, rec: &Record, cx: &mut Context<Self>) {
        let rec = lock(&self.desk).as_known(rec);
        let found = match &rec.audio {
            wo_deskcore::Audio::Away { found: Some(f), .. } if rec.id <= 0 => (**f).clone(),
            _ if rec.id > 0 => wo_house::Found { kind: "song".into(), place: "library".into(), id: rec.id.to_string(), title: rec.title.clone(), ..Default::default() },
            _ => return,
        };
        let title = rec.title.clone();
        self.ask_house(cx, move |h| h.add_found(&found), move |this, r| match r {
            Ok(t) => {
                lock(&this.desk).away_known(rec.id, Ok(t));
                this.toast(format!("“{title}” is in your library"));
            }
            Err(e) => this.toast(format!("“{title}” was not added: {e}")),
        });
    }

    fn track_do(&mut self, a: &TrackDo, i: usize, rec: Record, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let mut d = lock(&self.desk);
        match a.0 {
            Do::PlayNow if i == usize::MAX => {
                drop(d);
                self.play_records(rec.title.clone(), vec![rec], 0, false, cx);
            }
            Do::PlayNow => {
                drop(d);
                play_from(self, i);
            }
            Do::Download => {
                drop(d);
                self.download(std::slice::from_ref(&rec));
            }
            Do::RemoveDownload => {
                drop(d);
                self.remove_download(rec.id);
            }
            Do::NotForMe => {
                drop(d);
                self.not_for_me(rec.id, rec.title.clone(), false, cx);
            }
            Do::EditDetails => {
                drop(d);
                if let Some(window) = window {
                    self.open_edit_details(&rec, window, cx);
                }
            }
            Do::AddToJam | Do::JamNext => {
                drop(d);
                self.add_to_jam(&rec, a.0 == Do::JamNext, cx);
            }
            Do::Keep => {
                drop(d);
                self.keep(&rec, cx);
            }
            Do::Fav => {
                drop(d);
                self.toggle_fav(rec.id, cx);
            }
            Do::Station => {
                drop(d);
                self.start_station("track", Some(rec.id), None, None, cx);
            }
            Do::GoAlbum => {
                drop(d);
                let page = crate::Page::Album { name: rec.tags.album.clone(), artist: rec.artist.split(", ").next().unwrap_or_default().to_owned() };
                self.set_page(page, cx);
            }
            Do::GoArtist => {
                drop(d);
                let page = crate::Page::Artist { name: rec.artist.split(", ").next().unwrap_or_default().to_owned() };
                self.set_page(page, cx);
            }
            Do::RemoveFromPlaylist(id) => {
                drop(d);
                let rid = rec.id;
                self.ask_house(cx, move |h| h.remove_from_playlist(id, &[rid]), move |this, r| match r {
                    Ok(()) => {
                        // the list again, without it
                        let page = this.page.clone();
                        if matches!(page, crate::Page::Playlist { id: pid, .. } if pid == id) {
                            this.reopen_list();
                        }
                    }
                    Err(e) => this.toast(format!("Not removed: {e}")),
                });
            }
            // one Up Next: the list's while one plays in order, the Auto DJ's queue while the
            // booth mixes; with nothing playing this one starts a list
            Do::PlayNext | Do::AddToQueue if d.player().is_none() && d.snapshot().decks.iter().any(|k| k.playing) => {
                let title = rec.title.clone();
                if a.0 == Do::PlayNext { d.queue_next(rec) } else { d.queue_add(rec) }
                drop(d);
                self.toast(format!("“{title}” is up next in the booth"));
            }
            Do::PlayNext | Do::AddToQueue if d.player().is_none() => {
                d.play_list(self.page.title(), vec![rec], 0);
            }
            Do::PlayNext => d.list_play_next(rec),
            Do::AddToQueue => d.list_add(rec),
            Do::Load(slot) => {
                if d.snapshot().decks[slot].playing {
                    drop(d);
                    self.toast(format!("Deck {} is playing: it keeps its record", slot + 1));
                } else {
                    let title = rec.title.clone();
                    d.load_by_hand(slot, rec);
                    drop(d);
                    self.toast(format!("“{title}” is on deck {} · Perform to mix it in", slot + 1));
                }
            }
            Do::AddToPlaylist(id) => d.add_to_playlist(id, &rec),
        }
        cx.notify();
    }

    /// The track menu on row `i` of the open shelf (right-click), at `at`.
    pub(crate) fn track_menu(&mut self, i: usize, rec: Record, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(i);
        let playlist = match &self.page {
            crate::Page::Playlist { id, .. } => Some(*id),
            _ => None,
        };
        self.open_record_menu(Some(i), rec, playlist, at, window, cx);
    }

    /// A record's menu, from anywhere (a card, a library list): it plays alone.
    pub fn record_menu(&mut self, rec: Record, playlist: Option<i64>, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_record_menu(None, rec, playlist, at, window, cx);
    }

    fn open_record_menu(&mut self, row: Option<usize>, rec: Record, playlist: Option<i64>, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use lumen_ui::menu::Item;
        self.want_favs(cx);
        let (playlists, rec) = {
            let d = lock(&self.desk);
            (d.library().playlists.clone(), d.as_known(&rec))
        };
        let outside = rec.tags.outside.then(|| crate::search::place_name(&rec.tags.place).to_owned());
        let numbered = rec.id > 0;
        let fav = self.lib.favs.contains(&rec.id);
        let house = rec.id > 0 || rec.away();
        let (album, artist) = (!rec.tags.album.is_empty(), !rec.artist.is_empty());
        let rec_id = rec.id;
        self.menu_target = Some((row.unwrap_or(usize::MAX), rec));
        let mut items = vec![
            Item::new("Play", TrackDo(Do::PlayNow)).key("Enter"),
            Item::new("Play Next", TrackDo(Do::PlayNext)),
            Item::new("Add to Up Next", TrackDo(Do::AddToQueue)),
        ];
        if self.link.jam.is_some() && house {
            items.push(Item::new("Add to Jam", TrackDo(Do::AddToJam)));
            items.push(Item::new("Play Next in Jam", TrackDo(Do::JamNext)));
        }
        if let Some(from) = outside {
            items.push(Item::Separator);
            items.push(Item::new(if from.is_empty() { "Add to Library".to_string() } else { format!("Add to Library (from {from})") }, TrackDo(Do::Keep)));
        }
        items.extend([
            Item::Separator,
            Item::new(if fav { "Remove from Favourites" } else { "Add to Favourites" }, TrackDo(Do::Fav)).enabled(house),
            Item::new("Start Station", TrackDo(Do::Station)).enabled(house),
            Item::new("Not For Me", TrackDo(Do::NotForMe)).enabled(house),
            Item::new("Edit Details…", TrackDo(Do::EditDetails)).enabled(numbered),
            Item::new("Go to Album", TrackDo(Do::GoAlbum)).enabled(album),
            Item::new("Go to Artist", TrackDo(Do::GoArtist)).enabled(artist),
            if self.dl.kept(rec_id) { Item::new("Remove Download", TrackDo(Do::RemoveDownload)) } else { Item::new("Download", TrackDo(Do::Download)).enabled(house) },
            Item::Separator,
        ]);
        // the booth: a deck standing still takes it (the one heard never does)
        let playing: Vec<bool> = lock(&self.desk).snapshot().decks.iter().map(|k| k.playing).collect();
        for k in 0..2 {
            let busy = playing.get(k).copied().unwrap_or(false);
            items.push(Item::new(if busy { format!("Cue on Deck {} (playing)", k + 1) } else { format!("Cue on Deck {}", k + 1) }, TrackDo(Do::Load(k))).enabled(!busy));
        }
        if house && !playlists.is_empty() {
            // (theirs cannot be added to; those opened last first)
            let mut lists: Vec<_> = playlists.iter().filter(|p| crate::places::takes_songs(p) && Some(p.id) != playlist).collect();
            lists.sort_by(|a, b| b.last_opened_at.cmp(&a.last_opened_at));
            let lists: Vec<Item> = lists.into_iter().take(20).map(|p| Item::new(p.name.clone(), TrackDo(Do::AddToPlaylist(p.id)))).collect();
            items.push(Item::Separator);
            items.push(Item::Submenu { label: "Add to Playlist".into(), enabled: !lists.is_empty(), items: lists });
        }
        if let Some(id) = playlist.filter(|_| house) {
            items.push(Item::Separator);
            items.push(Item::new("Remove from this Playlist", TrackDo(Do::RemoveFromPlaylist(id))));
        }
        lumen_ui::menu::open(window, at, items, cx);
        cx.notify();
    }
}

pub fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

const COL_ARTIST: f32 = 220.;
const COL_BPM: f32 = 60.;
const COL_KEY: f32 = 50.;
const COL_TIME: f32 = 60.;
const COL_ALBUM: f32 = 200.;
const COL_FAV: f32 = 26.;

/// A cover `side` px square: the image when the house has sent it, else its colour.
pub fn cover(path: Option<PathBuf>, rec: &Record, side: f32, radius: f32) -> AnyElement {
    match path {
        Some(p) => img(p).flex_none().size(px(side)).rounded(px(radius)).object_fit(ObjectFit::Cover).into_any_element(),
        None => {
            let c = rec.cover_rgb.unwrap_or(0x3a3a40);
            div()
                .flex_none()
                .size(px(side))
                .rounded(px(radius))
                .bg(rgb(c))
                .flex()
                .items_center()
                .justify_center()
                .child(symbol("audio-x-generic", side * 0.4, 0xffffff))
                .into_any_element()
        }
    }
}

/// The songs table of the open shelf. Double-click (or Enter later) plays the shelf from
/// that record, in order.
pub fn songs(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.songs_filtered();
    let (n, total, loading, error, missing) = {
        let d = lock(&this.desk);
        let l = d.library();
        (l.rows.len(), l.total, l.loading, l.error.clone(), if matches!(this.page, crate::Page::Playlist { .. }) { l.missing.clone() } else { vec![] })
    };
    if n == 0 && missing.is_empty() {
        // (the filter stays to be typed in)
        if this.page == crate::Page::Songs && !this.filter_q.trim().is_empty() {
            let said = if loading { "Looking…".to_string() } else { error.unwrap_or_else(|| format!("No songs match “{}”", this.filter_q.trim())) };
            return div().size_full().flex().flex_col().child(list_head(this, window, cx)).child(placeholder(said)).into_any_element();
        }
        if loading {
            return placeholder("Loading…".to_string());
        }
        if let Some(e) = error {
            return placeholder(e);
        }
        use crate::library::{big_button, empty_state};
        let signed_in = lock(&this.desk).house().is_some();
        let browse = |id: &'static str, label: &str| big_button(id, "library-music", label, true).on_click(cx.listener(|this, _, _, cx| this.set_page(crate::Page::Songs, cx)));
        return match &this.page {
            _ if !signed_in => empty_state(
                "system-users",
                "Not signed in",
                "Your music lives on the house: sign in to it (from the booth's link) and every song you keep shows here.",
                Some(big_button("empty-signin", "go-next", "Open the Booth", true).on_click(cx.listener(|this, _, _, cx| this.set_page(crate::Page::Booth, cx)))),
            ),
            crate::Page::Playlist { name, .. } => {
                let hint = format!("Right-click a song › Add to Playlist › {name}, or drag songs onto it in the sidebar.");
                empty_state("view-list", "This playlist is empty", &hint, Some(browse("empty-browse", "Browse Songs")))
            }
            crate::Page::Smart { .. } => empty_state("emblem-system", "Nothing fits yet", "A smart list fills itself in as you play and keep songs.", Some(browse("empty-browse", "Browse Songs"))),
            crate::Page::SearchSongs(q) => empty_state("edit-find", "No songs match", &format!("Nothing in your library is called “{q}”. The search page also looks beyond it."), None),
            _ => empty_state(
                "library-music",
                "No songs yet",
                "Songs you keep on the house show here: find some on Discover, or search beyond your library.",
                Some(big_button("empty-discover", "starred", "Discover", true).on_click(cx.listener(|this, _, _, cx| this.set_page(crate::Page::Discover, cx)))),
            ),
        };
    }
    let playing = snap.player.as_ref().or(snap.booth_view.as_ref()).map(|p| p.record.id);
    this.want_favs(cx);
    this.pick_tick();
    // the whole library orders by its columns (a playlist keeps its own order)
    let whole = this.page == crate::Page::Songs && this.filter_q.trim().is_empty();
    let wide = window.viewport_size().width.as_f32() > 1180.;
    let rail = if whole { crate::pick::rail(this, cx) } else { None };
    let header = list::header()
        .child(crate::pick::head(this, "h-title", "Title", whole, cx).flex_1().pl(px(64.)))
        .child(crate::pick::head(this, "h-artist", "Artist", whole, cx).w(px(COL_ARTIST)))
        .when(wide, |d| d.child(crate::pick::head(this, "h-album", "Album", whole, cx).w(px(COL_ALBUM))))
        .child(div().w(px(COL_FAV)))
        .child(crate::pick::head(this, "h-bpm", "BPM", whole, cx).w(px(COL_BPM)).justify_end())
        .child(list::header_cell("h-key", "Key", None).w(px(COL_KEY)))
        .child(crate::pick::head(this, "h-time", "Time", whole, cx).w(px(COL_TIME)).justify_end())
        .when(rail.is_some(), |d| d.child(div().w(px(18.))));
    // a playlist's filter: the rows shown (by their place in the list), else all
    let vis: Option<std::rc::Rc<Vec<usize>>> = shown_rows(this).map(std::rc::Rc::new);
    let filtered = vis.is_some();
    // a service's list with songs that are not here: they show too, greyed, each where it
    // stands (past the last row by number: see with_missing)
    let vis = match vis {
        None if !missing.is_empty() => {
            let own = this.list_sort().is_none_or(|s| s == "manual");
            let at: Vec<i64> = missing.iter().map(|m| m.pos).collect();
            Some(std::rc::Rc::new(crate::services::with_missing(n, &at, own)))
        }
        v => v,
    };
    let missing = std::rc::Rc::new(missing);
    let count = vis.as_ref().map_or(n, |v| v.len());
    let vis2 = vis.clone();
    let rows = uniform_list(
        "songs",
        count,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, window, cx| {
            let active = window.is_window_active();
            // the row picked, as a place among those shown (the highlight glides there)
            let at_shown = |i: usize| match &vis2 {
                Some(v) => v.iter().position(|&k| k == i),
                None => Some(i),
            };
            let g = list::glide(window, "songs", this.selected.and_then(at_shown));
            let first = range.start;
            let asked: Vec<usize> = range.map(|v| vis2.as_ref().map_or(v, |s| s[v])).collect();
            let range: Vec<usize> = asked.iter().copied().filter(|&i| i < n).collect();
            let list_id = match &this.page {
                crate::Page::Playlist { id, .. } => Some(*id),
                _ => None,
            };
            let recs: Vec<Record> = {
                let mut d = lock(&this.desk);
                // near the end: ask the house for more
                if range.last().map_or(0, |l| l + 1) + 60 > d.library().rows.len() && (d.library().rows.len() as i64) < total {
                    d.more_rows();
                }
                let rows = &d.library().rows;
                range.iter().filter_map(|&i| rows.get(i).cloned()).collect()
            };
            let (arts, only_here): (Vec<Option<PathBuf>>, Vec<i64>) = {
                let mut d = lock(&this.desk);
                let only = if list_id.is_some() { recs.iter().map(|r| r.id).filter(|id| d.library().notes.contains_key(id)).collect() } else { vec![] };
                (recs.iter().map(|r| this.covers.get(&mut d, r)).collect(), only)
            };
            let mut songs = recs
                .into_iter()
                .zip(arts)
                .zip(range)
                .enumerate()
                .map(|(v, ((r, art), i))| {
                    let v = at_shown(i).unwrap_or(v);
                    let many = this.pick.set.contains(&i);
                    let sel = this.selected == Some(i) || many;
                    let fav = this.lib.favs.contains(&r.id);
                    let id = r.id;
                    let now = playing == Some(r.id);
                    let dim = !r.playable();
                    list::glide_row(&g, v, this.selected == Some(i), active, v % 2 == 1)
                        .px(px(10.))
                        .when(many && this.selected != Some(i), |d| d.bg(rgba(pal().accent << 8 | if active { 0x60 } else { 0x30 })))
                        .when(dim, |d| d.opacity(0.5))
                        .child(
                            div()
                                .w(px(34.))
                                .flex()
                                .justify_center()
                                .text_size(px(11.))
                                .text_color(rgb(if sel { pal().text } else { pal().text_dim }))
                                .child(if now { symbol("audio-volume-high", 13., if sel { pal().text } else { pal().accent }) } else { div().child(format!("{}", i + 1)).into_any_element() }),
                        )
                        .child(cover(art, &r, 20., 3.))
                        .child(div().flex_1().min_w_0().px(px(8.)).truncate().when(now && !sel, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        // (the service this list is kept on as well has not got it)
                        .when(only_here.contains(&r.id), |d| d.child(div().flex_none().px(px(8.)).text_size(px(11.)).text_color(rgb(pal().text_dim)).child("Only here")))
                        .child(list::cell(COL_ARTIST, sel).child(r.artist.clone()))
                        .when(wide, |d| d.child(list::cell(COL_ALBUM, sel).child(r.tags.album.clone())))
                        .child(
                            div()
                                .id(("song-heart", i))
                                .w(px(COL_FAV))
                                .flex()
                                .justify_center()
                                .child(crate::library::heart(fav, 12.))
                                .when(!fav, |d| d.opacity(0.0).hover(|d| d.opacity(0.8)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_fav(id, cx);
                                })),
                        )
                        .child(list::cell(COL_BPM, sel).flex().justify_end().child(if r.bpm > 0.0 { format!("{:.0}", r.bpm) } else { String::new() }))
                        .child(list::cell(COL_KEY, sel).child(r.key.clone()))
                        .child(list::cell(COL_TIME, sel).flex().justify_end().child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                        .when(r.playable(), |row| {
                            let rec = r.clone();
                            row.on_drag(Dragged(rec), |d: &Dragged, _, _, cx| cx.new(|_| d.clone()))
                        })
                        // a playlist's songs: dragged to another row, moved there
                        .when_some(list_id.filter(|_| !filtered), |row, pid| {
                            row.drag_over::<Dragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent))).on_drop(cx.listener(move |this, dr: &Dragged, _, cx| this.move_row(pid, dr.0.id, i, cx)))
                        })
                        .on_mouse_down(MouseButton::Right, {
                            let r = r.clone();
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| this.track_menu(i, r.clone(), e.position, window, cx))
                        })
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            let m = e.modifiers();
                            this.pick_click(i, m.control || m.platform, m.shift);
                            if e.click_count() >= 2 && !m.shift && !m.control {
                                play_row(this, i, cx);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
                .into_iter();
            asked
                .into_iter()
                .enumerate()
                .filter_map(|(k, i)| match i.checked_sub(n) {
                    None => songs.next(),
                    Some(m) => Some(missing_row(this, list_id?, first + k, missing.get(m)?, wide, cx)),
                })
                .collect()
        }),
    )
    .track_scroll(&this.songs_scroll)
    .flex_1()
    .px(px(10.));
    let head = list_head(this, window, cx);
    if this.grouped.on {
        let blocks = crate::album_view::view(this, snap, cx);
        return div().size_full().flex().flex_col().child(head).child(div().h(px(1.)).mx(px(28.)).bg(gpui::rgba(pal().separator))).child(div().flex_1().min_h_0().child(blocks)).into_any_element();
    }
    let bar = crate::pick::bar(this, cx);
    let suggest = if !filtered { suggested_strip(this, cx) } else { None };
    let none_shown = vis.as_ref().is_some_and(|v| v.is_empty());
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .child(head)
        .child(header)
        .when(none_shown, |d| d.child(div().px(px(38.)).py(px(12.)).text_size(px(13.)).text_color(rgb(pal().text_dim)).child("No songs here match the filter.")))
        .child(div().flex_1().min_h_0().flex().child(div().flex_1().min_w_0().flex().flex_col().child(rows)).children(rail))
        .children(suggest)
        .children(bar)
        .into_any_element()
}

/// A song on a service's list that is not here: its name greyed, why under the pointer, and
/// a way to find it.
fn missing_row(this: &mut WetOwl, list_id: i64, v: usize, m: &wo_house::Missing, wide: bool, cx: &mut Context<WetOwl>) -> AnyElement {
    // (only Spotify's are looked for by hand)
    let on = lock(&this.desk).library().playlists.iter().find(|p| p.id == list_id && p.source.as_ref().is_some_and(|s| s.provider == "spotify")).map(|p| p.missing_on.unwrap_or(p.id));
    let (finds, list_id) = (on.is_some(), on.unwrap_or(list_id));
    let (title, artist) = (m.title.clone().unwrap_or_else(|| "A song with no name".into()), m.artist());
    let why = m.reason.clone().filter(|r| !r.is_empty()).unwrap_or_else(|| "Not here".into());
    let it = m.clone();
    list::row(("missing", v), false, true, v % 2 == 1)
        .px(px(10.))
        .text_color(rgb(pal().text_dim))
        .child(div().w(px(34.)))
        .child(div().size(px(20.)).rounded(px(3.)).bg(rgba(pal().hover)))
        .child(div().flex_1().min_w_0().px(px(8.)).truncate().opacity(0.7).child(title))
        .child(list::cell(COL_ARTIST, false).opacity(0.7).child(artist))
        .when(wide, |d| d.child(list::cell(COL_ALBUM, false).opacity(0.7).child(why.clone())))
        .child(div().w(px(COL_FAV + COL_BPM + COL_KEY + COL_TIME)).flex().justify_end().when(finds, |d| {
            d.child(
                div()
                    .id(("find", v))
                    .text_size(px(12.))
                    .text_color(rgb(pal().accent))
                    .cursor_pointer()
                    .child("Find It…")
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.find_missing(list_id, &it, e.position, window, cx))),
            )
        }))
        .tooltip(lumen_ui::controls::tip(why))
        .into_any_element()
}

/// On Liked Songs, where some of them are liked on a service: only those hearted here.
fn hearted_here(this: &WetOwl, list: Option<i64>, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    use std::sync::atomic::Ordering::Relaxed;
    let list = list?;
    let one = lock(&this.desk).library().playlists.iter().any(|p| p.id == list && p.missing_on.is_some());
    let only = &wo_deskcore::library::HEARTED_HERE;
    let on = only.load(Relaxed);
    (one || on).then(|| {
        crate::library::pill("lh-here")
            .px(px(10.))
            .when(on, |d| d.bg(rgb(pal().accent)).text_color(rgb(0xffffff)))
            .child(div().text_size(px(12.)).child("Hearted Here"))
            .on_click(cx.listener(|this, _, _, cx| {
                only.fetch_xor(true, Relaxed);
                this.reopen_list();
                cx.notify();
            }))
            .into_any_element()
    })
}

/// A list page's head: four covers, its name, how many songs, Play and Shuffle; a playlist's
/// ⋯ (rename, delete).
fn list_head(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let (recs, total): (Vec<Record>, i64) = {
        let d = lock(&this.desk);
        let l = d.library();
        (l.rows.iter().filter(|r| r.cover).take(4).cloned().collect(), l.total)
    };
    let mut tiles = vec![];
    for r in &recs {
        let p = this.covers.get(&mut lock(&this.desk), r);
        tiles.push(cover(p, r, 80., 0.));
    }
    let art = if tiles.len() == 4 {
        div().size(px(160.)).rounded(px(12.)).overflow_hidden().flex().flex_wrap().children(tiles).into_any_element()
    } else if let Some(r) = recs.first() {
        let p = this.covers.get(&mut lock(&this.desk), r);
        cover(p, r, 160., 12.)
    } else {
        cover(None, &crate::library::cover_record(0), 160., 12.)
    };
    // a playlist's own face, as the house draws (or was given) it
    let face = match &this.page {
        crate::Page::Playlist { id, .. } => {
            let d = lock(&this.desk);
            let url = d.library().playlists.iter().find(|p| p.id == *id).and_then(|p| p.cover_large());
            url.and_then(|u| this.covers.url(&d, &u))
        }
        _ => None,
    };
    let art = match face {
        Some(p) => gpui::img(p).size(px(160.)).rounded(px(12.)).object_fit(ObjectFit::Cover).into_any_element(),
        None => art,
    };
    let art = div().flex_none().rounded(px(12.)).shadow_lg().child(art);
    let (kind, playlist) = match &this.page {
        crate::Page::Playlist { id, name } => ("PLAYLIST", Some((*id, name.clone()))),
        crate::Page::SearchSongs(_) => ("SEARCH", None),
        crate::Page::Smart { .. } => ("SMART LIST", None),
        _ => ("LIBRARY", None),
    };
    // the service it comes from, and how that goes
    let source = playlist.as_ref().and_then(|(id, _)| {
        let d = lock(&this.desk);
        let l = d.library();
        let s = l.playlists.iter().find(|p| p.id == *id)?.source.clone()?;
        Some(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).truncate().child(crate::services::source_line(&s, l.missing.len())))
    });
    let title = this.page.title();
    let shuffle_name = title.clone();
    // every song: one of the Library's tabs
    if this.page == crate::Page::Songs {
        let seg = {
            let me = cx.entity();
            lumen_ui::controls::segmented("lh-view", &["view-list", "media-optical"], this.grouped.on as usize, move |i, _, cx| {
                me.update(cx, |this, cx| {
                    this.grouped.on = i == 1;
                    cx.notify();
                });
            }, window)
            .flex_none()
            .tooltip(lumen_ui::controls::tip("Songs · By album"))
        };
        let round = |id: &'static str, sym: &str, what: &'static str| lumen_ui::controls::round_button(id, sym, 30., 14.).tooltip(lumen_ui::controls::tip(what));
        let field = this.filter_field(cx);
        return crate::mylib::bar(this, crate::library::count(total, "song"), window, cx)
            .child(field)
            .child(round("lh-play", "media-playback-start", "Play").on_click(cx.listener(|this, _, _, cx| {
                play_from(this, 0);
                cx.notify();
            })))
            .child(round("lh-shuffle", "media-playlist-shuffle", "Shuffle").on_click(cx.listener(move |this, _, _, cx| {
                let rows = shown_records(this);
                this.play_records(shuffle_name.clone(), rows, 0, true, cx);
            })))
            .child(seg)
            .into_any_element();
    }
    div()
        .flex()
        .items_end()
        .gap(px(22.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(16.))
        .child(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .when(kind != "LIBRARY", |d| d.child(div().text_size(px(11.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(pal().text_dim)).child(kind)))
                .child(div().truncate().text_size(px(28.)).font_weight(gpui::FontWeight::BOLD).child(title))
                .child(div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child(match shown_rows(this) {
                    Some(v) => format!("{} of {total} songs", v.len()),
                    None => crate::library::count(total, "song"),
                }))
                .children(source)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pt(px(8.))
                        .child(crate::library::big_button("lh-play", "media-playback-start", "Play", true).on_click(cx.listener(|this, _, _, cx| {
                            play_from(this, 0);
                            cx.notify();
                        })))
                        .child(crate::library::big_button("lh-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| {
                            let rows = shown_records(this);
                            this.play_records(shuffle_name.clone(), rows, 0, true, cx);
                        })))
                        .child(crate::library::big_button("lh-download", "folder-download", "Download", false).on_click(cx.listener(|this, _, _, cx| {
                            let rows = shown_records(this);
                            this.download(&rows);
                            cx.notify();
                        })))
                        .child(div().flex_1())
                        .children(hearted_here(this, playlist.as_ref().map(|p| p.0), cx))
                        .when(matches!(this.page, crate::Page::Playlist { .. } | crate::Page::Smart { .. }), |d| d.child(this.filter_field(cx)))
                        .child({
                            let me = cx.entity();
                            lumen_ui::controls::segmented("lh-view", &["view-list", "media-optical"], this.grouped.on as usize, move |i, _, cx| {
                                me.update(cx, |this, cx| {
                                    this.grouped.on = i == 1;
                                    cx.notify();
                                });
                            }, window)
                            .tooltip(lumen_ui::controls::tip("Songs · By album"))
                        })
                        .when_some(playlist, |d, (id, name)| {
                            d.child(
                                lumen_ui::controls::round_button("lh-more", "view-more", 28., 14.)
                                    .tooltip(lumen_ui::controls::tip("More"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.on_pl_do(&crate::playlists::PlDo(crate::playlists::PlOp::Menu(id, name.clone(), e.position)), window, cx))),
                            )
                        }),
                ),
        )
        .into_any_element()
}

/// At the foot of a playlist of yours: songs of yours that would sit well in it, each
/// added with its +.
fn suggested_strip(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let crate::Page::Playlist { id, .. } = this.page.clone() else { return None };
    let mine = {
        let d = lock(&this.desk);
        d.library().playlists.iter().find(|p| p.id == id).is_some_and(|p| crate::places::takes_songs(p) && p.kind.as_deref() != Some("favourites"))
    };
    if !mine || this.suggest_hidden {
        return None;
    }
    if !this.lib.suggested.contains_key(&id) {
        let asked = this.ask_house(cx, move |h| h.suggested(id, 12), move |this, r| {
            this.lib.suggested.insert(id, r.map(|t| t.iter().map(Record::from_house).collect()).map_or_else(Load::Err, Load::Ok));
        });
        this.lib.suggested.insert(id, if asked { Load::Busy } else { Load::Idle });
    }
    let Some(Load::Ok(recs)) = this.lib.suggested.get(&id).cloned() else { return None };
    if recs.is_empty() {
        return None;
    }
    let mut row = div().flex().gap(px(8.));
    for (i, r) in recs.iter().enumerate() {
        let art = this.covers.get(&mut lock(&this.desk), r);
        let (rid, title, rec) = (r.id, r.title.clone(), r.clone());
        row = row.child(
            div()
                .id(("sug", i))
                .w(px(220.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(6.))
                .rounded(px(8.))
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(cover(art, r, 36., 4.))
                .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(12.)).child(r.title.clone())).child(div().truncate().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())))
                .child(
                    lumen_ui::controls::round_button(SharedString::from(format!("sug-add-{i}")), "list-add", 24., 12.)
                        .tooltip(lumen_ui::controls::tip("Add to this playlist"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(Load::Ok(l)) = this.lib.suggested.get_mut(&id) {
                                l.retain(|r| r.id != rid);
                            }
                            let t = title.clone();
                            this.ask_house(cx, move |h| h.add_to_playlist(id, &[rid]), move |this, r| match r {
                                Ok(()) => {
                                    this.toast(format!("“{t}” added"));
                                    if matches!(this.page, crate::Page::Playlist { id: pid, .. } if pid == id) {
                                        this.reopen_list();
                                    }
                                    lock(&this.desk).refresh_playlists();
                                }
                                Err(e) => this.toast(format!("Not added: {e}")),
                            });
                        })),
                )
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    if e.click_count() >= 2 {
                        this.play_records(rec.title.clone(), vec![rec.clone()], 0, false, cx);
                    }
                })),
        );
    }
    Some(
        div()
            .flex_none()
            .border_t_1()
            .border_color(rgba(pal().separator))
            .px(px(28.))
            .pt(px(10.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Suggested Songs"))
                    .child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child("from your library, beside what is on it"))
                    .child(div().flex_1())
                    .child(lumen_ui::controls::round_button("sug-hide", "window-close", 22., 10.).tooltip(lumen_ui::controls::tip("Hide suggestions")).on_click(cx.listener(|this, _, _, cx| {
                        this.suggest_hidden = true;
                        cx.notify();
                    }))),
            )
            .child(div().id("sug-row").overflow_x_scroll().child(row))
            .into_any_element(),
    )
}

/// The filter's field on a playlist's (or smart list's) head.
impl WetOwl {
    /// Nothing was typed in the filter for a moment: the house can be asked.
    pub fn filter_rested(&self) -> bool {
        self.filter_at.is_none_or(|t| t.elapsed() >= FILTER_REST)
    }

    /// The field that narrows the open list, or a tab of the Library.
    pub fn filter_field(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let field = match &self.list_filter {
            Some(f) => f.clone(),
            None => {
                let f = cx.new(|cx| lumen_ui::input::TextInput::new("", "Filter", cx).bare());
                cx.subscribe(&f, |this, f, ev: &lumen_ui::input::InputEvent, cx| {
                    if matches!(ev, lumen_ui::input::InputEvent::Cancel) {
                        f.update(cx, |f, cx| f.set_text("", cx));
                    }
                    let q = f.read(cx).text().to_lowercase();
                    if q == this.filter_q {
                        return;
                    }
                    this.filter_q = q;
                    this.selected = None;
                    this.pick.set.clear();
                    this.filter_at = Some(std::time::Instant::now());
                    cx.notify();
                    // drawn again once it has rested
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(FILTER_REST + std::time::Duration::from_millis(10)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                })
                .detach();
                self.list_filter = Some(f.clone());
                f
            }
        };
        div()
            .flex_none()
            .w(px(180.))
            .h(px(28.))
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(8.))
            .bg(rgba(pal().hover))
            .flex()
            .items_center()
            .child(symbol("edit-find", 12., pal().text_dim))
            .child(div().flex_1().min_w_0().child(field))
            .into_any_element()
    }

    /// The Songs tab's shelf as its filter says: the whole library, or what the house finds.
    fn songs_filtered(&mut self) {
        if self.page != crate::Page::Songs || !self.filter_rested() {
            return;
        }
        let q = self.filter_q.trim();
        let want = if q.is_empty() { wo_deskcore::Shelf::All } else { wo_deskcore::Shelf::Search(q.to_owned()) };
        let mut d = lock(&self.desk);
        if d.library().shelf != want {
            d.open_shelf(want);
            drop(d);
            self.songs_scroll = gpui::UniformListScrollHandle::new();
        }
    }
}

/// How long the filter rests before the house is asked.
const FILTER_REST: std::time::Duration = std::time::Duration::from_millis(250);

impl WetOwl {
    /// The order the open playlist is shown in, where the house says.
    fn list_sort(&self) -> Option<String> {
        let crate::Page::Playlist { id, .. } = &self.page else { return None };
        lock(&self.desk).library().playlists.iter().find(|p| p.id == *id).and_then(|p| p.sort.clone())
    }
}

/// The open list's songs, as its filter leaves them.
fn shown_records(this: &WetOwl) -> Vec<Record> {
    let rows = lock(&this.desk).library().rows.clone();
    match shown_rows(this) {
        Some(v) => v.into_iter().filter_map(|i| rows.get(i).cloned()).collect(),
        None => rows,
    }
}

/// The rows a filter leaves (their places in the open list); None with no filter.
pub fn shown_rows(this: &WetOwl) -> Option<Vec<usize>> {
    let q = this.filter_q.trim();
    if q.is_empty() || !matches!(this.page, crate::Page::Playlist { .. } | crate::Page::Smart { .. }) {
        return None;
    }
    let d = lock(&this.desk);
    Some(
        d.library()
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.title.to_lowercase().contains(q) || r.artist.to_lowercase().contains(q) || r.tags.album.to_lowercase().contains(q))
            .map(|(i, _)| i)
            .collect(),
    )
}

/// Plays the open shelf in order from row `i` (Enter, double-click).
pub fn play_row(this: &mut WetOwl, i: usize, _: &mut Context<WetOwl>) {
    play_from(this, i);
}

fn play_from(this: &mut WetOwl, i: usize) {
    let mut d = lock(&this.desk);
    if this.page == crate::Page::Booth {
        // in the booth: onto a deck standing still (the one not the master first)
        let Some(rec) = d.library().rows.get(i).cloned() else { return };
        let s = d.snapshot();
        let m = s.decks.iter().position(|k| k.master).unwrap_or(0);
        let to = [1 - m, m].into_iter().find(|&k| !s.decks[k].playing).unwrap_or(1 - m);
        if !s.decks[to].playing {
            d.load_by_hand(to, rec);
        }
        return;
    }
    let rows = d.library().rows.clone();
    let name = this.page.title();
    let page = this.page.clone();
    // filtered: the songs shown, from this one
    drop(d);
    this.remember(&page, &rows);
    if let Some(vis) = shown_rows(this) {
        let at = vis.iter().position(|&k| k == i).unwrap_or(0);
        let rows: Vec<Record> = vis.iter().filter_map(|&k| rows.get(k).cloned()).collect();
        let mut d = lock(&this.desk);
        d.play_list(name, rows, at);
        d.set_list_source(this.page_source());
        return;
    }
    let mut d = lock(&this.desk);
    d.play_list(name, rows, i);
    d.set_list_source(this.page_source());
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SetFade(pub u8);

impl WetOwl {
    pub fn on_set_fade(&mut self, a: &SetFade, _: &mut Window, cx: &mut Context<Self>) {
        lock(&self.desk).list_set_fade(a.0 as f64);
        cx.notify();
    }
}

impl WetOwl {
    /// Now Playing with its words or up next in the panel beside the stage (again: the
    /// panel closed).
    pub fn show_now(&mut self, side: crate::nowplaying::Side, cx: &mut Context<Self>) {
        if self.page == crate::Page::NowPlaying && self.now.side == side && self.now_panel() {
            self.now.stage.set_panel(false);
            return cx.notify();
        }
        self.now.side = side;
        self.now.stage.set_panel(true);
        self.set_page(crate::Page::NowPlaying, cx);
    }

    /// Whether the words' panel is open (or opening).
    pub fn now_panel(&self) -> bool {
        self.now.stage.panel.target > 0.5
    }
}

impl WetOwl {
    /// Record `rid` of playlist `pid` moved to row `to` (dropped there): the house moves it,
    /// the list asked again.
    pub(crate) fn move_row(&mut self, pid: i64, rid: i64, to: usize, cx: &mut Context<Self>) {
        let Some(from) = lock(&self.desk).library().rows.iter().position(|r| r.id == rid) else { return };
        if from == to {
            return;
        }
        self.selected = Some(to);
        self.ask_house(cx, move |h| h.move_in_playlist(pid, from, to), move |this, r| match r {
            Ok(()) => {
                if matches!(this.page, crate::Page::Playlist { id, .. } if id == pid) {
                    this.reopen_list();
                }
            }
            Err(e) => this.toast(format!("Not moved: {e}")),
        });
    }
}
