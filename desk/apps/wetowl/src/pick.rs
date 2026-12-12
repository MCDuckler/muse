//! The songs list's extras, as the phone apps have them: more than one row picked (Ctrl
//! adds one, Shift a run) and the bar that then does something with them all; the
//! columns that order the whole library (a click on a head; again, newest first); and
//! the A–Z down the side that jumps to a letter (where the order is by name).
use std::collections::BTreeSet;

use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::pal;
use wo_deskcore::Record;

use crate::{WetOwl, lock};

#[derive(Default)]
pub struct Pick {
    /// The rows picked when more than one is (list indexes).
    pub set: BTreeSet<usize>,
    /// The letters of the order they were read for, and that order.
    letters: Vec<(String, i64, i64)>,
    letters_for: &'static str,
    asked: &'static str,
    /// A letter's row to go to once it is read in.
    jump: Option<usize>,
    /// Where a run starts (the last row clicked) and the end Shift+↑/↓ moves.
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
}

#[derive(Clone, PartialEq)]
pub enum SelOp {
    Play,
    Shuffle,
    PlayNext,
    AddToQueue,
    Favourite,
    Download,
    ToPlaylist(i64),
    Clear,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct SelDo(pub SelOp);

impl WetOwl {
    /// A row clicked with Ctrl (`toggle`) or Shift (`run`): the picked rows; a plain click
    /// leaves only that one.
    pub fn pick_click(&mut self, i: usize, toggle: bool, run: bool) {
        let from = self.pick.anchor.or(self.selected).unwrap_or(i);
        let p = &mut self.pick.set;
        if run {
            p.clear();
            p.extend(from.min(i)..=from.max(i));
            self.pick.anchor = Some(from);
            self.pick.cursor = Some(i);
            self.selected = Some(i);
            return;
        }
        self.pick.anchor = Some(i);
        self.pick.cursor = Some(i);
        if toggle {
            if p.is_empty() {
                p.extend(self.selected);
            }
            if !p.remove(&i) {
                p.insert(i);
            }
        } else {
            p.clear();
        }
        self.selected = Some(i);
    }

    /// Shift+↑/↓: the run from the anchor stretched a row.
    pub fn pick_extend(&mut self, by: i64, cx: &mut Context<Self>) {
        if !self.page.is_list() {
            return;
        }
        let n = lock(&self.desk).library().rows.len() as i64;
        let Some(at) = self.pick.cursor.or(self.selected) else { return };
        if n == 0 {
            return;
        }
        let to = (at as i64 + by).clamp(0, n - 1) as usize;
        let from = self.pick.anchor.or(self.selected).unwrap_or(at);
        self.pick.anchor = Some(from);
        self.pick.cursor = Some(to);
        self.pick.set = (from.min(to)..=from.max(to)).collect();
        self.selected = Some(to);
        self.songs_scroll.scroll_to_item(to, gpui::ScrollStrategy::Center);
        cx.notify();
    }

    /// Ctrl+A: every row read in.
    pub fn pick_all(&mut self, cx: &mut Context<Self>) {
        if !self.page.is_list() {
            return;
        }
        let n = lock(&self.desk).library().rows.len();
        self.pick.set = (0..n).collect();
        cx.notify();
    }

    /// The records picked, in list order (only those read in).
    fn picked(&self) -> Vec<Record> {
        let d = lock(&self.desk);
        let rows = &d.library().rows;
        self.pick.set.iter().filter_map(|&i| rows.get(i).cloned()).filter(|r| r.playable()).collect()
    }

