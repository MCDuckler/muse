//! Now Playing, as the Android app's: the cover big on the cover's own colour, the record,
//! its album and artist (a click goes there), the heart; beside it its words (timed ones
//! follow the record, the line sung lit and kept in view) or what comes next.
use gpui::{AnyElement, Context, Div, FontWeight, ScrollHandle, SharedString, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba};
use lumen_ui::controls::{capsule, symbol};
use lumen_ui::theme::*;
use wo_deskcore::{Record, Snapshot};

use crate::library::{Load, heart};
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

fn tab(id: &'static str, label: &str, on: bool) -> gpui::Stateful<Div> {
    capsule(id).px(px(14.)).when(on, |d| d.bg(rgb(pal().accent))).child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(if on { 0xffffff } else { pal().text })).child(label.to_owned()))
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let Some(p) = snap.player.clone() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child("Nothing playing"))
            .child(dim("Pick something on Listen Now, or double-click a song.", 14.))
            .child(capsule("np-home").px(px(16.)).child("Listen Now").on_click(cx.listener(|this, _, _, cx| this.set_page(Page::ListenNow, cx))))
            .into_any_element();
    };
    this.want_favs(cx);
    let rec = p.record.clone();
    let path = this.covers.get(&mut lock(&this.desk), &rec);
    let tint = rec.cover_rgb.unwrap_or(pal().accent);
    let fav = this.lib.favs.contains(&rec.id);
    let id = rec.id;
    let artist = rec.artist.split(", ").next().unwrap_or_default().to_owned();
    let album = rec.tags.album.clone();
    let link = |id: &'static str, t: String, size: f32| div().id(id).text_size(px(size)).text_color(rgb(pal().text_dim)).cursor_pointer().hover(|d| d.text_color(rgb(pal().text)).underline()).truncate().child(t);
    let (a1, a2, al) = (artist.clone(), artist.clone(), album.clone());
    let left = div()
        .w(px(400.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(div().rounded(px(16.)).shadow_lg().child(cover(path, &rec, 400., 16.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .pt(px(8.))
                .child(div().flex_1().min_w_0().truncate().text_size(px(24.)).font_weight(FontWeight::BOLD).child(rec.title.clone()))
                .child(div().id("np-heart").cursor_pointer().child(heart(fav, 22.)).on_click(cx.listener(move |this, _, _, cx| this.toggle_fav(id, cx)))),
        )
        .child(link("np-artist", rec.artist.clone(), 16.).on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Artist { name: a1.clone() }, cx))))
        .when(!album.is_empty(), |d| d.child(link("np-album", album.clone(), 13.).on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Album { name: al.clone(), artist: a2.clone() }, cx)))))
        .child(dim(format!("{} · {} of {} · {} / {}", p.name, p.at + 1, p.len, mmss(p.position), mmss(p.length)), 12.));
    let side = this.now.side;
    let tabs = div()
        .flex()
        .gap(px(6.))
        .child(tab("np-lyrics", "Lyrics", side == Side::Lyrics).on_click(cx.listener(|this, _, _, cx| {
            this.now.side = Side::Lyrics;
            this.now.shown = None;
            cx.notify();
        })))
        .child(tab("np-next", "Up Next", side == Side::UpNext).on_click(cx.listener(|this, _, _, cx| {
            this.now.side = Side::UpNext;
            cx.notify();
        })));
    let body = match side {
        Side::Lyrics => lyrics(this, &rec, p.position, cx),
        Side::UpNext => up_next(this, &p.upcoming, &p.name, cx),
    };
    div()
        .size_full()
        .bg(linear_gradient(180., linear_color_stop(rgba((tint << 8) | 0x55), 0.), linear_color_stop(rgba((tint << 8) | 0x00), 1.)))
        .flex()
        .gap(px(48.))
        .px(px(48.))
        .pt(px(crate::TOP + 20.))
        .pb(px(36.))
        .child(left)
        .child(div().flex_1().min_w_0().h_full().flex().flex_col().gap(px(14.)).child(tabs).child(body))
        .into_any_element()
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

fn up_next(this: &mut WetOwl, up: &[(usize, Record)], name: &str, cx: &mut Context<WetOwl>) -> AnyElement {
    if up.is_empty() {
        return dim("Nothing after this one", 14.).into_any_element();
    }
    let mut col = div().id("np-up").flex_1().overflow_y_scroll().flex().flex_col().gap(px(2.)).child(dim(format!("Playing from {name}"), 12.).pb(px(6.)));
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

#[cfg(test)]
mod tests {
    #[test]
    fn timed_words_are_read_in_order() {
        let l = super::timed("[00:12.50] two\n[00:01.00]one\nplain\n[01:00.00][01:30.00] again");
        assert_eq!(l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["one", "two", "again", "again"]);
        assert!((l[1].0 - 12.5).abs() < 1e-9 && (l[3].0 - 90.0).abs() < 1e-9);
    }
}
