//! Discover: the house's cards, one song after another from the lists it made (this
//! week's finds, the daily mixes, what is trending, the radar of people followed), each
//! with why it is here. Played from where it was clicked, as one list; more read in
//! at the foot.
use gpui::{AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::placeholder;
use lumen_ui::theme::pal;
use wo_deskcore::Record;
use wo_house::Card;

use crate::library::{big_button, dim, h1};
use crate::music::{cover, mmss};
use crate::{WetOwl, lock};

#[derive(Default)]
pub struct DiscoverUi {
    cards: Vec<Card>,
    total: i64,
    busy: bool,
    asked: bool,
    error: Option<String>,
}

impl WetOwl {
    fn more_cards(&mut self, cx: &mut Context<Self>) {
        let d = &self.discover;
        if d.busy || d.error.is_some() || (d.asked && d.cards.len() as i64 >= d.total) {
            return;
        }
        let off = d.cards.len() as u32;
        if self.ask_house(cx, move |h| h.discover_cards(off, 40), |this, r| {
            let d = &mut this.discover;
            d.busy = false;
            d.asked = true;
            match r {
                Ok((cards, total)) => {
                    let have: std::collections::HashSet<i64> = d.cards.iter().map(|c| c.track.id).collect();
                    d.cards.extend(cards.into_iter().filter(|c| !have.contains(&c.track.id)));
                    d.total = total;
                }
                Err(e) => d.error = Some(e),
            }
        }) {
            self.discover.busy = true;
        }
    }
}

pub fn view(this: &mut WetOwl, _: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if !this.discover.asked {
        this.more_cards(cx);
    }
    if this.discover.cards.is_empty() {
        return placeholder(match (&this.discover.error, this.discover.asked) {
            (Some(e), _) => format!("Nothing to discover: {e}"),
            (None, true) => "Nothing new yet: the house makes its lists overnight from what you play.".into(),
            _ => "Loading…".into(),
        });
    }
    let recs: Vec<Record> = this.discover.cards.iter().map(|c| Record::from_house(&c.track)).collect();
    let (r1, r2) = (recs.clone(), recs.clone());
    let head = div()
        .flex()
        .items_end()
        .gap(px(14.))
        .px(px(28.))
        .pt(px(10.))
        .pb(px(16.))
        .child(div().flex_1().flex().flex_col().gap(px(4.)).child(h1("Discover").text_size(px(28.))).child(dim("New to you: from the lists the house made, each with why it is here", 13.)))
        .child(big_button("disc-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_records("Discover".into(), r1.clone(), 0, false, cx))))
        .child(big_button("disc-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| this.play_records("Discover".into(), r2.clone(), 0, true, cx))));
    let playing = lock(&this.desk).player().map(|p| p.record.id);
    let mut list = div().px(px(16.)).flex().flex_col().gap(px(2.));
    for (i, (c, r)) in this.discover.cards.clone().into_iter().zip(recs.iter().cloned()).enumerate() {
        let thumb = this.covers.get(&mut lock(&this.desk), &r);
        let now = playing == Some(r.id);
        let fav = this.lib.favs.contains(&r.id);
        let (all, r2, id) = (recs.clone(), r.clone(), r.id);
        list = list.child(
            div()
                .id(("disc", i))
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(8.))
                .rounded(px(10.))
                .hover(|d| d.bg(rgba(pal().hover)))
                .cursor_pointer()
                .child(cover(thumb, &r, 52., 6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).when(now, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                        .child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.artist.clone()))
                        .child(div().truncate().text_size(px(11.)).text_color(rgb(pal().accent)).child(if c.why.is_empty() { format!("from {}", c.list_name) } else { c.why.clone() })),
                )
                .child(
                    div()
                        .id(("disc-heart", i))
                        .w(px(26.))
                        .flex()
                        .justify_center()
                        .child(crate::library::heart(fav, 14.))
                        .when(!fav, |d| d.opacity(0.4).hover(|d| d.opacity(1.)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_fav(id, cx);
                        })),
                )
                .child(div().w(px(44.)).flex().justify_end().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                .on_click(cx.listener(move |this, _, _, cx| this.play_records("Discover".into(), all.clone(), i, false, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.record_menu(r2.clone(), None, e.position, window, cx))),
        );
    }
    let more = (this.discover.cards.len() as i64) < this.discover.total;
    if more {
        list = list.child(
            div().py(px(14.)).flex().justify_center().child(
                crate::library::pill("disc-more")
                    .px(px(14.))
                    .child(div().text_size(px(12.)).child(if this.discover.busy { "Loading…" } else { "Show More" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.more_cards(cx);
                        cx.notify();
                    })),
            ),
        );
    }
    div().id("discover").size_full().overflow_y_scroll().pt(px(crate::TOP)).child(div().flex().flex_col().pb(px(40.)).child(head).child(list)).into_any_element()
}

/// The songs said Not For Me, as Settings lists them (read once when it opens).
#[derive(Default)]
pub struct NotForMe {
    pub songs: Option<Result<Vec<wo_house::Track>, String>>,
}

impl WetOwl {
    /// Not for me (or, `undo`, wanted again): told to the house; Discover drops the card.
    pub fn not_for_me(&mut self, id: i64, title: String, undo: bool, cx: &mut Context<Self>) {
        if !undo {
            self.discover.cards.retain(|c| c.track.id != id);
        }
        self.ask_house(cx, move |h| h.dislike(id, undo), move |this, r| match r {
            Ok(_) => {
                if let Some(Ok(songs)) = this.not_for_me.songs.as_mut() {
                    if undo {
                        songs.retain(|t| t.id != id);
                    }
                }
                if !undo {
                    this.not_for_me.songs = None;
                }
                this.toast(if undo { format!("“{title}” may come up again") } else { format!("“{title}” will not be offered again") });
            }
            Err(e) => this.toast(format!("Could not: {e}")),
        });
    }

    pub fn want_not_for_me(&mut self, cx: &mut Context<Self>) {
        if self.not_for_me.songs.is_some() {
            return;
        }
        if self.ask_house(
            cx,
            |h| {
                let ids = h.dislikes()?;
                Ok(ids.into_iter().take(60).filter_map(|id| h.track(id).ok()).collect::<Vec<_>>())
            },
            |this, r| this.not_for_me.songs = Some(r),
        ) {
            self.not_for_me.songs = Some(Ok(Vec::new()));
        }
    }
}
