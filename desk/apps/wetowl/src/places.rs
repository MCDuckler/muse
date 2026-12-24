//! The things opened and played from (a playlist, an album, an artist, a made or a smart
//! list): each can be played whole from anywhere, and the ones played lately are kept (in
//! app.json) for Home's shortcuts.
use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::menu::Item;
use lumen_ui::theme::pal;
use wo_deskcore::Record;
use wo_deskcore::listens::Source;

use crate::library::dim;
use crate::{Page, WetOwl, lock};

/// A thing played from lately, and the record whose cover stands for it.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub page: Page,
    pub cover: Option<i64>,
}

/// As many as are kept.
const MOST: usize = 24;

/// Whether `page` is a thing that plays as a whole.
pub fn is_place(page: &Page) -> bool {
    matches!(page, Page::Playlist { .. } | Page::Album { .. } | Page::Artist { .. } | Page::Made { .. } | Page::Smart { .. })
}

/// The same thing, whatever it is called now.
pub fn same(a: &Page, b: &Page) -> bool {
    match (a, b) {
        (Page::Playlist { id: x, .. }, Page::Playlist { id: y, .. }) => x == y,
        (Page::Made { slug: x, .. }, Page::Made { slug: y, .. }) => x == y,
        (Page::Smart { id: x, .. }, Page::Smart { id: y, .. }) => x == y,
        _ => a == b,
    }
}

fn to_json(p: &Place) -> Option<serde_json::Value> {
    let (kind, id, name, artist) = match &p.page {
        Page::Playlist { id, name } => ("playlist", id.to_string(), name.clone(), String::new()),
        Page::Album { name, artist } => ("album", String::new(), name.clone(), artist.clone()),
        Page::Artist { name } => ("artist", String::new(), name.clone(), String::new()),
        Page::Made { slug, name } => ("made", slug.clone(), name.clone(), String::new()),
        Page::Smart { id, name } => ("smart", id.clone(), name.clone(), String::new()),
        _ => return None,
    };
    Some(serde_json::json!({ "kind": kind, "id": id, "name": name, "artist": artist, "cover": p.cover }))
}

fn from_json(v: &serde_json::Value) -> Option<Place> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    let page = match s("kind").as_str() {
        "playlist" => Page::Playlist { id: s("id").parse().ok()?, name: s("name") },
        "album" => Page::Album { name: s("name"), artist: s("artist") },
        "artist" => Page::Artist { name: s("name") },
        "made" => Page::Made { slug: s("id"), name: s("name") },
        "smart" => Page::Smart { id: s("id"), name: s("name") },
        _ => return None,
    };
    Some(Place { page, cover: v.get("cover").and_then(|c| c.as_i64()) })
}

/// The places kept, the last played from first.
pub fn saved() -> Vec<Place> {
    kept("places")
}

/// The albums, artists and lists pinned in the sidebar on this computer (a playlist's pin
/// is the house's).
pub fn saved_pins() -> Vec<Place> {
    kept("pins")
}

fn kept(key: &str) -> Vec<Place> {
    crate::prefs::value(key).and_then(|v| v.as_array().map(|a| a.iter().filter_map(from_json).collect())).unwrap_or_default()
}

/// `place` put first, once.
fn put_first(all: &mut Vec<Place>, place: Place) {
    all.retain(|p| !same(&p.page, &place.page));
    all.insert(0, place);
    all.truncate(MOST);
}

impl WetOwl {
    /// `page` was played from: first among Home's recent ones.
    pub fn remember(&mut self, page: &Page, recs: &[Record]) {
        if !is_place(page) || self.places.first().is_some_and(|p| p.page == *page) {
            return;
        }
        let cover = recs.iter().find(|r| r.cover && r.id > 0).map(|r| r.id);
        put_first(&mut self.places, Place { page: page.clone(), cover });
        crate::prefs::set_value("places", self.places.iter().filter_map(to_json).collect());
    }

    /// Plays `page` (a playlist, an album, an artist, a made or a smart list) whole, from
    /// its first song, wherever it was asked.
    pub fn play_page(&mut self, page: Page, shuffle: bool, cx: &mut Context<Self>) {
        let name = page.title();
        self.with_place(page, cx, move |this, page, recs, source, _| {
            this.remember(&page, &recs);
            this.play_from_source(name, recs, 0, shuffle, source);
        });
    }

