//! Music, the old Listen page grown into a player (plan P3): the songs table (all records, a
//! playlist, a search), Listen Now (what plays, big, and up next) and the player bar along
//! the bottom. Playing is the Desk's list in order (wo-deskcore player.rs): the same engine
//! as the booth, so the Auto DJ can take a record over.
use std::path::PathBuf;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Window, canvas, div, fill, img, point, prelude::*, px, rgb, rgba, size,
    uniform_list,
};
use lumen_ui::{
    controls::{placeholder, symbol},
    list,
    theme::*,
};
use wo_deskcore::{Record, Repeat, Snapshot};

use crate::{SharedDesk, WetOwl, lock};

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
    /// Onto deck A (0) or B (1) in the booth.
    Load(usize),
    /// Into the Auto DJ's hand queue.
    AutoDj,
    AddToPlaylist(i64),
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
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct TrackDo(pub Do);

impl WetOwl {
    pub fn on_track_do(&mut self, a: &TrackDo, _: &mut Window, cx: &mut Context<Self>) {
        let Some((i, rec)) = self.menu_target.clone() else { return };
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
            Do::AddToJam | Do::JamNext => {
                drop(d);
                self.add_to_jam(&rec, a.0 == Do::JamNext, cx);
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
            Do::PlayNext | Do::AddToQueue if d.player().is_none() => {
                // nothing in order yet: this one starts it
                d.play_list(self.page.title(), vec![rec], 0);
            }
            Do::PlayNext => d.list_play_next(rec),
            Do::AddToQueue => d.list_add(rec),
            Do::Load(slot) => d.load(slot, rec),
            Do::AutoDj => d.queue_add(rec),
            Do::AddToPlaylist(id) => d.add_to_playlist(id, &rec),
        }
        cx.notify();
    }

