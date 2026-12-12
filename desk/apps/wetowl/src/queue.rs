//! Playing Next: the list playing, as the house keeps it (wo-deskcore listen_queue.rs),
//! laid out as the phone apps' queue screen: what has played (folded away), the Play
//! Nexts, the rest of the list, and what Autoplay or a station put on the end. Rows are
//! dragged to reorder, taken off with their ✕ (or Delete), played with a double click;
//! songs dragged in from a page land where they are dropped. The head holds Shuffle,
//! Repeat, Autoplay and the queue's menu (Save as Playlist, Clear, the other queues).
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::pal;
use wo_deskcore::{Origin, PlayerView, Record, Repeat};

use crate::music::{cover, mmss};
use crate::{Page, WetOwl, lock};

/// The panel's own state.
#[derive(Default)]
pub struct QueueUi {
    /// What has played shown (folded away by default).
    pub history: bool,
    /// The row picked (a list index), for Delete and the menu.
    pub picked: Option<usize>,
    /// The account's queues as last read, and when.
    pub others: Vec<wo_house::QueueRow>,
    others_at: Option<Instant>,
    /// The row a menu was opened on (a list index, its record).
    target: Option<(usize, Record)>,
}

/// A row of the list being dragged (its index in the list, its record).
#[derive(Clone)]
pub struct QDragged(pub usize, pub Record);

impl gpui::Render for QDragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(rgba(pal().menu_solid))
            .border_1()
            .border_color(rgba(pal().separator))
            .shadow_md()
            .text_size(px(12.))
            .text_color(rgb(pal().text))
            .child(format!("{} — {}", self.1.title, self.1.artist))
    }
}

#[derive(Clone, PartialEq)]
pub enum QOp {
    SaveAs,
    ClearNext,
    ClearRadio,
    Take(i64),
    MixIt,
    /// On the menu's row: played now, moved to play next, taken off, its album, its artist.
    PlayNow,
    MoveNext,
    TakeOff,
    GoAlbum,
    GoArtist,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct QueueDo(pub QOp);

impl WetOwl {
    pub fn on_queue_do(&mut self, a: &QueueDo, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.queue_ui.target.clone();
        match &a.0 {
            QOp::SaveAs => {
                let name = lock(&self.desk).player().map(|p| p.name).unwrap_or_default();
                lock(&self.desk).list_save_as(name);
            }
            QOp::ClearNext => {
                lock(&self.desk).list_clear(false);
                self.toast("Up Next cleared");
            }
            QOp::ClearRadio => {
                lock(&self.desk).list_clear(true);
                self.toast("Autoplay's songs taken off");
            }
            QOp::Take(id) => {
                lock(&self.desk).take_queue(*id);
                self.queue_ui.others_at = None;
            }
            QOp::MixIt => {
                lock(&self.desk).mix_list();
                self.toast("The Auto DJ mixes the list from now");
                self.set_posture(crate::Posture::Perform, cx);
            }
            QOp::PlayNow => {
                if let Some((i, _)) = target {
                    lock(&self.desk).play_at(i);
                }
            }
            QOp::MoveNext => {
                if let Some((i, _)) = target {
                    lock(&self.desk).list_move_next(i);
                }
            }
            QOp::TakeOff => {
                if let Some((i, _)) = target {
                    lock(&self.desk).list_remove(i);
                }
            }
            QOp::GoAlbum => {
                if let Some((_, r)) = target.filter(|(_, r)| !r.tags.album.is_empty()) {
                    let artist = r.artist.split(", ").next().unwrap_or_default().to_owned();
                    self.set_page(Page::Album { name: r.tags.album.clone(), artist }, cx);
                }
            }
            QOp::GoArtist => {
                if let Some((_, r)) = target.filter(|(_, r)| !r.artist.is_empty()) {
                    let name = r.artist.split(", ").next().unwrap_or_default().to_owned();
                    self.set_page(Page::Artist { name }, cx);
                }
            }
        }
        cx.notify();
    }

