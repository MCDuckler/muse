//! Library: everything kept, in one place under tabs (Playlists, Albums, Artists, Songs,
//! Downloads); and the playlists' page, with the folders, the stations and the lists that
//! fill themselves in.
use gpui::{AnyElement, Context, Div, Stateful, Window, div, prelude::*, px};
use lumen_ui::controls::segmented_text;
use wo_house::PlaylistSummary;

use crate::library::{big_button, count, dim, empty_state, h2};
use crate::places::{TILE_ART, columns, place_card, symbol_face, tile};
use crate::playlists::{PlDo, PlOp};
use crate::{Page, WetOwl, lock};

const M: f32 = 28.;

/// The tabs: the word kept in the prefs, the name shown, the page.
const TABS: [(&str, &str, Page); 5] = [
    ("playlists", "Playlists", Page::Playlists),
    ("albums", "Albums", Page::Albums),
    ("artists", "Artists", Page::Artists),
    ("songs", "Songs", Page::Songs),
    ("downloads", "Downloads", Page::Downloads),
];

/// One of the Library's tabs.
pub fn is_tab(page: &Page) -> bool {
    TABS.iter().any(|t| t.2 == *page)
}

/// The tab the Library opens on: the one it was left on.
pub fn last_tab() -> Page {
    let word = crate::prefs::word("library_tab");
    TABS.iter().find(|t| Some(t.0) == word.as_deref()).map_or(Page::Playlists, |t| t.2.clone())
}

pub fn keep_tab(page: &Page) {
    if let Some(t) = TABS.iter().find(|t| t.2 == *page)
        && crate::prefs::word("library_tab").as_deref() != Some(t.0)
    {
        crate::prefs::set_word("library_tab", t.0);
    }
}

