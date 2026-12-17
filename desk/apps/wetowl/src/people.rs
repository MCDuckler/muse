//! People: everybody on the house, what each has on and any jam they host; one person's
//! page with what they played last, their lists (kept in your sidebar with one click)
//! and what they keep.
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb, rgba};
use lumen_ui::controls::placeholder;
use lumen_ui::theme::pal;
use wo_deskcore::{Record, Snapshot};
use wo_house::{People, Person, Someone, TheirPlaylist, Track};

use crate::library::{big_button, count, dim, h1, h2, pill, track_rows};
use crate::{Page, WetOwl, lock};

#[derive(Default)]
pub struct PeopleUi {
    list: Option<Result<People, String>>,
    asked: Option<Instant>,
    /// The person shown: their page, lists and songs (asked together).
    person: Option<(i64, Option<Result<(Person, Vec<TheirPlaylist>, Vec<Track>, i64), String>>)>,
}

impl WetOwl {
    fn want_people(&mut self, cx: &mut Context<Self>) {
        if self.people.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
            return;
        }
        if self.ask_house(cx, |h| h.people(), |this, r| this.people.list = Some(r)) {
            self.people.asked = Some(Instant::now());
        }
    }

    fn want_person(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.people.person.as_ref().is_some_and(|(p, _)| *p == id) {
            return;
        }
        self.people.person = Some((id, None));
        self.ask_house(
            cx,
            move |h| {
                let p = h.person(id)?;
                let lists = h.their_playlists(id)?;
                let songs = h.their_library(id, 0, 100)?;
                Ok((p, lists, songs.items, songs.total))
            },
            move |this, r| {
                if this.people.person.as_ref().is_some_and(|(p, _)| *p == id) {
                    this.people.person = Some((id, Some(r)));
                }
            },
        );
    }

    fn keep_list(&mut self, list: i64, keep: bool, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.save_playlist(list, keep), move |this, r| {
            match r {
                Ok(()) => {
                    if let Some((_, Some(Ok((_, lists, _, _))))) = this.people.person.as_mut() {
                        for l in lists.iter_mut().filter(|l| l.list.id == list) {
                            l.saved = keep;
                        }
                    }
                    lock(&this.desk).refresh_playlists();
                    this.toast(if keep { "Kept in your playlists" } else { "Taken out of your playlists" });
                }
                Err(e) => this.toast(format!("Could not: {e}")),
            }
        });
    }

    /// Forget the person page read (seen anew next time).
    pub fn person_stale(&mut self) {
        self.people.person = None;
    }
}

/// A face: their picture, else their initial on a colour of their own.
fn face(this: &mut WetOwl, name: &str, url: Option<&str>, side: f32) -> AnyElement {
    let path = url.and_then(|u| this.covers.url(&lock(&this.desk), u));
    match path {
        Some(p) => img(p).flex_none().size(px(side)).rounded_full().object_fit(ObjectFit::Cover).into_any_element(),
        None => {
            let h = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            let hues = [0x5e5ce6, 0xff375f, 0x30b0c7, 0xff9f0a, 0x34c759, 0xbf5af2, 0x0a84ff];
            div()
                .flex_none()
                .size(px(side))
                .rounded_full()
                .bg(rgb(hues[h as usize % hues.len()]))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(side * 0.42))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
                .into_any_element()
        }
    }
}

