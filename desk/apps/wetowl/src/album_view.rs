//! A list's songs grouped by their albums (the list head's view switch): one block an album,
//! its cover large at the left with its name and artist, its songs beside it. Songs in a
//! row from the same album make one block (a playlist keeps its order); a song without an
//! album stands under "Other songs". The blocks are a GPUI `list` (each as tall as its
//! songs), filled as it scrolls; more of a long shelf is asked for near its end.
use std::path::PathBuf;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, ListAlignment, ListState, MouseButton, MouseDownEvent, Window, div, list, prelude::*, px, rgb, rgba};
use lumen_ui::controls::symbol;
use lumen_ui::theme::pal;
use wo_deskcore::{Record, Snapshot};

use crate::music::{Dragged, cover, mmss};
use crate::{WetOwl, lock};

pub struct Grouped {
    /// The list shows blocks by album, not the table.
    pub on: bool,
    state: ListState,
    /// What the blocks were made from: how many rows, the first one's id, the page.
    key: (usize, i64, String),
    /// Each block: where it starts in the shelf's rows, how many.
    groups: Vec<(usize, usize)>,
}

impl Default for Grouped {
    fn default() -> Self {
        Grouped { on: false, state: ListState::new(0, ListAlignment::Top, px(600.)), key: (0, 0, String::new()), groups: vec![] }
    }
}

fn album_of(r: &Record) -> String {
    r.tags.album.trim().to_lowercase()
}