/// The tabs, at the head of each of the Library's pages.
pub fn tabs(this: &WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> Stateful<Div> {
    let me = cx.entity();
    let at = TABS.iter().position(|t| t.2 == this.page).unwrap_or(0);
    let seg = if this.page_w(M) < 800. { 74. } else { 88. };
    segmented_text("library-tabs", &TABS.each_ref().map(|t| t.1), seg, at, move |i, _, cx| {
        me.update(cx, |this, cx| {
            if this.page != TABS[i].2 {
                this.set_page(TABS[i].2.clone(), cx);
            }
        })
    }, window)
}

/// A tab's head: the tabs, what is said of the page, and its own controls at the end.
pub fn bar(this: &WetOwl, said: String, window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    // (too narrow for all in one line: the tabs on their own)
    let tabs = match this.page_w(M) < 1000. {
        true => div().w_full().flex().child(tabs(this, window, cx).flex_none()),
        false => div().flex_none().child(tabs(this, window, cx)),
    };
    div().flex_none().flex().flex_wrap().items_center().gap(px(12.)).px(px(M)).pt(px(10.)).pb(px(14.)).child(tabs).child(dim(said, 12.).flex_1().min_w_0().truncate())
}

/// The sidebar's few: the favourites, then those opened last (no stations, none pinned:
/// those have their own place), `most` in all, as places in `playlists`.
pub fn few(playlists: &[PlaylistSummary], most: usize) -> Vec<usize> {
    let fav = |p: &PlaylistSummary| p.kind.as_deref() == Some("favourites");
    let mut all: Vec<usize> = (0..playlists.len()).filter(|&i| playlists[i].pinned != Some(true) && playlists[i].kind.as_deref() != Some("station")).collect();
    // (a stable sort: those never opened stay in the house's order, after the rest)
    all.sort_by(|&a, &b| {
        let (a, b) = (&playlists[a], &playlists[b]);
        fav(b).cmp(&fav(a)).then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
    });
    all.truncate(most);
    all
}

const SORTS: [(&str, &str); 3] = [("opened", "Recently Opened"), ("name", "Name"), ("songs", "Most Songs")];

/// The playlists a filter leaves, in the order `sort`.
fn ordered(lists: &[PlaylistSummary], q: &str, sort: &str) -> Vec<PlaylistSummary> {
    let mut out: Vec<PlaylistSummary> = lists.iter().filter(|p| p.name.to_lowercase().contains(q)).cloned().collect();
    match sort {
        "name" => out.sort_by_key(|p| p.name.to_lowercase()),
        "songs" => out.sort_by_key(|p| -p.items),
        // (the favourites first, as in the sidebar)
        _ => out.sort_by(|a, b| {
            let fav = |p: &PlaylistSummary| p.kind.as_deref() == Some("favourites");
            fav(b).cmp(&fav(a)).then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
        }),
    }
    out
}

/// Every playlist: the pinned, the loose ones, each folder, the stations, the smart lists.
pub fn playlists(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_shelves(cx);
    let (lists, loading) = {
        let d = lock(&this.desk);
        (d.library().playlists.clone(), d.library().signing_in)
    };
    let new = big_button("lib-new", "list-add", "New", false).on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| this.on_pl_do(&PlDo(PlOp::AddMenu(e.position())), window, cx)));
    let station = |p: &PlaylistSummary| p.kind.as_deref() == Some("station");
    let n = lists.iter().filter(|p| !station(p)).count();
    let word = crate::prefs::word("playlists_sort");
    let sort = SORTS.iter().find(|s| Some(s.0) == word.as_deref()).unwrap_or(&SORTS[0]).0;
    let covers = crate::prefs::word("playlists_view").as_deref() == Some("covers");
    let me = cx.entity();
    let field = this.filter_field(cx);
    let head = bar(this, count(n as i64, "playlist"), window, cx)
        .child(field)
        .child(crate::library::sort_button("playlists", &SORTS, sort, vec![]))
        .child(
            lumen_ui::controls::segmented("playlists-view", &["view-grid", "view-list"], usize::from(!covers), move |i, _, cx| {
                crate::prefs::set_word("playlists_view", if i == 0 { "covers" } else { "tiles" });
                me.update(cx, |_, cx| cx.notify());
            }, window)
            .flex_none()
            .tooltip(lumen_ui::controls::tip("Covers · Compact")),
        )
        .child(new);
    if lists.is_empty() {
        let (title, hint) = if loading { ("Loading…", "") } else { ("No playlists yet", "Make one with New, then drag songs onto it or right-click a song › Add to Playlist.") };
        return div().size_full().flex().flex_col().child(head).child(empty_state("view-queue", title, hint, None)).into_any_element();
    }
    let q = this.filter_q.trim().to_owned();
    let lists = ordered(&lists, &q, sort);
    let folders = this.shelves.folders.clone();
    let filed = |p: &PlaylistSummary| p.folder_id.filter(|f| folders.iter().any(|x| x.id == *f));
    let pinned = |p: &PlaylistSummary| p.pinned == Some(true);
    let mut groups: Vec<(String, Vec<PlaylistSummary>)> = vec![("Pinned".into(), lists.iter().filter(|p| pinned(p)).cloned().collect())];
    groups.push(("Playlists".into(), lists.iter().filter(|p| !pinned(p) && !station(p) && filed(p).is_none()).cloned().collect()));
    for f in &folders {
        groups.push((f.name.clone(), lists.iter().filter(|p| !pinned(p) && filed(p) == Some(f.id)).cloned().collect()));
    }
    groups.push(("Stations".into(), lists.iter().filter(|p| !pinned(p) && station(p) && filed(p).is_none()).cloned().collect()));

    // (the cards' own room around them: their covers in line with the titles)
    let (_, tw) = if covers { columns(this.page_w(M - 6.), 172., 12., 99) } else { columns(this.page_w(M), 220., 12., 6) };
    let block = |title: String, n: usize, tiles: Vec<AnyElement>| {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().flex().items_baseline().gap(px(8.)).child(h2(title).text_size(px(16.))).child(dim(n.to_string(), 12.)))
            .child(div().flex().flex_wrap().gap(px(12.)).when(covers, |d| d.mx(px(-6.))).children(tiles))
    };
    let mut col = div().flex().flex_col().gap(px(26.)).px(px(M)).pt(px(4.)).pb(px(36.));
    for (title, lists) in groups {
        if lists.is_empty() {
            continue;
        }
        let mut tiles = vec![];
        for p in &lists {
            let sub = match &p.owner_name {
                Some(who) => format!("{} · {who}", count(p.items, "song")),
                None => count(p.items, "song"),
            };
            let page = Page::Playlist { id: p.id, name: p.name.clone() };
            let id = format!("lib-pl-{}", p.id).into();
            tiles.push(if covers {
                let art = this.playlist_face(p, tw - 12., 8., true);
                place_card(id, art, page, None, sub, tw, false, cx)
            } else {
                let art = this.playlist_face(p, TILE_ART.0, TILE_ART.1, false);
                tile(id, art, page, None, sub, tw, cx).into_any_element()
            });
        }
        col = col.child(block(title, lists.len(), tiles));
    }
    let smart: Vec<_> = this.shelves.smart.iter().filter(|s| s.count > 0 && s.name.to_lowercase().contains(&q)).cloned().collect();
    let none = smart.is_empty() && lists.is_empty();
    if !smart.is_empty() {
        let tiles = smart
            .iter()
            .map(|s| {
                let page = Page::Smart { id: s.id.clone(), name: s.name.clone() };
                let (id, sub) = (format!("lib-smart-{}", s.id).into(), count(s.count, "song"));
                if covers {
                    place_card(id, symbol_face("view-list", tw - 12., 8.), page, None, sub, tw, false, cx)
                } else {
                    tile(id, symbol_face("view-list", TILE_ART.0, TILE_ART.1), page, None, sub, tw, cx).tooltip(lumen_ui::controls::tip(s.blurb.clone())).into_any_element()
                }
            })
            .collect();
        col = col.child(block("Smart Lists".into(), smart.len(), tiles));
    }
    if none {
        col = col.child(dim(format!("No playlists match “{q}”"), 13.));
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(head)
        .child(div().id("lib-playlists").flex_1().min_h_0().overflow_y_scroll().track_scroll(&this.nav.scroll).child(col))
        .into_any_element()
}