    pub fn on_sel_do(&mut self, a: &SelDo, _: &mut Window, cx: &mut Context<Self>) {
        let recs = self.picked();
        if recs.is_empty() && a.0 != SelOp::Clear {
            return;
        }
        let n = recs.len();
        let what = crate::library::count(n as i64, "song");
        match &a.0 {
            SelOp::Play => self.play_records(format!("{} — picked", self.page.title()), recs, 0, false, cx),
            SelOp::Shuffle => self.play_records(format!("{} — picked", self.page.title()), recs, 0, true, cx),
            SelOp::PlayNext | SelOp::AddToQueue => {
                let next = a.0 == SelOp::PlayNext;
                let mut d = lock(&self.desk);
                if d.player().is_none() {
                    drop(d);
                    self.play_records(format!("{} — picked", self.page.title()), recs, 0, false, cx);
                } else {
                    // Play Nexts land after the ones already there: in order, one by one
                    for r in recs {
                        if next { d.list_play_next(r) } else { d.list_add(r) }
                    }
                    drop(d);
                    self.toast(if next { format!("{what} play next") } else { format!("{what} added to Up Next") });
                }
            }
            SelOp::Favourite => {
                self.want_favs(cx);
                // all hearted, unless all already are: then all taken off
                let all = recs.iter().all(|r| self.lib.favs.contains(&r.id));
                for r in &recs {
                    if self.lib.favs.contains(&r.id) == all {
                        self.toggle_fav(r.id, cx);
                    }
                }
                self.toast(if all { format!("{what} taken out of Favourites") } else { format!("{what} in Favourites") });
            }
            SelOp::Download => {
                self.download(&recs);
                self.toast(format!("{what} downloading"));
            }
            SelOp::ToPlaylist(pid) => {
                let pid = *pid;
                let ids: Vec<i64> = recs.iter().map(|r| r.id).collect();
                let name = lock(&self.desk).library().playlists.iter().find(|p| p.id == pid).map(|p| p.name.clone()).unwrap_or_default();
                self.ask_house(cx, move |h| h.add_to_playlist(pid, &ids), move |this, r| {
                    match r {
                        Ok(_) => this.toast(format!("{what} added to “{name}”")),
                        Err(e) => this.toast(format!("Not added: {e}")),
                    }
                    lock(&this.desk).refresh_playlists();
                });
            }
            SelOp::Clear => {}
        }
        self.pick.set.clear();
        cx.notify();
    }

    /// The letters for the library's order, read when the order is by name.
    fn want_letters(&mut self, sort: &'static str, cx: &mut Context<Self>) {
        if !matches!(sort, "title" | "artist" | "album") || self.pick.asked == sort {
            return;
        }
        self.pick.asked = sort;
        self.ask_house(cx, move |h| h.tracks_index(sort), move |this, r| {
            if let Ok(l) = r {
                this.pick.letters = l;
                this.pick.letters_for = sort;
            }
        });
    }

    /// Each frame on the songs page: a letter's row gone to once the rows reach it.
    pub fn pick_tick(&mut self) {
        let Some(to) = self.pick.jump else { return };
        let mut d = lock(&self.desk);
        if d.library().rows.len() > to {
            drop(d);
            self.pick.jump = None;
            self.selected = Some(to);
            self.songs_scroll.scroll_to_item(to, gpui::ScrollStrategy::Top);
        } else if !d.library().loading && (d.library().rows.len() as i64) < d.library().total {
            d.more_rows();
        } else if (d.library().rows.len() as i64) >= d.library().total {
            self.pick.jump = None;
        }
    }
}

/// The columns' heads, those that order the library clickable (`sortable`): the order's
/// word for each.
pub fn sort_of(label: &str) -> Option<&'static str> {
    Some(match label {
        "Title" => "title",
        "Artist" => "artist",
        "Album" => "album",
        "BPM" => "tempo",
        "Time" => "duration",
        _ => return None,
    })
}

/// The library's order kept in the prefs, as the house's word.
pub fn saved_sort() -> &'static str {
    match crate::prefs::word("songs_sort").as_deref().unwrap_or("") {
        "title" => "title",
        "artist" => "artist",
        "album" => "album",
        "tempo" => "tempo",
        "duration" => "duration",
        _ => "added",
    }
}