    /// The track menu on row `i` of the open shelf (right-click), at `at`.
    fn track_menu(&mut self, i: usize, rec: Record, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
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
        let playlists = lock(&self.desk).library().playlists.clone();
        let fav = self.lib.favs.contains(&rec.id);
        let house = rec.id > 0;
        let (album, artist) = (!rec.tags.album.is_empty(), !rec.artist.is_empty());
        let rec_id = rec.id;
        self.menu_target = Some((row.unwrap_or(usize::MAX), rec));
        let mut items = vec![
            Item::new("Play", TrackDo(Do::PlayNow)).key("Enter"),
            Item::new("Play Next", TrackDo(Do::PlayNext)),
            Item::new("Add to Queue", TrackDo(Do::AddToQueue)),
        ];
        if self.link.jam.is_some() && house {
            items.push(Item::new("Add to Jam", TrackDo(Do::AddToJam)));
            items.push(Item::new("Play Next in Jam", TrackDo(Do::JamNext)));
        }
        items.extend([
            Item::Separator,
            Item::new(if fav { "Remove from Favourites" } else { "Add to Favourites" }, TrackDo(Do::Fav)).enabled(house),
            Item::new("Start Station", TrackDo(Do::Station)).enabled(house),
            Item::new("Go to Album", TrackDo(Do::GoAlbum)).enabled(album),
            Item::new("Go to Artist", TrackDo(Do::GoArtist)).enabled(artist),
            if self.dl.kept(rec_id) { Item::new("Remove Download", TrackDo(Do::RemoveDownload)) } else { Item::new("Download", TrackDo(Do::Download)).enabled(house) },
            Item::Separator,
            Item::new("Load to Deck A", TrackDo(Do::Load(0))),
            Item::new("Load to Deck B", TrackDo(Do::Load(1))),
            Item::new("Hand to the Auto DJ", TrackDo(Do::AutoDj)),
        ]);
        if house && !playlists.is_empty() {
            items.push(Item::Separator);
            for p in playlists.iter().filter(|p| p.kind.as_deref() != Some("station") && Some(p.id) != playlist).take(10) {
                items.push(Item::new(format!("Add to “{}”", p.name), TrackDo(Do::AddToPlaylist(p.id))));
            }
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
pub const BAR_H: f32 = 76.;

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
pub fn songs(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let (n, total, loading, error) = {
        let d = lock(&this.desk);
        let l = d.library();
        (l.rows.len(), l.total, l.loading, l.error.clone())
    };
    if n == 0 {
        return placeholder(if loading {
            "Loading…".to_string()
        } else if let Some(e) = error {
            e
        } else {
            "No songs here — sign in to the house in Settings".to_string()
        });
    }
    let playing = snap.player.as_ref().map(|p| p.record.id);
    let header = list::header()
        .child(list::header_cell("h-title", "Title", None).flex_1().pl(px(44.)))
        .child(list::header_cell("h-artist", "Artist", None).w(px(COL_ARTIST)))
        .child(list::header_cell("h-bpm", "BPM", None).w(px(COL_BPM)).justify_end())
        .child(list::header_cell("h-key", "Key", None).w(px(COL_KEY)))
        .child(list::header_cell("h-time", "Time", None).w(px(COL_TIME)).justify_end());
    let rows = uniform_list(
        "songs",
        n,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, window, cx| {
            let active = window.is_window_active();
            let g = list::glide(window, "songs", this.selected);
            let list_id = match &this.page {
                crate::Page::Playlist { id, .. } => Some(*id),
                _ => None,
            };
            let recs: Vec<Record> = {
                let mut d = lock(&this.desk);
                // near the end: ask the house for more
                if range.end + 60 > d.library().rows.len() && (d.library().rows.len() as i64) < total {
                    d.more_rows();
                }
                let rows = &d.library().rows;
                range.clone().filter_map(|i| rows.get(i).cloned()).collect()
            };
            recs.into_iter()
                .zip(range)
                .map(|(r, i)| {
                    let sel = this.selected == Some(i);
                    let now = playing == Some(r.id);
                    let dim = !r.playable();
                    list::glide_row(&g, i, sel, active, i % 2 == 1)
                        .px(px(10.))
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
                        .child(div().flex_1().min_w_0().px(px(6.)).truncate().when(now && !sel, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .child(list::cell(COL_ARTIST, sel).child(r.artist.clone()))
                        .child(list::cell(COL_BPM, sel).flex().justify_end().child(if r.bpm > 0.0 { format!("{:.0}", r.bpm) } else { String::new() }))
                        .child(list::cell(COL_KEY, sel).child(r.key.clone()))
                        .child(list::cell(COL_TIME, sel).flex().justify_end().child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                        .when(r.playable(), |row| {
                            let rec = r.clone();
                            row.on_drag(Dragged(rec), |d: &Dragged, _, _, cx| cx.new(|_| d.clone()))
                        })
                        // a playlist's songs: dragged to another row, moved there
                        .when_some(list_id, |row, pid| {
                            row.drag_over::<Dragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent))).on_drop(cx.listener(move |this, dr: &Dragged, _, cx| this.move_row(pid, dr.0.id, i, cx)))
                        })
                        .on_mouse_down(MouseButton::Right, {
                            let r = r.clone();
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| this.track_menu(i, r.clone(), e.position, window, cx))
                        })
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            this.selected = Some(i);
                            if e.click_count() >= 2 {
                                play_from(this, i);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect()
        }),
    )
    .track_scroll(&this.songs_scroll)
    .flex_1()
    .px(px(10.));
    let head = list_head(this, cx);
    div().size_full().flex().flex_col().child(head).child(header).child(rows).into_any_element()
}

/// A list page's head: four covers, its name, how many songs, Play and Shuffle; a playlist's
/// ⋯ (rename, delete).
fn list_head(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> AnyElement {
    let (recs, total): (Vec<Record>, i64) = {
        let d = lock(&this.desk);
        let l = d.library();
        (l.rows.iter().filter(|r| r.cover).take(4).cloned().collect(), l.total)
    };
    let mut tiles = vec![];
    for r in &recs {
        let p = this.covers.get(&mut lock(&this.desk), r);
        tiles.push(cover(p, r, 60., 0.));
    }
    let art = if tiles.len() == 4 {
        div().size(px(120.)).rounded(px(10.)).overflow_hidden().flex().flex_wrap().children(tiles).into_any_element()
    } else if let Some(r) = recs.first() {
        let p = this.covers.get(&mut lock(&this.desk), r);
        cover(p, r, 120., 10.)
    } else {
        cover(None, &crate::library::cover_record(0), 120., 10.)
    };
    let (kind, playlist) = match &this.page {
        crate::Page::Playlist { id, name } => ("PLAYLIST", Some((*id, name.clone()))),
        crate::Page::SearchSongs(_) => ("SEARCH", None),
        _ => ("LIBRARY", None),
    };
    let title = this.page.title();
    let shuffle_name = title.clone();
    div()
        .flex()
        .items_end()
        .gap(px(20.))
        .px(px(24.))
        .pt(px(20.))
        .pb(px(14.))
        .child(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().text_size(px(11.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(pal().text_dim)).child(kind))
                .child(div().truncate().text_size(px(26.)).font_weight(gpui::FontWeight::BOLD).child(title))
                .child(div().text_size(px(13.)).text_color(rgb(pal().text_dim)).child(format!("{total} songs")))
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
                            let rows = lock(&this.desk).library().rows.clone();
                            this.play_records(shuffle_name.clone(), rows, 0, true, cx);
                        })))
                        .child(crate::library::big_button("lh-download", "folder-download", "Download", false).on_click(cx.listener(|this, _, _, cx| {
                            let rows = lock(&this.desk).library().rows.clone();
                            this.download(&rows);
                            cx.notify();
                        })))
                        .when_some(playlist, |d, (id, name)| {
                            d.child(
                                lumen_ui::controls::capsule("lh-more")
                                    .w(px(32.))
                                    .justify_center()
                                    .tooltip(lumen_ui::controls::tip("More"))
                                    .child(symbol("view-more", 14., pal().text))
                                    .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| crate::playlists::menu(id, &name, e.position, window, cx)),
                            )
                        }),
                ),
        )
        .into_any_element()
}