/// "3 days ago" out of the house's ISO time.
pub(crate) fn ago(iso: &str) -> String {
    let Some(t) = crate::played::unix(iso) else { return String::new() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let s = (now - t).max(0);
    match s {
        0..120 => "just now".into(),
        120..7200 => format!("{} minutes ago", s / 60),
        7200..172800 => format!("{} hours ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}

fn what_on(p: &Someone) -> String {
    if let Some(on) = &p.playing {
        let a = on.track.artists.join(", ");
        let t = if a.is_empty() { on.track.title.clone() } else { format!("{} — {a}", on.track.title) };
        return if on.now { format!("Listening to {t}") } else { format!("Lately: {t}") };
    }
    match &p.last_listened {
        Some(t) => format!("Listened {}", ago(t)),
        None => "Has not listened here yet".into(),
    }
}

/// The head of Listen Together's two pages: the jam, and who is here.
pub fn together(this: &WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> gpui::Div {
    let me = cx.entity();
    let at = (this.page == Page::People) as usize;
    let seg = lumen_ui::controls::segmented_text("together", &["Jam", "People"], 84., at, move |i, _, cx| {
        me.update(cx, |this, cx| this.set_page(if i == 0 { Page::Jam } else { Page::People }, cx))
    }, window);
    div().flex().mb(px(10.)).child(seg)
}

pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_people(cx);
    let all = match this.people.list.clone() {
        None => return placeholder("Loading…"),
        Some(Err(e)) => return placeholder(format!("The house could not say who is here: {e}")),
        Some(Ok(p)) => p,
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(26.))
        .max_w(px(900.))
        .child(together(this, window, cx))
        .child(h1("People"))
        .child(dim(format!("{} on this house · what each has on, and any jam to join", if all.people.len() == 1 { "1 person".to_string() } else { format!("{} people", all.people.len()) }), 13.).mb(px(12.)));
    // who is listening now first, then by name (the house's order)
    let mut rows = all.people.clone();
    rows.sort_by_key(|p| (p.id == all.you, !p.playing.as_ref().is_some_and(|o| o.now), p.jam.is_none()));
    for (i, p) in rows.into_iter().enumerate() {
        let you = p.id == all.you;
        let (id, name) = (p.id, p.name.clone());
        let live = p.playing.as_ref().is_some_and(|o| o.now);
        let mut row = div()
            .id(("person", i))
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(10.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(pal().hover)))
            .child(div().relative().child(face(this, &p.name, p.avatar_url.as_deref(), 44.)).when(live, |d| {
                d.child(div().absolute().right(px(-1.)).bottom(px(-1.)).size(px(13.)).rounded_full().border_2().border_color(rgb(pal().window_bg)).bg(rgb(0x34c759)))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if you { format!("{} (you)", p.name) } else { p.name.clone() }))
                    .child(div().truncate().text_size(px(12.)).text_color(rgb(if live { pal().accent } else { pal().text_dim })).child(what_on(&p)))
                    .child(dim(format!("{} · {}", count(p.songs, "song"), count(p.playlists, "playlist")), 11.)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Person { id, name: name.clone() }, cx)));
        if let Some(j) = p.jam.clone().filter(|_| !you) {
            let code = j.code.clone();
            row = row.child(
                pill(SharedString::from(format!("person-jam-{i}")))
                    .px(px(12.))
                    .child(div().text_size(px(12.)).child(format!("Join jam · {}", j.people)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.join_jam(code.clone(), cx);
                    })),
            );
        }
        col = col.child(row);
    }
    div().id("people-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}

pub fn person(this: &mut WetOwl, id: i64, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_person(id, cx);
    this.want_people(cx);
    let (p, mut lists, songs, total) = match this.people.person.clone().and_then(|(_, r)| r) {
        None => return placeholder("Loading…"),
        Some(Err(e)) => return placeholder(format!("Could not read them: {e}")),
        Some(Ok(v)) => v,
    };
    lists.retain(|l| l.list.kind.as_deref() != Some("station"));
    let you = this.people.list.as_ref().and_then(|r| r.as_ref().ok()).map(|l| l.you) == Some(id);
    let someone = this.people.list.as_ref().and_then(|r| r.as_ref().ok()).and_then(|l| l.people.iter().find(|s| s.id == id).cloned());
    let since = p.since.as_deref().map(|s| s.get(..4).unwrap_or(s).to_owned()).map(|y| format!("here since {y} · ")).unwrap_or_default();
    let head = div()
        .flex()
        .items_center()
        .gap(px(18.))
        .child(face(this, &p.name, p.avatar_url.as_deref(), 84.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(dim(if you { "YOU" } else { "PERSON" }, 11.).font_weight(FontWeight::SEMIBOLD))
                .child(h1(p.name.clone()).text_size(px(30.)))
                .child(dim(format!("{since}{} · {} · {} played", count(p.songs, "song"), count(p.playlists, "playlist"), p.played), 13.))
                .children(someone.as_ref().map(|s| div().text_size(px(13.)).text_color(rgb(if s.playing.as_ref().is_some_and(|o| o.now) { pal().accent } else { pal().text_dim })).child(what_on(s)))),
        )
        .children(p.jam.clone().filter(|_| !you).map(|j| {
            let code = j.code.clone();
            big_button("person-jam", "system-users", &format!("Join Their Jam ({})", j.people), true).on_click(cx.listener(move |this, _, _, cx| this.join_jam(code.clone(), cx)))
        }));
    let mut col = div().flex().flex_col().gap(px(26.)).p(px(26.)).child(head);
    if !p.recent.is_empty() {
        let recs: Vec<Record> = p.recent.iter().map(Record::from_house).collect();
        let name = format!("{} played lately", p.name);
        col = col.child(div().flex().flex_col().gap(px(8.)).child(h2("Played Lately")).child(track_rows(this, snap, "person-recent", &name, &recs, true, window, cx)));
    }
    if !lists.is_empty() {
        let mut grid = div().flex().flex_wrap().gap(px(10.));
        for (i, l) in lists.iter().enumerate() {
            let (lid, lname, saved) = (l.list.id, l.list.name.clone(), l.saved);
            let art = l.list.cover_small().and_then(|u| this.covers.url(&lock(&this.desk), &u));
            let thumb = match art {
                Some(a) => img(a).flex_none().size(px(48.)).rounded(px(6.)).object_fit(ObjectFit::Cover).into_any_element(),
                None => div().flex_none().size(px(48.)).rounded(px(6.)).bg(rgba(pal().hover)).flex().items_center().justify_center().child(lumen_ui::controls::symbol("view-list", 18., pal().text_dim)).into_any_element(),
            };
            grid = grid.child(
                div()
                    .id(("their-list", i))
                    .w(px(280.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(8.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(pal().hover)))
                    .child(thumb)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().font_weight(FontWeight::MEDIUM).child(lname.clone())).child(dim(count(l.list.items, "song"), 12.)))
                    .when(!you, |d| {
                        d.child(
                            pill(SharedString::from(format!("their-keep-{i}")))
                                .px(px(10.))
                                .child(div().text_size(px(12.)).child(if saved { "✓ Kept" } else { "Keep" }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.keep_list(lid, !saved, cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_page(Page::Playlist { id: lid, name: lname.clone() }, cx))),
            );
        }
        col = col.child(div().flex().flex_col().gap(px(8.)).child(h2("Playlists")).child(grid));
    }
    if !songs.is_empty() {
        let recs: Vec<Record> = songs.iter().map(Record::from_house).collect();
        let name = format!("{}'s songs", p.name);
        let (r1, r2, n1, n2) = (recs.clone(), recs.clone(), name.clone(), name.clone());
        let more = if total > songs.len() as i64 { format!("the newest {} of {}", songs.len(), total) } else { count(total, "song") };
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(h2("Their Songs"))
                        .child(dim(more, 12.))
                        .child(div().flex_1())
                        .child(big_button("their-play", "media-playback-start", "Play", true).on_click(cx.listener(move |this, _, _, cx| this.play_records(n1.clone(), r1.clone(), 0, false, cx))))
                        .child(big_button("their-shuffle", "media-playlist-shuffle", "Shuffle", false).on_click(cx.listener(move |this, _, _, cx| this.play_records(n2.clone(), r2.clone(), 0, true, cx)))),
                )
                .child(track_rows(this, snap, "person-songs", &name, &recs, true, window, cx)),
        );
    }
    div().id("person-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(col).into_any_element()
}