    /// `page`'s songs (asked of the house, a made list's at hand), given to `then` with what
    /// its plays are told as; said when there are none.
    fn with_place(&mut self, page: Page, cx: &mut Context<Self>, then: impl FnOnce(&mut WetOwl, Page, Vec<Record>, Source, &mut Context<WetOwl>) + 'static) {
        if let Page::Made { slug, .. } = &page {
            match self.made(slug) {
                Some(m) => {
                    then(self, page, m.recs.clone(), m.source(), cx);
                    cx.notify();
                }
                None => self.toast(format!("“{}” is not made any more", page.title())),
            }
            return;
        }
        let what = page.clone();
        let asked = self.ask_house_cx(
            cx,
            move |h| {
                let none = None::<String>;
                Ok(match &what {
                    Page::Playlist { id, .. } => {
                        let p = h.playlist(*id)?;
                        let source = match &p.station {
                            Some(s) => Source::new("station", Some(s.id)),
                            None => Source::new("playlist", Some(id)),
                        };
                        (p.items, source)
                    }
                    Page::Album { name, artist } => (h.album_tracks(name, (!artist.is_empty()).then_some(artist.as_str()))?, Source::new("album", Some(format!("{artist} — {name}")))),
                    Page::Artist { name } => (h.artist_tracks(name)?, Source::new("artist", Some(name))),
                    Page::Smart { id, .. } => (h.smart_list(id)?, Source::new("smart", Some(id))),
                    _ => (vec![], Source::new("player", none)),
                })
            },
            move |this, r, cx| match r {
                Ok((tracks, source)) => {
                    let recs: Vec<Record> = tracks.iter().map(Record::from_house).collect();
                    if !recs.iter().any(Record::playable) {
                        return this.toast(format!("Nothing in “{}” plays yet", page.title()));
                    }
                    then(this, page, recs, source, cx);
                }
                Err(e) => this.toast(format!("Could not read “{}”: {e}", page.title())),
            },
        );
        if !asked {
            self.toast("Sign in to the house first");
        }
    }

    /// `recs` after what plays (`next`) or at the end of Up Next: the list's while one plays
    /// in order, the Auto DJ's queue while the booth mixes; with nothing on they start.
    pub fn queue_records(&mut self, name: String, recs: Vec<Record>, next: bool) {
        let recs: Vec<Record> = recs.into_iter().filter(Record::playable).collect();
        let n = recs.len();
        if n == 0 {
            return;
        }
        let mut d = lock(&self.desk);
        if d.player().is_some() {
            // (Play Nexts land after the ones already there: in order, one by one)
            for r in recs {
                if next { d.list_play_next(r) } else { d.list_add(r) }
            }
        } else if d.snapshot().decks.iter().any(|k| k.playing) {
            if next {
                recs.into_iter().rev().for_each(|r| d.queue_next(r));
            } else {
                recs.into_iter().for_each(|r| d.queue_add(r));
            }
        } else {
            return d.play_list(name, recs, 0);
        }
        drop(d);
        let what = crate::library::count(n as i64, "song");
        self.toast(if next { format!("{what} up next") } else { format!("{what} added to Up Next") });
    }

    pub fn pinned(&self, page: &Page) -> bool {
        match page {
            Page::Playlist { id, .. } => lock(&self.desk).library().playlists.iter().any(|p| p.id == *id && p.pinned == Some(true)),
            p => self.pins.iter().any(|x| same(&x.page, p)),
        }
    }

