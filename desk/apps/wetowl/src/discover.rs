//! Discover: only what is new to this person — what those they follow brought out, this
//! week's finds and what is trending (a card a list), then single songs, each with why it
//! is here.
use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use lumen_ui::controls::placeholder;
use wo_deskcore::{Record, Snapshot};
use wo_house::Card;

use crate::WetOwl;
use crate::home::{block_head, song_rows, strip};
use crate::library::{big_button, h1};

#[derive(Default)]
pub struct DiscoverUi {
    cards: Vec<Card>,
    total: i64,
    busy: bool,
    asked: bool,
    error: Option<String>,
    /// Rows of songs shown (more with Show More).
    rows: usize,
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

/// As many rows of songs as show before Show More.
const ROWS: usize = 5;

pub fn view(this: &mut WetOwl, snap: &Snapshot, _: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    if !this.discover.asked {
        this.more_cards(cx);
    }
    this.want_home(cx);
    let new: Vec<_> = this.all_made().into_iter().filter(|m| m.is_new() && !m.recs.is_empty()).collect();
    if this.discover.cards.is_empty() && new.is_empty() {
        return placeholder(match (&this.discover.error, this.discover.asked) {
            (Some(e), _) => format!("Nothing to discover: {e}"),
            (None, true) => "Nothing new yet: the house makes its lists overnight from what you play.".into(),
            _ => "Loading…".into(),
        });
    }
    let (radar, lists): (Vec<_>, Vec<_>) = new.into_iter().partition(|m| m.slug == "radar");
    let mut col = div().flex().flex_col().gap(px(30.)).pt(px(10.)).pb(px(40.)).child(h1("Discover").text_size(px(28.)).px(px(28.)));
    // out lately, by those you follow
    if let Some(m) = radar.first() {
        let rows = song_rows(this, snap, "disc-radar", &m.name, &m.recs, &m.whys, 3, Some(m.source()), cx);
        let all = block_head("disc-radar-head", "New Releases", &m.blurb, Some(|this: &mut WetOwl, cx: &mut Context<WetOwl>| {
            if let Some(m) = this.made("radar") {
                this.set_page(m.page(), cx);
            }
        }), cx);
        col = col.child(div().flex().flex_col().gap(px(8.)).child(all).child(rows));
    }
    // the lists of new songs, each one card
    if !lists.is_empty() {
        let cards = crate::made::cards(this, "disc-new", &lists, cx);
        let cards = strip(this, "disc-new-strip", crate::made::CARD, cards, cx);
        col = col.child(div().flex().flex_col().gap(px(8.)).child(block_head("disc-new", "New to You", "This week's finds, and what is trending in your genres", None, cx)).child(cards));
    }
    // one by one, each with why
    let (mut recs, mut whys): (Vec<Record>, Vec<String>) = (vec![], vec![]);
    for c in &this.discover.cards {
        if !radar.iter().any(|m| m.recs.iter().any(|r| r.id == c.track.id)) {
            recs.push(Record::from_house(&c.track));
            whys.push(if c.why.is_empty() { format!("from {}", c.list_name) } else { c.why.clone() });
        }
    }
    if !recs.is_empty() {
        let r2 = recs.clone();
        let rows = this.discover.rows.max(ROWS);
        let cols = crate::places::columns(this.page_w(28.), 250., 14., 3).0;
        let head = div()
            .flex()
            .items_center()
            .pr(px(28.))
            .child(block_head("disc-songs", "Picked Song by Song", "Each with why it is here", None, cx).flex_1())
            .child(big_button("disc-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_records("Discover".into(), r2.clone(), 0, false, cx))));
        let list = song_rows(this, snap, "disc", "Discover", &recs, &whys, rows, None, cx);
        let more = recs.len() > rows * cols || (this.discover.cards.len() as i64) < this.discover.total;
        col = col.child(div().flex().flex_col().gap(px(8.)).child(head).child(list).when(more, |d| {
            let n = recs.len();
            d.child(
                div().pt(px(10.)).flex().justify_center().child(
                    crate::library::pill("disc-more").px(px(14.)).child(div().text_size(px(12.)).child(if this.discover.busy { "Loading…" } else { "Show More" })).on_click(cx.listener(move |this, _, _, cx| {
                        this.discover.rows = rows + 2 * ROWS;
                        if n < this.discover.rows * cols {
                            this.more_cards(cx);
                        }
                        cx.notify();
                    })),
                ),
            )
        }));
    }
    div().id("discover").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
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
