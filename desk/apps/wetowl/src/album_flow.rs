//! Albums as a Cover Flow: the library's albums across a dark stage, the one in the middle
//! facing, its name and artist under it, and its songs
//! listed under the stage. Scroll or click a cover to bring it to the middle; double-click
//! the middle one to play it.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use gpui::{AnyElement, Bounds, Context, FontWeight, MouseButton, MouseDownEvent, Pixels, ScrollDelta, ScrollEvent, Window, canvas, div, prelude::*, px, rgb};
use lumen_motion::{Params, Spring};
use lumen_ui::theme::*;

use crate::flow::{self, Hits, Item, geometry::Flow, pictures::Pictures};
use crate::library::{Load, cover_record};
use crate::music::mmss;
use crate::{Page, WetOwl, lock};

const STAGE: u32 = 0x0b0b0d;
const TEXT: u32 = 0xf2f2f4;
const DIM: u32 = 0x9c9ca4;
const TRAVEL: Params = Params::new(0.42, 0.88);

pub struct AlbumFlow {
    /// Shown as a flow (not the grid).
    pub on: bool,
    /// Where the flow is (the album index in the middle), and where it is going.
    pos: Spring,
    wheel_at: Option<Instant>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    hits: Rc<RefCell<Hits>>,
    pics: Rc<RefCell<Pictures>>,
    last: Option<Instant>,
}

impl AlbumFlow {
    pub fn new() -> AlbumFlow {
        AlbumFlow {
            on: crate::prefs::word("albums_view").as_deref() == Some("flow"),
            pos: Spring::new(0.0, TRAVEL),
            wheel_at: None,
            bounds: Rc::new(Cell::new(None)),
            hits: Rc::new(RefCell::new(vec![])),
            pics: Rc::new(RefCell::new(Pictures::default())),
            last: None,
        }
    }

    fn go(&mut self, to: f32, n: usize) {
        self.pos.target = to.clamp(0.0, n.saturating_sub(1) as f32);
        self.wheel_at = None;
    }
}

fn hsla(c: u32, a: f32) -> gpui::Hsla {
    let mut h: gpui::Hsla = rgb(c).into();
    h.a = a;
    h
}