    /// What can be done with any playlist, album, artist or list, wherever it shows.
    pub fn place_items(&mut self, page: &Page, cover: Option<i64>) -> Vec<Item> {
        self.place_target = Some(Place { page: page.clone(), cover });
        let pinned = self.pinned(page);
        let mut lists: Vec<_> = lock(&self.desk).library().playlists.iter().filter(|p| takes_songs(p) && !matches!(page, Page::Playlist { id, .. } if *id == p.id)).cloned().collect();
        lists.sort_by(|a, b| b.last_opened_at.cmp(&a.last_opened_at));
        let lists = lists.into_iter().take(20).map(|p| Item::new(p.name, PlaceDo(PlaceOp::ToPlaylist(p.id)))).collect();
        let mut items = vec![
            Item::new("Play", PlaceDo(PlaceOp::Play)),
            Item::new("Shuffle", PlaceDo(PlaceOp::Shuffle)),
            Item::new("Play Next", PlaceDo(PlaceOp::PlayNext)),
            Item::new("Add to Up Next", PlaceDo(PlaceOp::AddToQueue)),
            Item::Separator,
            Item::new(if pinned { "Unpin" } else { "Pin to the Sidebar" }, PlaceDo(PlaceOp::Pin(!pinned))),
            Item::sub("Add to Playlist", lists),
            Item::new("Download", PlaceDo(PlaceOp::Download)),
        ];
        if let Page::Made { slug, .. } = page
            && !self.lib.made_kept.contains_key(slug)
        {
            items.push(Item::new("Save as Playlist", PlaceDo(PlaceOp::Save)));
        }
        if let Page::Album { artist, .. } = page
            && !artist.is_empty()
        {
            items.extend([Item::Separator, Item::new("Go to Artist", PlaceDo(PlaceOp::GoArtist))]);
        }
        items
    }

    /// The menu of `page`, at `at` (a playlist's has its own rows under the common ones).
    pub fn place_menu(&mut self, page: Page, cover: Option<i64>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Page::Playlist { id, name } = page {
            return self.on_pl_do(&crate::playlists::PlDo(crate::playlists::PlOp::Menu(id, name, at)), window, cx);
        }
        let items = self.place_items(&page, cover);
        lumen_ui::menu::open(window, at, items, cx);
    }

    pub fn on_place_do(&mut self, a: &PlaceDo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Place { page, cover }) = self.place_target.clone() else { return };
        let name = page.title();
        match a.0 {
            PlaceOp::Play => self.play_page(page, false, cx),
            PlaceOp::Shuffle => self.play_page(page, true, cx),
            PlaceOp::PlayNext => self.with_place(page, cx, move |this, _, recs, _, _| this.queue_records(name, recs, true)),
            PlaceOp::AddToQueue => self.with_place(page, cx, move |this, _, recs, _, _| this.queue_records(name, recs, false)),
            PlaceOp::Download => self.with_place(page, cx, |this, _, recs, _, _| this.download(&recs)),
            PlaceOp::ToPlaylist(pid) => self.with_place(page, cx, move |this, _, recs, _, cx| this.add_records(pid, &recs, cx)),
            PlaceOp::Pin(on) => match page {
                Page::Playlist { id, .. } => self.on_pl_do(&crate::playlists::PlDo(crate::playlists::PlOp::Pin(id, on)), window, cx),
                page => {
                    self.pins.retain(|p| !same(&p.page, &page));
                    if on {
                        self.pins.push(Place { page, cover });
                    }
                    crate::prefs::set_value("pins", self.pins.iter().filter_map(to_json).collect());
                }
            },
            PlaceOp::Save => {
                if let Page::Made { slug, .. } = &page
                    && let Some(m) = self.made(slug)
                {
                    self.keep_made(&m, cx);
                }
            }
            PlaceOp::GoArtist => {
                if let Page::Album { artist, .. } = page {
                    self.set_page(Page::Artist { name: artist }, cx);
                }
            }
        }
        cx.notify();
    }

    /// `recs` put on playlist `pid`.
    pub fn add_records(&mut self, pid: i64, recs: &[Record], cx: &mut Context<Self>) {
        let ids: Vec<i64> = recs.iter().map(|r| r.id).filter(|&id| id > 0).collect();
        let what = crate::library::count(ids.len() as i64, "song");
        let name = lock(&self.desk).library().playlists.iter().find(|p| p.id == pid).map(|p| p.name.clone()).unwrap_or_default();
        self.ask_house(cx, move |h| h.add_to_playlist(pid, &ids), move |this, r| {
            match r {
                Ok(_) => this.toast(format!("{what} added to “{name}”")),
                Err(e) => this.toast(format!("Not added: {e}")),
            }
            lock(&this.desk).refresh_playlists();
        });
    }
}

