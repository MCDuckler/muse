//! Home: what is yours and near, in five blocks at most, each of another kind — going on
//! with the last queue, shortcuts to what you play, the lists made for you, the songs
//! played lately (as rows), the albums that came in last. What is new to you is Discover's.
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::round_button;
use lumen_ui::theme::pal;
use wo_deskcore::listens::Source;
use wo_deskcore::{Record, Snapshot};
use wo_house::PlaylistSummary;

use crate::library::{Load, big_button, count, dim, empty_state, h1, h2};
use crate::places::{Place, columns, same, symbol_face, tile};
use crate::{Page, WetOwl, lock};

/// The page's side margin.
const M: f32 = 28.;

/// A block's head: its title, a word beside it and, where there is more to see, See All
/// (the title too leads there).
pub fn block_head(id: &'static str, title: &str, hint: &str, more: Option<fn(&mut WetOwl, &mut Context<WetOwl>)>, cx: &mut Context<WetOwl>) -> Div {
    let title = div().id(id).child(h2(title.to_owned()));
    div()
        .flex()
        .items_baseline()
        .gap(px(12.))
        .px(px(M))
        .child(match more {
            Some(go) => title.cursor_pointer().hover(|d| d.text_color(rgb(pal().accent))).on_click(cx.listener(move |this, _, _, cx| go(this, cx))),
            None => title,
        })
        .child(dim(hint.to_owned(), 12.).flex_1().min_w_0().truncate())
        .children(more.map(|go| {
            div()
                .id(SharedString::from(format!("{id}-all")))
                .flex_none()
                .text_size(px(13.))
                .text_color(rgb(pal().accent))
                .cursor_pointer()
                .hover(|d| d.opacity(0.8))
                .child("See All")
                .on_click(cx.listener(move |this, _, _, cx| go(this, cx)))
        }))
}

/// Home's shortcuts: the favourites, up to four pinned playlists and four other pins, then what was played from
/// and opened last, each thing once; `most` in all.
fn shortcuts(playlists: &[PlaylistSummary], pins: &[Place], places: &[Place], most: usize) -> Vec<Place> {
    let of = |p: &PlaylistSummary| Place { page: Page::Playlist { id: p.id, name: p.name.clone() }, cover: None };
    let fav = |p: &&PlaylistSummary| p.kind.as_deref() == Some("favourites") && p.items > 0;
    let here = |p: &&Place| match &p.page {
        Page::Playlist { id, .. } => playlists.iter().any(|l| l.id == *id),
        _ => true,
    };
    let mut opened: Vec<&PlaylistSummary> = playlists.iter().filter(|p| p.last_opened_at.is_some()).collect();
    opened.sort_by(|a, b| b.last_opened_at.cmp(&a.last_opened_at));
    let all = playlists
        .iter()
        .filter(fav)
        .map(of)
        .chain(playlists.iter().filter(|p| p.pinned == Some(true)).take(4).map(of))
        .chain(pins.iter().take(4).cloned())
        .chain(places.iter().filter(here).cloned())
        .chain(opened.into_iter().map(of));
    let mut out: Vec<Place> = vec![];
    for p in all {
        if out.len() < most && !out.iter().any(|o| same(&o.page, &p.page)) {
            out.push(p);
        }
    }
    out
}

/// A shortcut's cover (the tile's left end) and the word under its name.
fn face(this: &mut WetOwl, p: &Place, playlists: &[PlaylistSummary]) -> (AnyElement, Page, String) {
    let (side, r) = crate::places::TILE_ART;
    match &p.page {
        Page::Playlist { id, .. } => match playlists.iter().find(|l| l.id == *id).cloned() {
            // (by its name of today)
            Some(l) => {
                let what = if l.kind.as_deref() == Some("station") { "Station" } else { "Playlist" };
                (this.playlist_face(&l, side, r, false), Page::Playlist { id: l.id, name: l.name.clone() }, what.into())
            }
            None => (symbol_face("view-queue", side, r), p.page.clone(), "Playlist".into()),
        },
        Page::Made { slug, .. } => {
            let cover = this.made(slug).and_then(|m| m.recs.iter().find(|r| r.cover).map(|r| r.id)).or(p.cover);
            (this.id_cover(cover, side, r), p.page.clone(), "Made for You".into())
        }
        Page::Album { artist, .. } => (this.id_cover(p.cover, side, r), p.page.clone(), format!("Album · {artist}")),
        Page::Artist { .. } => (this.id_cover(p.cover, side, r), p.page.clone(), "Artist".into()),
        _ => (symbol_face("view-list", side, r), p.page.clone(), "Smart List".into()),
    }
}