    /// The account's queues read again when they are old (for the queue menu).
    pub(crate) fn want_queues(&mut self, cx: &mut Context<Self>) {
        if self.queue_ui.others_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return;
        }
        self.queue_ui.others_at = Some(Instant::now());
        self.ask_house(cx, |h| h.queues(), |this, r| {
            if let Ok(q) = r {
                this.queue_ui.others = q.into_iter().filter(|q| q.shared_from.is_none()).collect();
            }
        });
    }

    /// Delete with a row picked: taken off.
    pub fn queue_delete_picked(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.queue_ui.picked.take() else { return false };
        lock(&self.desk).list_remove(i);
        cx.notify();
        true
    }
}

fn dim(t: impl Into<SharedString>, size: f32) -> Div {
    div().text_size(px(size)).text_color(rgb(pal().text_dim)).child(t.into())
}

/// A small toggle in the head: lit (the accent) when on.
fn toggle(id: &'static str, icon: &str, on: bool, tip_text: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(on, |d| d.bg(rgba(pal().accent << 8 | 0x2a)))
        .hover(|d| d.bg(rgba(pal().hover)))
        .tooltip(tip(tip_text))
        .child(symbol(icon, 15., if on { pal().accent } else { pal().text_dim }))
}

/// The Autoplay toggle: ∞ (no symbol for it among the bundled ones).
fn infinity(on: bool) -> gpui::Stateful<Div> {
    div()
        .id("q-autoplay")
        .size(px(28.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(on, |d| d.bg(rgba(pal().accent << 8 | 0x2a)))
        .hover(|d| d.bg(rgba(pal().hover)))
        .tooltip(tip("Autoplay: when the list runs out, a station from its last song plays on"))
        .text_size(px(18.))
        .text_color(rgb(if on { pal().accent } else { pal().text_dim }))
        .child("∞")
}

/// A section's head inside the list.
fn section(t: impl Into<SharedString>) -> Div {
    div().pt(px(10.)).pb(px(2.)).px(px(6.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(pal().text_dim)).child(t.into())
}

/// Where a song dragged onto the list lands: `to` (a list index) — a row of the list moved
/// there, a song from a page put there.
fn dropped(this: &mut WetOwl, to: usize, from: Option<usize>, rec: Option<Record>) {
    let mut d = lock(&this.desk);
    match (from, rec) {
        (Some(f), _) => d.list_move(f, if f < to { to - 1 } else { to }),
        (None, Some(r)) => {
            d.list_add(r);
            if let Some(len) = d.player().map(|p| p.len) {
                d.list_move(len - 1, to);
            }
        }
        _ => {}
    }
}

/// The panel: the head, then the list in its sections.
pub fn panel(this: &mut WetOwl, p: &PlayerView, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_queues(cx);
    let autoplay = lock(&this.desk).autoplay();
    let has_radio = p.origins.contains(&Origin::Radio);
    let me = cx.entity();

    // the head: where it plays from, the toggles, the menu
    let count = if p.total > 0 { format!("{} of {}", p.at + 1, p.total) } else { String::new() };
    let others = this.queue_ui.others.clone();
    let current = p.queue;
    let total = p.total.max(p.len);
    let name: SharedString = p.name.clone().into();
    let menu_items = move || {
        let mut v = vec![
            Item::new("Save as Playlist", QueueDo(QOp::SaveAs)).enabled(current.is_some()),
            Item::new("Clear Up Next", QueueDo(QOp::ClearNext)),
        ];
        if has_radio {
            v.push(Item::new("Clear Autoplay Songs", QueueDo(QOp::ClearRadio)));
        }
        v.push(Item::Separator);
        v.push(Item::new("Mix the Rest in the Booth", QueueDo(QOp::MixIt)));
        if others.len() > 1 || (others.len() == 1 && Some(others[0].id) != current) {
            v.push(Item::Separator);
            let qs = others
                .iter()
                .take(16)
                .map(|q| {
                    let n = if Some(q.id) == current { total as i64 } else { q.items };
                    Item::new(format!("{} · {}", q.name, crate::library::count(n, "song")), QueueDo(QOp::Take(q.id))).checked(Some(q.id) == current)
                })
                .collect();
            v.push(Item::Submenu { label: "Play Another Queue".into(), items: qs, enabled: true });
        }
        v
    };
    let repeat_icon = if p.repeat == Repeat::One { "media-playlist-repeat-song" } else { "media-playlist-repeat" };
    let repeat = p.repeat;
    let shuffle = p.shuffle;
    let head = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pb(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(dim(
                    match (current.is_some(), count.is_empty()) {
                        (true, false) => format!("{count} · kept on your account"),
                        (false, false) => format!("{count} · on this computer only"),
                        _ => String::new(),
                    },
                    11.,
                )))
                .child(toggle("q-shuffle", "media-playlist-shuffle", shuffle, "Shuffle what comes next").on_click({
                    let desk = this.desk.clone();
                    move |_, _, cx| {
                        lock(&desk).list_set_shuffle(!shuffle);
                        cx.refresh_windows();
                    }
                }))
                .child(toggle("q-repeat", repeat_icon, repeat != Repeat::Off, "Repeat: the list, then this song, then off").on_click({
                    let desk = this.desk.clone();
                    move |_, _, cx| {
                        let next = match repeat {
                            Repeat::Off => Repeat::All,
                            Repeat::All => Repeat::One,
                            Repeat::One => Repeat::Off,
                        };
                        lock(&desk).list_set_repeat(next);
                        cx.refresh_windows();
                    }
                }))
                .child(infinity(autoplay).on_click({
                    let desk = this.desk.clone();
                    move |_, _, cx| {
                        lock(&desk).set_autoplay(!autoplay);
                        crate::prefs::set_word("autoplay", if autoplay { "off" } else { "on" });
                        cx.refresh_windows();
                    }
                }))
                .child(toggle("q-menu", "view-more", false, "The queue").on_click(move |e, window, cx| {
                    menu::open(window, e.position(), menu_items(), cx);
                })),
        );

    // the list
    let mut col = div().id("q-list").flex_1().overflow_y_scroll().flex().flex_col().gap(px(1.)).pb(px(60.));
    let history = this.queue_ui.history;
    if !p.previous.is_empty() {
        col = col.child(
            div()
                .id("q-history")
                .flex()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .child(section(format!("History · {}", p.previous.len())))
                .child(symbol(if history { "go-down" } else { "go-next" }, 11., pal().text_dim))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.queue_ui.history = !this.queue_ui.history;
                    cx.notify();
                })),
        );
        if history {
            for (k, (i, r)) in p.previous.iter().rev().cloned().enumerate() {
                col = col.child(row(this, ("q-prev", k), i, r, Origin::List, true, window, cx));
            }
        }
    }
    if p.upcoming.is_empty() {
        col = col.child(div().pt(px(16.)).child(dim(
            if autoplay && p.queue.is_some() { "Nothing after this one: Autoplay puts a station on near the end." } else { "Nothing after this one. Play Next or Add to Up Next puts songs here; drop them here too." },
            13.,
        )));
    }
    let mut last: Option<Origin> = None;
    for (k, (i, r)) in p.upcoming.iter().take(200).cloned().enumerate() {
        let o = p.origins.get(k).copied().unwrap_or_default();
        if last != Some(o) {
            col = col.child(section(match o {
                Origin::Next => "Playing Next".to_string(),
                Origin::List => format!("Continue from {}", p.name),
                Origin::Radio if p.station => "From the Station".to_string(),
                Origin::Radio => "Autoplay".to_string(),
            }));
            last = Some(o);
        }
        col = col.child(row(this, ("q-up", k), i, r, o, false, window, cx));
    }
    // dropped below the last row: at the end
    let end = p.len;
    col = col.child(
        div()
            .id("q-end")
            .h(px(48.))
            .flex_none()
            .drag_over::<QDragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent)))
            .drag_over::<crate::music::Dragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent)))
            .on_drop(cx.listener(move |this, d: &QDragged, _, cx| {
                dropped(this, end, Some(d.0), None);
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, d: &crate::music::Dragged, _, cx| {
                dropped(this, end, None, Some(d.0.clone()));
                cx.notify();
            })),
    );
    let _ = me;
    div().size_full().flex().flex_col().min_h_0().child(head).child(col).into_any_element()
}