/// Songs can be added to `p`: one of this person's own (not a station, nor the mirror of a
/// list on another service, unless that may be changed from here).
pub fn takes_songs(p: &wo_house::PlaylistSummary) -> bool {
    p.owner_name.is_none() && (p.both_ways || matches!(p.kind.as_deref(), None | Some("local" | "favourites")))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PlaceOp {
    Play,
    Shuffle,
    PlayNext,
    AddToQueue,
    Pin(bool),
    ToPlaylist(i64),
    Download,
    Save,
    GoArtist,
}

/// A row of the menu of the thing it was opened on (WetOwl::place_target).
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct PlaceDo(pub PlaceOp);

/// A right click on anything that stands for `page`: its menu.
pub fn menu_on(page: Page, cover: Option<i64>, cx: &mut Context<WetOwl>) -> impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |this, e: &MouseDownEvent, window, cx| this.place_menu(page.clone(), cover, e.position, window, cx))
}

/// A card: one thing to open — its cover (Play on it under the pointer), its name, a word
/// under it; a right click is its menu. `round`: an artist's.
pub fn place_card(id: SharedString, art: AnyElement, page: Page, cover: Option<i64>, sub: String, w: f32, round: bool, cx: &mut Context<WetOwl>) -> AnyElement {
    let (side, to) = (w - 12., page.clone());
    let r = if round { side / 2. } else { 8. };
    let at = if round { side * 0.06 } else { 8. };
    div()
        .id(id.clone())
        .group("card")
        .w(px(w))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(6.))
        .cursor_pointer()
        .child(
            div()
                .relative()
                .mb(px(6.))
                .rounded(px(r))
                .shadow_sm()
                .group_hover("card", |s| s.shadow_lg())
                .child(art)
                .child(div().absolute().right(px(at)).bottom(px(at)).child(hover_play(format!("{id}-play").into(), "card", 38., page.clone(), cx))),
        )
        .child(div().truncate().when(round, |d| d.text_center()).text_size(px(13.)).font_weight(gpui::FontWeight::MEDIUM).child(page.title()))
        .child(dim(sub, 12.).truncate().when(round, |d| d.text_center()))
        .on_click(cx.listener(move |this, _, _, cx| this.set_page(to.clone(), cx)))
        .on_mouse_down(MouseButton::Right, menu_on(page, cover, cx))
        .into_any_element()
}

/// The round Play that comes up over a card or a tile under the pointer (`group`, the
/// card's hover group): what it opens, played whole.
pub fn hover_play(id: SharedString, group: &'static str, side: f32, page: Page, cx: &mut Context<WetOwl>) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(side))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(pal().accent))
        .shadow_md()
        .invisible()
        .group_hover(group, |s| s.visible())
        .hover(|s| s.opacity(0.88))
        .cursor_pointer()
        .tooltip(tip(format!("Play “{}”", page.title())))
        .child(symbol("media-playback-start", side * 0.42, 0xffffff))
        // (the card under it opens on a click: not on this one)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.play_page(page.clone(), false, cx);
        }))
}

/// A tile's cover's side and its corners.
pub const TILE_ART: (f32, f32) = (44., 6.);

/// A tile: one thing to open in one line (its cover, its name, a word under it), Play at
/// its end under the pointer.
pub fn tile(id: SharedString, art: AnyElement, page: Page, cover: Option<i64>, sub: String, w: f32, cx: &mut Context<WetOwl>) -> Stateful<gpui::Div> {
    let on = page.clone();
    let title = page.title();
    div()
        .id(id.clone())
        .group("tile")
        .flex_none()
        .w(px(w))
        .h(px(56.))
        .flex()
        .items_center()
        .relative()
        .gap(px(10.))
        .pl(px(6.))
        .pr(px(10.))
        .rounded(px(10.))
        .bg(rgba(pal().hover))
        .hover(|d| d.bg(rgba(pal().pressed)))
        .cursor_pointer()
        .child(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().text_size(px(13.)).font_weight(gpui::FontWeight::MEDIUM).child(title))
                .when(!sub.is_empty(), |d| d.child(dim(sub, 11.).truncate())),
        )
        .child(div().absolute().right(px(10.)).top(px(13.)).child(hover_play(format!("{id}-play").into(), "tile", 30., page.clone(), cx)))
        .on_mouse_down(MouseButton::Right, menu_on(page, cover, cx))
        .on_click(cx.listener(move |this, _, _, cx| this.set_page(on.clone(), cx)))
}