/// Going on with the queue last played (while nothing plays: the toolbar shows what does).
fn go_on(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    if snap.player.is_some() || crate::toolbar::booth_mixing(snap) {
        return None;
    }
    this.want_queues(cx);
    let q = this.queue_ui.others.iter().find(|q| q.items > 0).cloned()?;
    let id = q.id;
    Some(
        div()
            .id("go-on")
            .mx(px(M))
            .h(px(56.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .bg(rgba((pal().accent << 8) | 0x22))
            .hover(|d| d.bg(rgba((pal().accent << 8) | 0x34)))
            .cursor_pointer()
            .child(round_button("go-on-play", "media-playback-start", 34., 14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("Continue “{}”", q.name)))
                    .child(dim(format!("{} · where you left it", count(q.items, "song")), 12.)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).take_queue(id);
                cx.notify();
            }))
            .into_any_element(),
    )
}

/// Songs as compact rows in up to three columns, `rows` deep; a click plays `recs` on from
/// there, as `name` (`source`: what its plays are told as). `whys`: why each is here.
#[allow(clippy::too_many_arguments)]
pub fn song_rows(this: &mut WetOwl, snap: &Snapshot, id: &'static str, name: &str, recs: &[Record], whys: &[String], rows: usize, source: Option<Source>, cx: &mut Context<WetOwl>) -> AnyElement {
    let playing = snap.player.as_ref().or(snap.booth_view.as_ref()).map(|p| p.record.id);
    let (cols, cw) = columns(this.page_w(M), 250., 14., 3);
    let mut grid = div().px(px(M - 6.)).flex().flex_wrap().gap_x(px(14.)).gap_y(px(2.));
    let all = std::rc::Rc::new(recs.to_vec());
    for (i, r) in recs.iter().take(cols * rows).enumerate() {
        let art = this.rec_cover(r, 40., 6.);
        let (all, r2, now, name, source) = (all.clone(), r.clone(), playing == Some(r.id), name.to_owned(), source.clone());
        let why = if this.fetching(r) { Some("Fetching…".to_string()) } else { whys.get(i).filter(|w| !w.is_empty()).cloned() };
        grid = grid.child(
            div()
                .id((id, i))
                .w(px(cw))
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(art)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(13.)).when(now, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .child(dim(r.artist.clone(), 12.).truncate())
                        .children(why.map(|w| div().truncate().text_size(px(11.)).text_color(rgb(pal().accent)).child(w))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !all[i].playable() {
                        return this.fetch_to_play(&all[i], cx);
                    }
                    let source = source.clone().unwrap_or_else(|| this.page_source());
                    this.play_from_source(name.clone(), all.to_vec(), i, false, source);
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx))),
        );
    }
    grid.into_any_element()
}

/// The songs played lately.
fn lately(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let recent = this.lib.recent.ok().filter(|r| !r.is_empty())?.clone();
    let rows = song_rows(this, snap, "lately", "Recently Played", &recent, &[], 3, None, cx);
    Some(div().flex().flex_col().gap(px(8.)).child(block_head("home-lately", "Recently Played", "", Some(|this, cx| this.set_page(Page::Recent, cx)), cx)).child(rows).into_any_element())
}