/// The open shelf played in order from row `i`.
/// Plays the open shelf from row `i` (Enter, double-click).
pub fn play_row(this: &mut WetOwl, i: usize) {
    play_from(this, i)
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
    d.play_list(name, rows, i);
}

/// A round transport button with a symbol; `on` tints it (shuffle, repeat).
fn transport(id: &'static str, sym: &str, sz: f32, on: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(sz + 14.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .hover(|d| d.bg(rgba(pal().hover)))
        .active(|d| d.bg(rgba(pal().pressed)))
        .child(symbol(sym, sz, if on { pal().accent } else { pal().text }))
}

thread_local! {
    /// The slider the left button went down on, held while it is dragged.
    static HELD: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// A thin slider: the track, `frac` filled; a press or a drag sets it (`set` gets 0..1).
pub(crate) fn slider(id: &'static str, frac: f32, set: impl Fn(f32) + Clone + 'static) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
            let h = px(4.);
            let y = bounds.origin.y + (bounds.size.height - h) / 2.;
            let track = Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, h));
            let mut dim: Hsla = rgba(pal().pressed).into();
            dim.a = dim.a.max(0.12);
            window.paint_quad(fill(track, dim).corner_radii(px(2.)));
            let f = frac.clamp(0., 1.);
            let done = Bounds::new(track.origin, size(bounds.size.width * f, h));
            window.paint_quad(fill(done, rgb(pal().text)).corner_radii(px(2.)));
            if HELD.get() == Some(id) {
                let r = px(6.);
                let c = point(bounds.origin.x + bounds.size.width * f - r, bounds.origin.y + bounds.size.height / 2. - r);
                window.paint_quad(fill(Bounds::new(c, size(r * 2., r * 2.)), rgb(pal().text)).corner_radii(r));
            }
            let at = move |x: Pixels| (f32::from(x - bounds.origin.x) / f32::from(bounds.size.width)).clamp(0., 1.);
            let down = set.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && bounds.contains(&e.position) {
                    HELD.set(Some(id));
                    down(at(e.position.x));
                    window.refresh();
                }
            });
            let moved = set.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && HELD.get() == Some(id) {
                    if e.pressed_button == Some(MouseButton::Left) {
                        moved(at(e.position.x));
                    } else {
                        HELD.set(None);
                    }
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
                if phase.bubble() && e.button == MouseButton::Left && HELD.get() == Some(id) {
                    HELD.set(None);
                    window.refresh();
                }
            });
        },
    )
    .h(px(14.))
}