/// `shown` made to hold just the lists `now`: those there already stay in their order, the
/// new ones go on top.
pub fn hold(shown: &mut Vec<i64>, now: &[i64]) {
    shown.retain(|id| now.contains(id));
    let new: Vec<i64> = now.iter().copied().filter(|id| !shown.contains(id)).collect();
    shown.splice(0..0, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebars_few_are_the_favourites_and_the_last_opened() {
        let pl = |id: i64, v: serde_json::Value| {
            let mut o = serde_json::json!({ "id": id, "name": format!("p{id}") });
            o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
            serde_json::from_value(o).unwrap()
        };
        let all = [
            pl(0, serde_json::json!({})),
            pl(1, serde_json::json!({ "last_opened_at": "2026-12-01T10:00:00Z" })),
            pl(2, serde_json::json!({ "kind": "station", "last_opened_at": "2026-12-09T10:00:00Z" })),
            pl(3, serde_json::json!({ "last_opened_at": "2026-12-05T10:00:00Z" })),
            pl(4, serde_json::json!({ "pinned": true })),
            pl(5, serde_json::json!({ "kind": "favourites" })),
            pl(6, serde_json::json!({})),
        ];
        assert_eq!(few(&all, 8), [5, 3, 1, 0, 6]);
        assert_eq!(few(&all, 2), [5, 3]);
        assert!(few(&[], 8).is_empty());
    }

    #[test]
    fn the_playlists_filter_and_sort() {
        let pl = |id: i64, name: &str, items: i64, at: Option<&str>| serde_json::from_value::<PlaylistSummary>(serde_json::json!({ "id": id, "name": name, "items": items, "last_opened_at": at })).unwrap();
        let all = [pl(1, "Beta", 3, None), pl(2, "alpha", 9, Some("2026-12-01")), pl(3, "Gamma", 5, Some("2026-12-02"))];
        let ids = |q: &str, sort: &str| ordered(&all, q, sort).iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids("", "opened"), [3, 2, 1]);
        assert_eq!(ids("", "name"), [2, 1, 3]);
        assert_eq!(ids("", "songs"), [2, 3, 1]);
        assert_eq!(ids("bet", "name"), [1]);
    }

    #[test]
    fn a_list_opened_again_keeps_its_row() {
        let mut shown = vec![];
        hold(&mut shown, &[1, 2, 3]);
        assert_eq!(shown, [1, 2, 3]);
        hold(&mut shown, &[3, 1, 2]);
        assert_eq!(shown, [1, 2, 3]);
        // another comes in, the oldest goes
        hold(&mut shown, &[9, 3, 1]);
        assert_eq!(shown, [9, 1, 3]);
    }
}