/// A row of cards that scrolls sideways, to the page's edges.
pub fn strip(this: &mut WetOwl, id: &'static str, w: f32, cards: Vec<AnyElement>, cx: &mut Context<WetOwl>) -> AnyElement {
    crate::library::strip(this, id, M - 6., w, cards, cx)
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, _: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let (signed_in, signing, playlists) = {
        let d = lock(&this.desk);
        (d.house().is_some(), d.library().signing_in, d.library().playlists.clone())
    };
    if !signed_in && !signing {
        return empty_state(
            "system-users",
            "Not signed in",
            "Your music lives on the house: sign in to it (from the booth's link) and it shows here.",
            Some(big_button("home-signin", "go-next", "Open the Booth", true).on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Booth, cx)))),
        );
    }
    this.want_home(cx);
    this.want_favs(cx);
    let w = this.page_w(M);
    let mut col = div().flex().flex_col().gap(px(30.)).pt(px(10.)).pb(px(36.)).child(h1("Home").text_size(px(28.)).px(px(M)));

    // near: going on, and the shortcuts
    let (cols, tw) = columns(w, 220., 12., 4);
    let near = shortcuts(&playlists, &this.pins, &this.places, if cols == 3 { 9 } else { 8 });
    let go_on = go_on(this, snap, cx);
    if go_on.is_some() || !near.is_empty() {
        let mut grid = div().px(px(M)).flex().flex_wrap().gap(px(12.));
        for (i, p) in near.iter().enumerate() {
            let (art, page, sub) = face(this, p, &playlists);
            grid = grid.child(tile(format!("near-{i}").into(), art, page, p.cover, sub, tw, cx));
        }
        col = col.child(div().flex().flex_col().gap(px(14.)).children(go_on).child(grid));
    }

    // made for you: one card a list
    let made: Vec<_> = this.all_made().into_iter().filter(|m| !m.is_new() && !m.recs.is_empty()).collect();
    if !made.is_empty() {
        let cards = crate::made::cards(this, "home-made", &made, cx);
        let cards = strip(this, "home-made-strip", crate::made::CARD, cards, cx);
        col = col.child(div().flex().flex_col().gap(px(8.)).child(block_head("home-made", "Made for You", "Remade overnight from what you play", None, cx)).child(cards));
    } else {
        match (&this.lib.home, &this.lib.made) {
            (Load::Err(e), _) | (_, Load::Err(e)) => col = col.child(dim(format!("The house's lists could not be read: {e}"), 13.).px(px(M))),
            (Load::Ok(_), Load::Ok(_)) => {}
            _ => col = col.child(dim("The house is picking…", 13.).px(px(M))),
        }
    }

    col = col.children(lately(this, snap, cx));

    // the albums that came in last
    if let Some(albums) = this.lib.new_albums.ok().filter(|a| !a.is_empty()).cloned() {
        let cards = albums.iter().enumerate().map(|(i, a)| crate::library::album_card(this, "home-album", i, a, 168., cx)).collect();
        let strip = strip(this, "home-added-strip", 168., cards, cx);
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(block_head(
                    "home-added",
                    "Recently Added",
                    "",
                    Some(|this, cx| {
                        this.sort_albums("added");
                        this.set_page(Page::Albums, cx)
                    }),
                    cx,
                ))
                .child(strip),
        );
    }
    div().id("home").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(id: i64, more: serde_json::Value) -> PlaylistSummary {
        let mut v = serde_json::json!({ "id": id, "name": format!("p{id}"), "items": 3 });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn shortcuts_favourites_pins_then_the_last_played_each_once() {
        let lists = [
            pl(1, serde_json::json!({ "last_opened_at": "2026-12-01T10:00:00Z" })),
            pl(2, serde_json::json!({ "pinned": true, "last_opened_at": "2026-12-03T10:00:00Z" })),
            pl(3, serde_json::json!({ "last_opened_at": "2026-12-02T10:00:00Z" })),
            pl(4, serde_json::json!({})),
            pl(5, serde_json::json!({ "kind": "favourites" })),
        ];
        let album = Place { page: Page::Album { name: "B".into(), artist: "A".into() }, cover: Some(1) };
        let gone = Place { page: Page::Playlist { id: 99, name: "deleted".into() }, cover: None };
        let one = Place { page: Page::Playlist { id: 1, name: "its old name".into() }, cover: None };
        let pin = Place { page: Page::Artist { name: "P".into() }, cover: None };
        let got = shortcuts(&lists, &[pin], &[album.clone(), gone, one], 8);
        let ids: Vec<String> = got.iter().map(|p| match &p.page {
            Page::Playlist { id, .. } => id.to_string(),
            p => p.title(),
        }).collect();
        assert_eq!(ids, ["5", "2", "P", "B", "1", "3"]);
        assert_eq!(shortcuts(&lists, &[], &[album], 2).len(), 2);
    }
}