/// The scrubber: what has played filled; a press or a drag seeks there.
fn scrubber(desk: SharedDesk, frac: f32) -> impl IntoElement {
    slider("scrub", frac, move |f| {
        let mut d = lock(&desk);
        if let Some(p) = d.player() {
            d.list_seek(p.length * f as f64);
        }
    })
    .flex_1()
}

/// The volume: the master level (0..1 of its range shown linear).
fn volume(desk: SharedDesk, level: f32) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(symbol(if level <= 0.001 { "audio-volume-muted" } else { "audio-volume-high" }, 14., pal().text_dim))
        .child(slider("volume", level, move |f| lock(&desk).set_master_level(f)).w(px(96.)))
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

/// The crossfade menu under the player bar's right: none (gapless) to 12 s.
fn fade_menu(now: f64, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    use lumen_ui::menu::Item;
    let items = [0u8, 2, 4, 6, 8, 10, 12]
        .into_iter()
        .map(|s| Item::new(if s == 0 { "No crossfade (gapless)".to_string() } else { format!("{s} s") }, SetFade(s)).checked((now - s as f64).abs() < 0.5))
        .collect();
    lumen_ui::menu::open(window, at, items, cx);
}

/// The player bar: the record, the transport and the scrubber, the crossfade.
pub fn player_bar(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let base = div().flex_none().h(px(BAR_H)).flex().items_center().gap(px(16.)).px(px(14.)).border_t_1().border_color(rgba(pal().hairline));
    let Some(p) = snap.player.clone() else {
        return base.text_color(rgb(pal().text_dim)).text_size(px(12.)).child("Not playing").into_any_element();
    };
    let path = this.covers.get(&mut lock(&this.desk), &p.record);
    let frac = if p.length > 0.0 { (p.position / p.length) as f32 } else { 0.0 };
    let repeat_sym = if p.repeat == Repeat::One { "media-playlist-repeat-song" } else { "media-playlist-repeat" };
    let fav = this.lib.favs.contains(&p.record.id);
    let rid = p.record.id;
    let on_now = this.page == crate::Page::NowPlaying;
    base.child(
        div()
            .w(px(280.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .id("bar-now")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(4.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(pal().hover)))
                    .tooltip(lumen_ui::controls::tip(if on_now { "Back" } else { "Now Playing" }))
                    .child(cover(path, &p.record, 48., 6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().truncate().font_weight(gpui::FontWeight::MEDIUM).child(p.record.title.clone()))
                            .child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(p.record.artist.clone())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let to = if on_now { this.back_page.clone().unwrap_or(crate::Page::ListenNow) } else { crate::Page::NowPlaying };
                        this.set_page(to, cx);
                    })),
            )
            .when(rid > 0, |d| {
                d.child(div().id("bar-heart").flex_none().cursor_pointer().child(crate::library::heart(fav, 16.)).on_click(cx.listener(move |this, _, _, cx| this.toggle_fav(rid, cx))))
            }),
    )
    .child(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(transport("shuffle", "media-playlist-shuffle", 15., p.shuffle).on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).list_set_shuffle(!p.shuffle);
                        cx.notify();
                    })))
                    .child(transport("back", "media-skip-backward", 18., false).on_click(cx.listener(|this, _, _, cx| this.t_back(cx))))
                    .child(transport("play", if p.playing { "media-playback-pause" } else { "media-playback-start" }, 24., false).on_click(cx.listener(|this, _, _, cx| this.t_toggle(cx))))
                    .child(transport("next", "media-skip-forward", 18., false).on_click(cx.listener(|this, _, _, cx| this.t_next(cx))))
                    .child(transport("repeat", repeat_sym, 15., p.repeat != Repeat::Off).on_click(cx.listener(move |this, _, _, cx| {
                        let next = match p.repeat {
                            Repeat::Off => Repeat::All,
                            Repeat::All => Repeat::One,
                            Repeat::One => Repeat::Off,
                        };
                        lock(&this.desk).list_set_repeat(next);
                        cx.notify();
                    }))),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(560.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .text_color(rgb(pal().text_dim))
                    .child(div().w(px(38.)).flex().justify_end().child(mmss(p.position)))
                    .child(scrubber(this.desk.clone(), frac))
                    .child(div().w(px(38.)).child(mmss(p.length))),
            ),
    )
    .child(
        div()
            .w(px(280.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(14.))
            .child(
                div()
                    .id("fade")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(pal().text_dim))
                    .hover(|d| d.bg(rgba(pal().hover)))
                    .child(if p.fade > 0.0 { format!("Crossfade {:.0} s", p.fade) } else { "Gapless".into() })
                    .on_mouse_down(MouseButton::Left, {
                        let fade = p.fade;
                        move |e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            fade_menu(fade, e.position, window, cx)
                        }
                    }),
            )
            .child(transport("bar-lyrics", "lyrics", 15., on_now && this.now.side == crate::nowplaying::Side::Lyrics).on_click(cx.listener(|this, _, _, cx| this.show_now(crate::nowplaying::Side::Lyrics, cx))))
            .child(transport("bar-queue", "view-list", 15., on_now && this.now.side == crate::nowplaying::Side::UpNext).on_click(cx.listener(|this, _, _, cx| this.show_now(crate::nowplaying::Side::UpNext, cx))))
            .child(transport("bar-eq", "equalizer", 15., this.page == crate::Page::Equalizer || lock(&this.desk).audio_view().prefs.eq_on).tooltip(lumen_ui::controls::tip("Equalizer")).on_click(cx.listener(|this, _, _, cx| {
                let to = if this.page == crate::Page::Equalizer { this.back_page.clone().unwrap_or(crate::Page::ListenNow) } else { crate::Page::Equalizer };
                this.set_page(to, cx);
            })))
            .child(transport("bar-devices", "airplay", 15., this.link.devices_open || this.link.jam.is_some()).tooltip(lumen_ui::controls::tip("Devices")).on_click(cx.listener(|this, _, _, cx| this.toggle_devices(cx))))
            .child(volume(this.desk.clone(), snap.master_level)),
    )
    .into_any_element()
}

impl WetOwl {
    /// Now Playing with its words or up next (again: back where it was).
    fn show_now(&mut self, side: crate::nowplaying::Side, cx: &mut Context<Self>) {
        if self.page == crate::Page::NowPlaying && self.now.side == side {
            let to = self.back_page.clone().unwrap_or(crate::Page::ListenNow);
            return self.set_page(to, cx);
        }
        self.now.side = side;
        self.set_page(crate::Page::NowPlaying, cx);
    }
}

impl WetOwl {
    /// Record `rid` of playlist `pid` moved to row `to` (dropped there): the house moves it,
    /// the list asked again.
    fn move_row(&mut self, pid: i64, rid: i64, to: usize, cx: &mut Context<Self>) {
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