/// One row: its cover, title and artist, its length; ✕ on hover (not what has played).
#[allow(clippy::too_many_arguments)]
fn row(this: &mut WetOwl, id: (&'static str, usize), i: usize, r: Record, o: Origin, past: bool, _: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let thumb = this.covers.get(&mut lock(&this.desk), &r);
    let picked = this.queue_ui.picked == Some(i) && !past;
    let group: SharedString = format!("{}-{}", id.0, id.1).into();
    let rec = r.clone();
    let rec_menu = r.clone();
    div()
        .id(id)
        .group(group.clone())
        .flex()
        .items_center()
        .gap(px(10.))
        .p(px(6.))
        .rounded(px(8.))
        .when(past, |d| d.opacity(0.55))
        .when(picked, |d| d.bg(rgba(pal().accent << 8 | 0x30)))
        .when(!picked, |d| d.hover(|d| d.bg(rgba(pal().hover))))
        .child(cover(thumb, &r, 40., 6.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .min_w_0()
                .child(div().truncate().child(r.title.clone()))
                .child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())),
        )
        .when(o == Origin::Next && !past, |d| d.child(symbol("list-add", 11., pal().text_dim)))
        .child(dim(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }, 12.))
        .when(!past, |d| {
            d.child(
                div()
                    .id((id.0, id.1 + 100_000))
                    .size(px(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .hover(|d| d.bg(rgba(pal().pressed)))
                    .tooltip(tip("Take off Up Next  (Delete)"))
                    .child(symbol("window-close", 11., pal().text_dim))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        lock(&this.desk).list_remove(i);
                        this.queue_ui.picked = None;
                        cx.stop_propagation();
                        cx.notify();
                    })),
            )
            // dragged to reorder; another row or a page's song dropped on it lands above it
            .on_drag(QDragged(i, rec.clone()), |d: &QDragged, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<QDragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent)))
            .drag_over::<crate::music::Dragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent)))
            .on_drop(cx.listener(move |this, d: &QDragged, _, cx| {
                dropped(this, i, Some(d.0), None);
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, d: &crate::music::Dragged, _, cx| {
                dropped(this, i, None, Some(d.0.clone()));
                cx.notify();
            }))
        })
        .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
            if e.click_count() >= 2 {
                lock(&this.desk).play_at(i);
            } else if !past {
                this.queue_ui.picked = Some(i);
            }
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
            this.queue_ui.target = Some((i, rec_menu.clone()));
            let mut items = vec![Item::new("Play Now", QueueDo(QOp::PlayNow))];
            if !past {
                items.push(Item::new("Play Next", QueueDo(QOp::MoveNext)));
                items.push(Item::new("Take off Up Next", QueueDo(QOp::TakeOff)));
            }
            items.push(Item::Separator);
            items.push(Item::new("Go to Album", QueueDo(QOp::GoAlbum)).enabled(!rec_menu.tags.album.is_empty()));
            items.push(Item::new("Go to Artist", QueueDo(QOp::GoArtist)).enabled(!rec_menu.artist.is_empty()));
            menu::open(window, e.position, items, cx);
        }))
        .into_any_element()
}
