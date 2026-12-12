//! Now Playing: the stage (the list's sleeves on a glass shelf, the record playing half out
//! of its sleeve with the arm on it; see `stage`), and beside it, when opened from the
//! toolbar, its words (timed ones follow the record, the line sung lit and kept in view) or
//! what comes next.
use gpui::{AnyElement, Context, Div, FontWeight, ScrollHandle, SharedString, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::symbol;
use lumen_ui::theme::*;
use wo_deskcore::{Record, Snapshot};

use crate::library::Load;
use crate::music::{cover, mmss};
use crate::{Page, WetOwl, lock};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Lyrics,
    UpNext,
}

#[derive(Default)]
pub struct NowState {
    pub side: Side,
    pub scroll: ScrollHandle,
    /// The line last brought into view (with its record).
    shown: Option<(i64, usize)>,
    /// The sleeves, the record and the arm.
    pub stage: crate::stage::Stage,
}

/// Timed words: "[mm:ss.xx] line" each; the untimed lines left out.
pub fn timed(lrc: &str) -> Vec<(f64, String)> {
    let mut out = vec![];
    for line in lrc.lines() {
        let mut rest = line.trim();
        let mut stamps = vec![];
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let (m, s) = match r[..end].split_once(':') {
                Some(x) => x,
                None => break,
            };
            match (m.parse::<f64>(), s.parse::<f64>()) {
                (Ok(m), Ok(s)) => stamps.push(m * 60.0 + s),
                _ => break,
            }
            rest = r[end + 1..].trim_start();
        }
        for t in stamps {
            out.push((t, rest.to_owned()));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn dim(t: impl Into<SharedString>, size: f32) -> Div {
    div().text_size(px(size)).text_color(rgb(pal().text_dim)).child(t.into())
}


pub fn view(this: &mut WetOwl, snap: &Snapshot, window: &mut gpui::Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let Some(p) = snap.player.clone().or_else(|| snap.booth_view.clone()) else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child("Nothing playing"))
            .child(dim("Pick something on Listen Now, or double-click a song.", 14.))
            .child(lumen_ui::controls::button("np-home", None, "Listen Now").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::ListenNow, cx))))
            .into_any_element();
    };
    this.want_favs(cx);
    let rec = p.record.clone();
    let side = this.now.side;
    let me = cx.entity();
    let tabs = div().flex().child(lumen_ui::controls::segmented_text("np-tabs", &["Lyrics", "Playing Next"], 104., if side == Side::Lyrics { 0 } else { 1 }, move |i, _, cx| {
        me.update(cx, |this, cx| {
            this.now.side = if i == 0 { Side::Lyrics } else { Side::UpNext };
            this.now.shown = None;
            cx.notify();
        });
    }, window));
    let body = match side {
        Side::Lyrics => lyrics(this, &rec, p.position, cx),
        Side::UpNext => up_next(this, &p.upcoming, &p.name, p.booth, cx),
    };
    let panel = div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(14.))
        .pt(px(crate::TOP + 16.))
        .px(px(22.))
        .pb(px(20.))
        .child(tabs)
        .child(body)
        .into_any_element();
    crate::stage::view(this, &p, panel, window, cx)
}

fn lyrics(this: &mut WetOwl, rec: &Record, pos: f64, cx: &mut Context<WetOwl>) -> AnyElement {
    if rec.id <= 0 {
        return dim("Words come from the house: this record is not on it", 14.).into_any_element();
    }
    let l = this.want_lyrics(rec.id, cx);
    let words = match l {
        Load::Ok(w) => w,
        Load::Err(e) => return dim(format!("No words: {e}"), 14.).into_any_element(),
        _ => return dim("Looking for the words…", 14.).into_any_element(),
    };
    let lines = words.synced.as_deref().map(timed).unwrap_or_default();
    if lines.is_empty() {
        let Some(plain) = words.plain.filter(|p| !p.trim().is_empty()) else {
            return dim("No words found for this one", 14.).into_any_element();
        };
        return div()
            .id("np-plain")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(plain.lines().map(|l| div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(l.to_owned())).collect::<Vec<_>>())
            .into_any_element();
    }
    // the line sung: the last begun (a little early, as the eye reads ahead)
    let now = lines.iter().rposition(|(t, _)| *t <= pos + 0.25);
    if let Some(i) = now
        && this.now.shown != Some((rec.id, i))
    {
        this.now.shown = Some((rec.id, i));
        // two lines kept above it
        this.now.scroll.scroll_to_item(i.saturating_sub(2));
    }
    let mut col = div().id("np-words").flex_1().overflow_y_scroll().track_scroll(&this.now.scroll).flex().flex_col().gap(px(14.)).pb(px(200.));
    for (i, (t, line)) in lines.into_iter().enumerate() {
        let lit = now == Some(i);
        let past = now.is_some_and(|n| i < n);
        let at = t;
        col = col.child(
            div()
                .id(("line", i))
                .text_size(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal().text))
                .opacity(if lit { 1.0 } else if past { 0.28 } else { 0.42 })
                .cursor_pointer()
                .hover(|d| d.opacity(0.85))
                .child(if line.is_empty() { "♪".to_owned() } else { line })
                // a click: from there
                .on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).list_seek(at);
                    cx.notify();
                })),
        );
    }
    col.into_any_element()
}