pub fn view(this: &mut WetOwl, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let now = Instant::now();
    let af = &mut this.album_flow;
    let dt = af.last.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(0.0).min(0.1);
    af.last = Some(now);
    let sf = window.scale_factor();
    let spent: Vec<_> = af.pics.borrow_mut().spent.drain(..).collect();
    for old in spent {
        cx.drop_image(old, Some(window));
    }
    let n = this.lib.albums.items.len();
    let hi = n.saturating_sub(1) as f32;
    let af = &mut this.album_flow;
    if af.wheel_at.is_some_and(|t| now.duration_since(t).as_secs_f32() > 0.16) {
        af.wheel_at = None;
        af.pos.target = af.pos.target.round().clamp(0.0, hi);
    }
    af.pos.step(dt);
    let pos = af.pos.value;
    let at = af.pos.target.round().clamp(0.0, hi) as usize;
    // more albums as the flow nears the end of those fetched
    if at + 12 >= n {
        this.more_albums(cx);
    }

    // measures
    let vh = window.viewport_size().height.as_f32();
    let w = this.album_flow.bounds.get().map(|b| f32::from(b.size.width)).unwrap_or(1100.0);
    let area_h = ((vh - crate::TOP - 70.0) * 0.6).clamp(280.0, 600.0);
    let side = ((area_h - 84.0) / 1.2).min(w / 3.3).clamp(120.0, 440.0);
    let cy = 22.0 + side * 0.5;
    let fl = Flow::new(side, w * 0.5, cy);
    let room = w * 0.5;

    // pictures of the albums near the middle: their cover songs' big covers
    let items: Vec<Item> = this.lib.albums.items.iter().enumerate().map(|(i, a)| Item { key: flow::pictures::key_of(&format!("{}\u{1}{}", a.name, a.artist)), t: i as f32 - pos, color: 0x2a2a2e }).collect();
    {
        let mut desk = lock(&this.desk);
        let mut pics = this.album_flow.pics.borrow_mut();
        let mut keys = vec![];
        for (i, a) in this.lib.albums.items.iter().enumerate() {
            if (i as f32 - pos).abs() > 9.0 {
                continue;
            }
            let key = items[i].key;
            keys.push(key);
            let Some(tid) = a.cover_track_id else { continue };
            let rec = cover_record(tid);
            if pics.quality(key) < 2 {
                if let Some(b) = this.covers.big(&desk, &rec) {
                    pics.put(key, 2, b.side, &b.rgba);
                } else if pics.quality(key) < 1
                    && let Some(c) = desk.cover(&rec)
                {
                    pics.put(key, 1, c.side, &c.rgba);
                }
            }
        }
        pics.frame(&keys);
    }
    let af = &this.album_flow;
    if !af.pos.settled() || af.wheel_at.is_some() || af.pics.borrow().behind() {
        window.request_animation_frame();
    }

    // the stage
    let (pics, hits, bounds_cell) = (af.pics.clone(), af.hits.clone(), af.bounds.clone());
    let paint_items = items.clone();
    let mut stage = div()
        .id("albums-flow")
        .flex_none()
        .relative()
        .h(px(area_h))
        .mx(px(14.))
        .rounded(px(12.))
        .overflow_hidden()
        .bg(rgb(STAGE))
        .child(
            canvas(move |b, _, _| bounds_cell.set(Some(b)), move |b, _, window, _| {
                let drawn = flow::paint(window, b.origin, &fl, &paint_items, &mut pics.borrow_mut(), room, sf, |_, _, _, _| {});
                *hits.borrow_mut() = drawn;
            })
            .absolute()
            .inset_0(),
        )
        // the floor's edge
        .child(
            div()
                .absolute()
                .left(px(w * 0.08))
                .w(px(w * 0.84))
                .top(px(cy + side * 0.5))
                .h(px(1.))
                .bg(gpui::linear_gradient(90., gpui::linear_color_stop(hsla(0xffffff, 0.0), 0.), gpui::linear_color_stop(hsla(0xffffff, 0.09), 0.5))),
        );
    // the album in the middle: its name, its artist and year
    if let Some(a) = this.lib.albums.items.get(at) {
        let sub = match a.year {
            Some(y) => format!("{} · {y}", a.artist),
            None => a.artist.clone(),
        };
        stage = stage.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(cy + side * 0.5 + side * 0.12))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.))
                .child(div().max_w(px(w * 0.7)).truncate().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(a.name.clone()))
                .child(div().max_w(px(w * 0.7)).truncate().text_size(px(13.)).text_color(rgb(DIM)).child(sub)),
        );
    }
    // the hand
    let (bounds, hits) = (af.bounds.clone(), af.hits.clone());
    let stage = stage
        .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
            let d = match e.delta {
                ScrollDelta::Lines(l) => {
                    let v = if l.x.abs() > l.y.abs() { l.x } else { l.y };
                    -v.signum() * (v.abs() > 0.01) as i32 as f32
                }
                ScrollDelta::Pixels(p) => {
                    let v = if p.x.abs() > p.y.abs() { p.x } else { p.y };
                    -f32::from(v) / (side * 0.2)
                }
            };
            if d != 0.0 {
                let af = &mut this.album_flow;
                af.pos.target = (af.pos.target + d).clamp(-0.4, hi + 0.4);
                af.wheel_at = Some(Instant::now());
                cx.notify();
            }
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
            let Some(b) = bounds.get() else { return };
            let local = (f32::from(e.position.x - b.origin.x), f32::from(e.position.y - b.origin.y));
            let Some(i) = flow::hit(&hits.borrow(), local) else { return };
            let middle = (i as f32 - this.album_flow.pos.target).abs() < 0.5;
            if !middle {
                this.album_flow.go(i as f32, n);
                return cx.notify();
            }
            let Some(a) = this.lib.albums.items.get(i).cloned() else { return };
            let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
            if e.click_count >= 2
                && let Load::Ok(recs) = this.want_detail(&page, cx)
                && !recs.is_empty()
            {
                // played from its first song
                this.play_records(a.name.clone(), recs, 0, false, cx);
            }
            cx.notify();
        }));

    // its songs, once the flow rests on it
    let songs = match this.lib.albums.items.get(at).cloned() {
        Some(a) if this.album_flow.pos.settled() && this.album_flow.wheel_at.is_none() => {
            let page = Page::Album { name: a.name.clone(), artist: a.artist.clone() };
            match this.want_detail(&page, cx) {
                Load::Ok(recs) => {
                    let mut col = div().id("albums-flow-songs").flex_1().min_h_0().overflow_y_scroll().px(px(22.)).pt(px(10.)).pb(px(24.)).flex().flex_col();
                    for (i, r) in recs.iter().enumerate() {
                        let (name, all) = (a.name.clone(), recs.clone());
                        col = col.child(
                            div()
                                .id(("albums-flow-song", i))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .h(px(32.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .when(i % 2 == 1, |d| d.bg(rgba_of(pal().stripe)))
                                .hover(|d| d.bg(rgba_of(pal().hover)))
                                .cursor_pointer()
                                .child(div().w(px(22.)).text_size(px(12.)).text_color(rgb(pal().text_dim)).child(format!("{}", i + 1)))
                                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).child(r.title.clone()))
                                .child(div().text_size(px(12.)).text_color(rgb(pal().text_dim)).child(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }))
                                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                    if e.click_count() >= 2 {
                                        this.play_records(name.clone(), all.clone(), i, false, cx);
                                    }
                                })),
                        );
                    }
                    col.into_any_element()
                }
                Load::Err(e) => div().p(px(22.)).text_color(rgb(pal().text_dim)).child(e).into_any_element(),
                _ => div().p(px(22.)).text_color(rgb(pal().text_dim)).child("Loading…").into_any_element(),
            }
        }
        _ => div().flex_1().into_any_element(),
    };
    div().flex_1().min_h_0().flex().flex_col().child(stage).child(songs).into_any_element()
}

fn rgba_of(c: u32) -> gpui::Rgba {
    gpui::rgba(c)
}