/// A head cell: on the whole library it orders it (again: back to newest first).
pub fn head(this: &WetOwl, id: &'static str, label: &'static str, sortable: bool, cx: &mut Context<WetOwl>) -> gpui::Stateful<Div> {
    let now = lock(&this.desk).library().sort;
    let key = sort_of(label).filter(|_| sortable);
    let on = key.is_some_and(|k| k == now);
    let mut c = lumen_ui::list::header_cell(id, label, on.then_some(now != "duration"));
    if let Some(k) = key {
        c = c.cursor_pointer().tooltip(tip(if on { "Back to newest first" } else { "Sort by this" })).on_click(cx.listener(move |this, _, _, cx| {
            let to = if on { "added" } else { k };
            lock(&this.desk).set_library_sort(to);
            crate::prefs::set_word("songs_sort", to);
            this.selected = None;
            this.pick.set.clear();
            this.songs_scroll = gpui::UniformListScrollHandle::new();
            cx.notify();
        }));
    }
    c
}

/// The A–Z down the right of the whole library, ordered by a name.
pub fn rail(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let sort = lock(&this.desk).library().sort;
    this.want_letters(sort, cx);
    if this.pick.letters_for != sort || this.pick.letters.len() < 2 {
        return None;
    }
    let mut col = div().flex_none().w(px(18.)).flex().flex_col().items_center().justify_center().gap(px(1.)).py(px(8.));
    for (k, (letter, offset, _)) in this.pick.letters.iter().cloned().enumerate() {
        let to = offset.max(0) as usize;
        col = col.child(
            div()
                .id(("az", k))
                .px(px(3.))
                .rounded(px(3.))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().accent))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(letter)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pick.jump = Some(to);
                    this.pick_tick();
                    cx.notify();
                })),
        );
    }
    Some(col.into_any_element())
}

/// The bar over the list's foot while more than one row is picked.
pub fn bar(this: &WetOwl, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    let n = this.pick.set.len();
    if n < 2 {
        return None;
    }
    let lists: Vec<(i64, String)> = lock(&this.desk).library().playlists.iter().filter(|p| p.kind.as_deref() != Some("station")).map(|p| (p.id, p.name.clone())).collect();
    let btn = |id: &'static str, icon: &'static str, label: &'static str, op: SelOp| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(10.))
            .h(px(28.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(pal().hover)))
            .child(symbol(icon, 13., pal().text))
            .child(div().text_size(px(12.)).child(label))
            .on_click(move |_, window, cx| window.dispatch_action(Box::new(SelDo(op.clone())), cx))
    };
    Some(
        div()
            .absolute()
            .bottom(px(16.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .p(px(5.))
                    .rounded(px(12.))
                    .bg(rgba(pal().menu_solid))
                    .border_1()
                    .border_color(rgba(pal().separator))
                    .shadow_lg()
                    .child(div().px(px(10.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(format!("{n} picked"))))
                    .child(btn("sel-play", "media-playback-start", "Play", SelOp::Play))
                    .child(btn("sel-shuffle", "media-playlist-shuffle", "Shuffle", SelOp::Shuffle))
                    .child(btn("sel-next", "list-add", "Play Next", SelOp::PlayNext))
                    .child(btn("sel-queue", "view-queue", "Add to Up Next", SelOp::AddToQueue))
                    .child(
                        div()
                            .id("sel-list")
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .px(px(10.))
                            .h(px(28.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgba(pal().hover)))
                            .child(symbol("view-list", 13., pal().text))
                            .child(div().text_size(px(12.)).child("Add to Playlist"))
                            .on_click(move |e, window, cx| {
                                let items: Vec<Item> = if lists.is_empty() {
                                    vec![Item::new("No playlists of yours yet", SelDo(SelOp::Clear)).enabled(false)]
                                } else {
                                    lists.iter().map(|(id, name)| Item::new(name.clone(), SelDo(SelOp::ToPlaylist(*id)))).collect()
                                };
                                menu::open(window, e.position(), items, cx);
                            }),
                    )
                    .child(btn("sel-fav", "emblem-favorite", "Favourite", SelOp::Favourite))
                    .child(btn("sel-dl", "folder-download", "Download", SelOp::Download))
                    .child(
                        div()
                            .id("sel-x")
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgba(pal().hover)))
                            .tooltip(tip("Pick none  (Esc)"))
                            .child(symbol("window-close", 12., pal().text_dim))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pick.set.clear();
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element(),
    )
}