/// How many columns of at least `min` px fit in `w` with `gap` between, and each one's width.
pub fn columns(w: f32, min: f32, gap: f32, most: usize) -> (usize, f32) {
    let n = (((w + gap) / (min + gap)) as usize).clamp(1, most);
    (n, ((w - gap * (n as f32 - 1.)) / n as f32).floor())
}

impl WetOwl {
    /// The width a page of music has inside its margins (`margin` each side).
    pub fn page_w(&self, margin: f32) -> f32 {
        let side = if self.sidebar_shown() { lumen_ui::theme::SIDEBAR_W + lumen_ui::theme::INSET } else { 0. };
        (self.win_w - side - 2. * lumen_ui::theme::INSET - 2. * margin).max(240.)
    }

    /// A playlist's face, small or large: as the house draws it, else a symbol on its colour.
    pub fn playlist_face(&mut self, p: &wo_house::PlaylistSummary, side: f32, radius: f32, large: bool) -> AnyElement {
        let path = {
            let d = lock(&self.desk);
            (if large { p.cover_large() } else { p.cover_small() }).and_then(|u| self.covers.url(&d, &u))
        };
        match path {
            Some(path) => gpui::img(path).flex_none().size(px(side)).rounded(px(radius)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => symbol_face(if p.kind.as_deref() == Some("station") { "radio" } else { "view-queue" }, side, radius),
        }
    }
}

/// A square with a symbol, where there is no cover.
pub fn symbol_face(sym: &str, side: f32, radius: f32) -> AnyElement {
    div()
        .flex_none()
        .size(px(side))
        .rounded(px(radius))
        .bg(rgba(pal().pressed))
        .flex()
        .items_center()
        .justify_center()
        .child(symbol(sym, side * 0.4, pal().accent))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(n: &str) -> Place {
        Place { page: Page::Album { name: n.into(), artist: "A".into() }, cover: Some(7) }
    }

    #[test]
    fn a_place_comes_back_from_json_as_it_was() {
        let all = [
            album("B"),
            Place { page: Page::Playlist { id: 12, name: "Zum Auflegen".into() }, cover: None },
            Place { page: Page::Artist { name: "Bicep".into() }, cover: Some(3) },
            Place { page: Page::Made { slug: "daily:1".into(), name: "Daily mix 1".into() }, cover: Some(3) },
            Place { page: Page::Smart { id: "never".into(), name: "Never Played".into() }, cover: None },
        ];
        for p in all {
            assert_eq!(from_json(&to_json(&p).unwrap()), Some(p));
        }
        assert!(to_json(&Place { page: Page::Songs, cover: None }).is_none());
    }

    #[test]
    fn played_again_a_place_moves_to_the_front_once() {
        let mut all = vec![];
        for n in ["a", "b", "c", "a"] {
            put_first(&mut all, album(n));
        }
        assert_eq!(all, [album("a"), album("c"), album("b")]);
        // renamed meanwhile: still the same playlist
        let pl = |name: &str| Place { page: Page::Playlist { id: 1, name: name.into() }, cover: None };
        put_first(&mut all, pl("old"));
        put_first(&mut all, pl("new"));
        assert_eq!(all.len(), 4);
        assert_eq!(all[0], pl("new"));
        for n in 0..40 {
            put_first(&mut all, album(&n.to_string()));
        }
        assert_eq!(all.len(), MOST);
    }

    #[test]
    fn columns_fill_the_width() {
        assert_eq!(columns(1000., 240., 12., 4), (4, 241.));
        assert_eq!(columns(500., 240., 12., 4), (2, 244.));
        assert_eq!(columns(100., 240., 12., 4).0, 1);
        assert_eq!(columns(3000., 240., 12., 4).0, 4);
    }
}
