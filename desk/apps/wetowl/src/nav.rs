//! Getting about the music: the pages gone through (Back and Forward: the toolbar's
//! buttons, Alt+←/→, a mouse's side buttons), each left with where it was scrolled to, its
//! row and its filter, so coming back finds it as it was.
use gpui::{Context, Pixels, Point, ScrollHandle, UniformListScrollHandle};

use crate::{Page, Posture, WetOwl};

/// A page as it was left.
#[derive(Clone)]
struct Stop {
    page: Page,
    /// A page that scrolls as one piece, a grid: how far. The songs table: its top row.
    at: Point<Pixels>,
    grid: Point<Pixels>,
    row: usize,
    selected: Option<usize>,
    filter: String,
}

#[derive(Default)]
pub struct Nav {
    back: Vec<Stop>,
    forward: Vec<Stop>,
    /// The page's own scroll (those that scroll as one piece).
    pub scroll: ScrollHandle,
    /// The albums' grid, the artists' list.
    pub grid: UniformListScrollHandle,
    /// The rows of cards that scroll sideways, by page and row.
    strips: std::collections::HashMap<String, ScrollHandle>,
}

/// As many pages as Back remembers.
const MOST: usize = 60;

impl Nav {
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// A page gone for good (its playlist deleted): never come back to.
    pub fn forget(&mut self, gone: impl Fn(&Page) -> bool) {
        self.back.retain(|s| !gone(&s.page));
        self.forward.retain(|s| !gone(&s.page));
    }

    /// A page under another name (its playlist renamed).
    pub fn rename(&mut self, f: impl Fn(&mut Page)) {
        self.back.iter_mut().chain(self.forward.iter_mut()).for_each(|s| f(&mut s.page));
    }
}

fn push(to: &mut Vec<Stop>, s: Stop) {
    to.push(s);
    if to.len() > MOST {
        to.remove(0);
    }
}

impl WetOwl {
    /// The sideways scroll of the row `id` on this page.
    pub fn strip_scroll(&mut self, id: &str) -> ScrollHandle {
        self.nav.strips.entry(format!("{:?}/{id}", self.page)).or_default().clone()
    }

    fn stop(&self) -> Stop {
        let top = -self.songs_scroll.0.borrow().base_handle.offset().y.as_f32();
        Stop {
            page: self.page.clone(),
            at: self.nav.scroll.offset(),
            grid: self.nav.grid.0.borrow().base_handle.offset(),
            row: (top / lumen_ui::theme::ROW_H).round().max(0.) as usize,
            selected: self.selected,
            filter: self.filter_q.clone(),
        }
    }

    /// Opens `page`; the one left can be come back to. (The booth is no stop on the way:
    /// Listen | Perform switches to and from it.)
    pub fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        // an album saved elsewhere with nothing of it here: as a service has it
        if let Page::Album { name, artist } = &page
            && let Some(cover) = self.lib.only_saved(name, artist)
        {
            return self.open_album_named(name, artist, cover, cx);
        }
        if page != self.page && page != Page::Booth && self.page != Page::Booth {
            let s = self.stop();
            push(&mut self.nav.back, s);
            self.nav.forward.clear();
        }
        self.show_page(page, cx);
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        self.go(true, cx);
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.go(false, cx);
    }

    /// Back, or home when there is nowhere to go back to.
    pub fn back_or_home(&mut self, cx: &mut Context<Self>) {
        if self.nav.can_back() { self.go_back(cx) } else { self.set_page(Page::Home, cx) }
    }

    fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.posture == Posture::Perform {
            return;
        }
        let Some(to) = (if back { self.nav.back.pop() } else { self.nav.forward.pop() }) else { return };
        let s = self.stop();
        push(if back { &mut self.nav.forward } else { &mut self.nav.back }, s);
        self.show_page(to.page.clone(), cx);
        self.nav.scroll.set_offset(to.at);
        self.nav.grid.0.borrow().base_handle.set_offset(to.grid);
        if to.page.is_list() {
            self.selected = to.selected;
            if !to.filter.is_empty() {
                self.filter_q = to.filter.clone();
                if let Some(f) = &self.list_filter {
                    f.update(cx, |f, cx| f.set_text(&to.filter, cx));
                }
            } else if to.row > 0 {
                self.pick.go_to(to.row, to.selected);
            }
        }
        match to.page {
            // the field says again what was searched for
            Page::Search(q) => self.search.update(cx, |f, cx| f.set_text(&q, cx)),
            Page::Found { key, .. } => self.reopen_found(&key, cx),
            _ => {}
        }
        cx.notify();
    }
}