fn blocks(rows: &[Record]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, r) in rows.iter().enumerate() {
        match out.last_mut() {
            Some((s, n)) if album_of(&rows[*s]) == album_of(r) => *n += 1,
            _ => out.push((i, 1)),
        }
    }
    out
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let title = this.page.title();
    let (key, total) = {
        let d = lock(&this.desk);
        let l = d.library();
        ((l.rows.len(), l.rows.first().map_or(0, |r| r.id), title.clone()), l.total)
    };
    if key != this.grouped.key {
        let groups = blocks(&lock(&this.desk).library().rows);
        let old = this.grouped.groups.len();
        // the same shelf, longer: the last block may have grown, the rest follow it
        if key.1 == this.grouped.key.1 && key.2 == this.grouped.key.2 && key.0 > this.grouped.key.0 && old > 0 {
            this.grouped.state.splice(old - 1..old, groups.len() + 1 - old);
        } else {
            this.grouped.state.reset(groups.len());
        }
        this.grouped.groups = groups;
        this.grouped.key = key;
    }
    let playing = snap.player.as_ref().or(snap.booth_view.as_ref()).map(|p| p.record.id);
    let list_id = match &this.page {
        crate::Page::Playlist { id, .. } => Some(*id),
        _ => None,
    };
    list(
        this.grouped.state.clone(),
        cx.processor(move |this: &mut WetOwl, g: usize, window: &mut Window, cx: &mut Context<WetOwl>| {
            let Some(&(start, n)) = this.grouped.groups.get(g) else { return div().into_any_element() };
            let recs: Vec<Record> = {
                let mut d = lock(&this.desk);
                if g + 6 >= this.grouped.groups.len() && (d.library().rows.len() as i64) < total {
                    d.more_rows();
                }
                d.library().rows.iter().skip(start).take(n).cloned().collect()
            };
            let first = recs.first().cloned();
            block(this, g, start, &recs, first, playing, list_id, window, cx)
        }),
    )
    .size_full()
    .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn block(this: &mut WetOwl, g: usize, start: usize, recs: &[Record], first: Option<Record>, playing: Option<i64>, list_id: Option<i64>, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let Some(first) = first else { return div().into_any_element() };
    let art_rec = recs.iter().find(|r| r.cover).cloned().unwrap_or_else(|| first.clone());
    let path: Option<PathBuf> = this.covers.get(&mut lock(&this.desk), &art_rec);
    let has_album = !first.tags.album.trim().is_empty();
    let album = if has_album { first.tags.album.clone() } else { "Other songs".to_string() };
    let artist = first.artist.split(", ").next().unwrap_or_default().to_owned();
    let secs: u32 = recs.iter().map(|r| r.seconds).sum();
    let active = window.is_window_active();
    // the cover as big as the block is long: a lone song does not need a sleeve's worth
    let side: f32 = match recs.len() {
        1 => 80.,
        2 | 3 => 120.,
        _ => 172.,
    };
    let (alb, art2) = (first.tags.album.clone(), artist.clone());
    let left = div()
        .w(px(side.max(150.)))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(div().mb(px(8.)).rounded(px(if side < 100. { 6. } else { 10. })).shadow_md().w(px(side)).child(cover(path, &art_rec, side, if side < 100. { 6. } else { 10. })))
        .child(
            div()
                .id(("ab-name", g))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .line_clamp(2)
                .when(has_album, |d| d.cursor_pointer().hover(|s| s.underline()))
                .child(album)
                .when(has_album, |d| d.on_click(cx.listener(move |this, _, _, cx| this.set_page(crate::Page::Album { name: alb.clone(), artist: art2.clone() }, cx)))),
        )
        .when(has_album, |d| d.child(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).truncate().child(artist.clone())))
        .child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(format!("{} · {} min", crate::downloads::songs(recs.len()), (secs + 30) / 60)));
    let mut songs = div().flex_1().min_w_0().flex().flex_col();
    for (k, r) in recs.iter().enumerate() {
        let i = start + k;
        let sel = this.selected == Some(i);
        let now = playing == Some(r.id);
        let other_artist = !r.artist.is_empty() && r.artist.split(", ").next() != Some(artist.as_str());
        let row = div()
            .id(("ab-row", i))
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(6.))
            .text_size(px(13.))
            .when(sel, |d| d.bg(rgb(if active { pal().accent } else { pal().sel_inactive })).text_color(rgb(0xffffff)))
            .when(!sel && k % 2 == 1, |d| d.bg(rgba(pal().stripe)))
            .when(!r.playable(), |d| d.opacity(0.5))
            .child(
                div()
                    .w(px(22.))
                    .flex()
                    .justify_end()
                    .text_size(px(11.))
                    .text_color(rgb(if sel { 0xffffff } else { pal().text_dim }))
                    .child(if now { symbol("audio-volume-high", 12., if sel { 0xffffff } else { pal().accent }) } else { div().child(format!("{}", k + 1)).into_any_element() }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(div().truncate().when(now && !sel, |d| d.text_color(rgb(pal().accent))).child(r.title.clone()))
                    .when(other_artist, |d| d.child(div().flex_none().max_w(px(220.)).truncate().text_size(px(12.)).text_color(rgb(if sel { 0xffffff } else { pal().text_dim })).child(r.artist.clone()))),
            )
            .child(div().w(px(44.)).flex().justify_end().text_size(px(12.)).text_color(rgb(if sel { 0xffffff } else { pal().text_dim })).child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
            .when(r.playable(), |row| {
                let rec = r.clone();
                row.on_drag(Dragged(rec), |d: &Dragged, _, _, cx| cx.new(|_| d.clone()))
            })
            .when_some(list_id, |row, pid| row.drag_over::<Dragged>(|st, _, _, _| st.border_t_2().border_color(rgb(pal().accent))).on_drop(cx.listener(move |this, dr: &Dragged, _, cx| this.move_row(pid, dr.0.id, i, cx))))
            .on_mouse_down(MouseButton::Right, {
                let r = r.clone();
                cx.listener(move |this, e: &MouseDownEvent, window, cx| this.track_menu(i, r.clone(), e.position, window, cx))
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.selected = Some(i);
                if e.click_count() >= 2 {
                    crate::music::play_row(this, i, cx);
                }
                cx.notify();
            }));
        songs = songs.child(row);
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .px(px(28.))
        .child(div().w_full().flex().gap(px(24.)).py(px(16.)).child(left).child(songs))
        .child(div().h(px(1.)).bg(rgba(pal().separator)))
        .into_any_element()
}