fn up_next(this: &mut WetOwl, up: &[(usize, Record)], name: &str, booth: bool, cx: &mut Context<WetOwl>) -> AnyElement {
    if booth {
        return booth_next(this, up, name, cx);
    }
    if up.is_empty() {
        return dim("Nothing after this one", 14.).into_any_element();
    }
    // the list handed to the booth: the Auto DJ mixes on from this song, the decks shown
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pb(px(6.))
        .child(dim(format!("Playing from {name}"), 12.).flex_1().min_w_0().truncate())
        .child(
            lumen_ui::controls::button("np-booth", Some("media-optical"), "Mix It")
                .flex_none()
                .tooltip(lumen_ui::controls::tip("The Auto DJ mixes the rest in the booth"))
                .on_click(cx.listener(|this, _, _, cx| {
                    lock(&this.desk).mix_list();
                    this.toast("The Auto DJ mixes the list from now");
                    this.set_posture(crate::Posture::Perform, cx);
                })),
        );
    let mut col = div().id("np-up").flex_1().overflow_y_scroll().flex().flex_col().gap(px(2.)).child(head);
    for (k, (i, r)) in up.iter().take(80).cloned().enumerate() {
        let thumb = this.covers.get(&mut lock(&this.desk), &r);
        col = col.child(
            div()
                .id(("np-up", k))
                .group("np-up-row")
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(6.))
                .rounded(px(8.))
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(cover(thumb, &r, 40., 6.))
                .child(div().flex_1().flex().flex_col().min_w_0().child(div().truncate().child(r.title.clone())).child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())))
                .child(dim(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }, 12.))
                .child(
                    div()
                        .id(("np-up-x", k))
                        .size(px(22.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .invisible()
                        .group_hover("np-up-row", |s| s.visible())
                        .hover(|d| d.bg(rgba(pal().pressed)))
                        .child(symbol("window-close", 11., pal().text_dim))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            lock(&this.desk).list_remove(i);
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).play_at(i);
                    cx.notify();
                })),
        );
    }
    col.into_any_element()
}

/// The booth mixing on its own: the record waiting on the other deck, then the hand queue
/// (the Auto DJ takes from it before choosing for itself). Rows come off the queue; the
/// order and the decks are the booth's.
fn booth_next(this: &mut WetOwl, up: &[(usize, Record)], name: &str, cx: &mut Context<WetOwl>) -> AnyElement {
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pb(px(6.))
        .child(dim(format!("Mixed by {name}"), 12.).flex_1().min_w_0().truncate())
        .child(
            lumen_ui::controls::button("np-open-booth", Some("media-optical"), "Open the Booth")
                .flex_none()
                .on_click(cx.listener(|this, _, _, cx| this.set_posture(crate::Posture::Perform, cx))),
        );
    let mut col = div().id("np-up").flex_1().overflow_y_scroll().flex().flex_col().gap(px(2.)).child(head);
    if up.is_empty() {
        col = col.child(dim("The Auto DJ chooses the next one itself. Play Next or Add to Up Next puts a song here first.", 13.));
    }
    let mut queue_head = false;
    for (k, (i, r)) in up.iter().take(80).cloned().enumerate() {
        let on_deck = i == wo_deskcore::ON_DECK;
        if on_deck {
            col = col.child(dim("On the other deck", 11.).pt(px(4.)));
        } else if !queue_head {
            queue_head = true;
            col = col.child(dim("Queued", 11.).pt(px(8.)));
        }
        let thumb = this.covers.get(&mut lock(&this.desk), &r);
        let id = r.id;
        col = col.child(
            div()
                .id(("np-up", k))
                .group("np-up-row")
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(6.))
                .rounded(px(8.))
                .hover(|d| d.bg(rgba(pal().hover)))
                .child(cover(thumb, &r, 40., 6.))
                .child(div().flex_1().flex().flex_col().min_w_0().child(div().truncate().child(r.title.clone())).child(div().truncate().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())))
                .child(dim(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }, 12.))
                .when(!on_deck, |d| {
                    d.child(
                        div()
                            .id(("np-up-x", k))
                            .size(px(22.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .invisible()
                            .group_hover("np-up-row", |s| s.visible())
                            .hover(|d| d.bg(rgba(pal().pressed)))
                            .tooltip(lumen_ui::controls::tip("Take off the queue"))
                            .child(symbol("window-close", 11., pal().text_dim))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                lock(&this.desk).queue_remove(id);
                                cx.stop_propagation();
                                cx.notify();
                            })),
                    )
                }),
        );
    }
    col.into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn timed_words_are_read_in_order() {
        let l = super::timed("[00:12.50] two\n[00:01.00]one\nplain\n[01:00.00][01:30.00] again");
        assert_eq!(l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["one", "two", "again", "again"]);
        assert!((l[1].0 - 12.5).abs() < 1e-9 && (l[3].0 - 90.0).abs() < 1e-9);
    }
}
