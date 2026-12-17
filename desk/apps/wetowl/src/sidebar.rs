//! The window's one sidebar, for both postures. Its top: the search field (the music's, or
//! the crate's while performing) and Listen | Perform. Listening: the music player's pages
//! and the playlists. Performing: the booth's rooms (Decks, Board, Show, Plan a Set), then
//! the crate's shelves, the sticks, the playlists and the histories (they open in the
//! browser under the decks). Settings at its foot in both.
use gpui::{AnyElement, Context, Div, MouseButton, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::chrome;
use lumen_ui::controls::{segmented_text, symbol};
use lumen_ui::theme::pal;
use wo_deskcore::Shelf;

use crate::booth::Room;
use crate::{Page, Posture, WetOwl, lock};

pub fn view(this: &mut WetOwl, playlists: &[wo_house::PlaylistSummary], window: &mut Window, cx: &mut Context<WetOwl>) -> Div {
    let perform = this.posture == Posture::Perform;
    let me = cx.entity();
    let switch = segmented_text("posture", &["Listen", "Perform"], 85., perform as usize, move |i, _, cx| {
        me.update(cx, |this, cx| this.set_posture(if i == 0 { Posture::Listen } else { Posture::Perform }, cx));
    }, window);
    let mut body = chrome::sidebar_scroll("sidebar-scroll");
    if perform {
        body = body.children(rooms(this, cx)).children(crate::browser::sidebar_shelves(this, cx));
    } else {
        body = body.children(listen(this, playlists, cx));
    }
    let settings_on = this.page == Page::Settings;
    chrome::sidebar_pane(window)
        .child(search(this, perform))
        .child(div().flex_none().flex().justify_center().mb(px(6.)).child(switch))
        .child(body)
        .child(
            div().flex_none().border_t_1().border_color(rgba(pal().hairline)).pt(px(6.)).pb(px(8.)).child(
                chrome::sidebar_item("nav-settings", "emblem-system", "Settings", settings_on).tooltip(lumen_ui::controls::tip("Settings  (Ctrl ,)")).on_click(cx.listener(|this, _, _, cx| {
                    if this.page == Page::Settings {
                        this.leave_settings(cx);
                    } else {
                        this.set_page(Page::Settings, cx);
                    }
                })),
            ),
        )
}

/// The search field: the music's search, or the crate's while performing (one place, Ctrl F).
fn search(this: &WetOwl, perform: bool) -> Div {
    let input = if perform { this.crate_.input.clone() } else { this.search.clone() };
    div()
        .flex_none()
        .mx(px(10.))
        .mb(px(8.))
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .rounded(px(8.))
        .bg(rgba(pal().hover))
        .child(symbol("system-search", 14., pal().text_dim))
        .child(div().flex_1().min_w_0().overflow_hidden().text_size(px(13.)).child(input))
}

/// Performing: the booth's rooms, one lit (the page), and Plan a Set (its sheet).
fn rooms(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Vec<AnyElement> {
    let on_booth = this.page == Page::Booth;
    let room = this.booth.room;
    let item = |id: &'static str, sym: &str, label: &'static str, r: Room, key: &str, cx: &mut Context<WetOwl>| {
        chrome::sidebar_item(id, sym, label, on_booth && room == r)
            .tooltip(lumen_ui::controls::tip(key.to_owned()))
            .on_click(cx.listener(move |this, _, _, cx| this.set_room(r, cx)))
            .into_any_element()
    };
    vec![
        chrome::sidebar_section("Booth", true).into_any_element(),
        item("nav-decks", "media-optical", "Decks", Room::Performance, "The decks, the mixer and the crate", cx),
        item("nav-board", "view-grid", "Board", Room::Board, "The soundboard's pads", cx),
        item("nav-show", "weather-clear", "Show", Room::Show, "The stage's show  (K)", cx),
        chrome::sidebar_item("nav-plan", "go-jump", "Plan a Set", this.overlay == Some(crate::overlays::Overlay::Set))
            .tooltip(lumen_ui::controls::tip("The set's shape: the energy, the keys, the records"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(crate::overlays::Overlay::Set, cx)))
            .into_any_element(),
    ]
}

/// The music's three places: what is yours and near, what is new to you, everything kept.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Section {
    #[default]
    Home,
    Discover,
    Library,
}

impl Section {
    /// The one `page` is, if it is one (a page opened from a section keeps it lit).
    pub fn of(page: &Page) -> Option<Section> {
        match page {
            Page::Home => Some(Section::Home),
            Page::Discover => Some(Section::Discover),
            p if crate::mylib::is_tab(p) => Some(Section::Library),
            _ => None,
        }
    }
}

/// As many loose playlists as the sidebar shows (the Library has them all).
const FEW: usize = 8;

/// Listening: Home, Discover, Library; the pinned playlists; the few opened last, the
/// folders, and the way to them all (covers, right click, drop a song).
fn listen(this: &mut WetOwl, playlists: &[wo_house::PlaylistSummary], cx: &mut Context<WetOwl>) -> Vec<AnyElement> {
    let pl_art: Vec<Option<std::path::PathBuf>> = {
        let d = lock(&this.desk);
        playlists.iter().map(|p| p.cover_small().and_then(|u| this.covers.url(&d, &u))).collect()
    };
    let ic = |s: &str| symbol(s, 16., pal().accent);
    let current = this.page.clone();
    // lit: the section's own page, or one opened from it
    let section = this.section;
    let opened = matches!(current, Page::Album { .. } | Page::Artist { .. } | Page::Made { .. } | Page::Smart { .. } | Page::Recent);
    let pinned = this.pins.iter().any(|p| crate::places::same(&p.page, &current));
    let item = |id: &'static str, icon: &str, label: &'static str, which: Section, cx: &mut Context<WetOwl>| {
        let lit = Section::of(&current) == Some(which) || (opened && section == which && !pinned);
        chrome::sidebar_item_with(id, ic(icon), label, lit).on_click(cx.listener(move |this, _, _, cx| {
            let page = match which {
                Section::Home => Page::Home,
                Section::Discover => Page::Discover,
                Section::Library => crate::mylib::last_tab(),
            };
            this.set_page(page, cx)
        }))
    };
    let mut out: Vec<AnyElement> = vec![
        item("nav-home", "go-home", "Home", Section::Home, cx).into_any_element(),
        item("nav-discover", "starred", "Discover", Section::Discover, cx).into_any_element(),
        item("nav-library", "library-music", "Library", Section::Library, cx).into_any_element(),
    ];
    this.want_shelves(cx);
    let current_page = this.page.clone();
    // a playlist's row: its face, a right click's menu, songs dropped on it added
    let pl_row = |k: usize, p: &wo_house::PlaylistSummary, indent: bool, cx: &mut Context<WetOwl>| -> AnyElement {
        let art = match pl_art.get(k).cloned().flatten() {
            Some(path) => gpui::img(path).size(px(18.)).rounded(px(4.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => symbol(if p.kind.as_deref() == Some("station") { "radio" } else { "view-queue" }, 16., pal().accent),
        };
        let page = Page::Playlist { id: p.id, name: p.name.clone() };
        let (id, name) = (p.id, p.name.clone());
        let on = page == current_page;
        chrome::sidebar_item_with(format!("nav-pl-{}", p.id), art, SharedString::from(p.name.clone()), on)
            .when(indent, |d| d.pl(px(22.)))
            .on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| this.on_pl_do(&crate::playlists::PlDo(crate::playlists::PlOp::Menu(id, name.clone(), e.position)), window, cx)))
            // a song dropped on a playlist: added to it
            .drag_over::<crate::music::Dragged>(|st, _, _, _| st.bg(rgba(pal().accent << 8 | 0x40)))
            .on_drop(cx.listener(move |this, dr: &crate::music::Dragged, _, cx| {
                if dr.0.id > 0 {
                    lock(&this.desk).add_to_playlist(id, &dr.0);
                    this.toast(format!("“{}” added", dr.0.title));
                    cx.notify();
                }
            }))
            .into_any_element()
    };
    // a group's head: its name and the way to open or close it
    let group = |key: i64, label: String, n: usize, open: bool, cx: &mut Context<WetOwl>| {
        div()
            .id(("pl-group", key as usize))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .mx(px(10.))
            .px(px(8.))
            .rounded(px(8.))
            .text_size(px(13.))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(pal().hover)))
            .child(symbol(if open { "go-down" } else { "go-next" }, 10., pal().text_dim))
            .child(symbol("folder", 15., pal().accent))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(n.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shelves.toggle(key);
                cx.notify();
            }))
    };
    // the pinned, wherever they are filed
    if !this.pins.is_empty() || playlists.iter().any(|p| p.pinned == Some(true)) {
        out.push(chrome::sidebar_section("Pinned", false).into_any_element());
        for (k, p) in playlists.iter().enumerate().filter(|(_, p)| p.pinned == Some(true)) {
            out.push(pl_row(k, p, false, cx));
        }
        for (i, p) in this.pins.clone().into_iter().enumerate() {
            let art = match &p.page {
                Page::Album { .. } => this.id_cover(p.cover, 18., 4.),
                Page::Artist { .. } => this.id_cover(p.cover, 18., 9.),
                Page::Made { .. } => symbol("starred", 16., pal().accent),
                _ => symbol("view-list", 16., pal().accent),
            };
            let page = p.page.clone();
            out.push(
                chrome::sidebar_item_with(format!("nav-pin-{i}"), art, SharedString::from(p.page.title()), crate::places::same(&p.page, &current_page))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_page(page.clone(), cx)))
                    .on_mouse_down(MouseButton::Right, crate::places::menu_on(p.page.clone(), p.cover, cx))
                    .into_any_element(),
            );
        }
    }
    out.push(crate::playlists::section_head(cx).into_any_element());
    // the few opened last; the one open now too, when it is none of them
    // (their order holds while the app runs: a row opened must not move from under the pointer)
    let ids: Vec<i64> = crate::mylib::few(playlists, FEW).into_iter().map(|k| playlists[k].id).collect();
    crate::mylib::hold(&mut this.shelves.few, &ids);
    let mut few: Vec<usize> = this.shelves.few.iter().filter_map(|id| playlists.iter().position(|p| p.id == *id)).collect();
    if let Page::Playlist { id, .. } = &current_page
        && let Some(k) = playlists.iter().position(|p| p.id == *id)
        && playlists[k].pinned != Some(true)
        && !few.contains(&k)
        && !playlists[k].folder_id.is_some_and(|f| this.shelves.open(f))
    {
        few.push(k);
    }
    // (a list in an open folder shows there)
    for k in few.into_iter().filter(|&k| !playlists[k].folder_id.is_some_and(|f| this.shelves.open(f))) {
        out.push(pl_row(k, &playlists[k], false, cx));
    }
    // the folders, each with its lists
    let folders = this.shelves.folders.clone();
    for f in &folders {
        let inside: Vec<(usize, &wo_house::PlaylistSummary)> = playlists.iter().enumerate().filter(|(_, p)| p.folder_id == Some(f.id) && p.pinned != Some(true)).collect();
        let open = this.shelves.open(f.id);
        let (fid, fname) = (f.id, f.name.clone());
        out.push(
            group(f.id, f.name.clone(), inside.len(), open, cx)
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    this.on_pl_do(&crate::playlists::PlDo(crate::playlists::PlOp::FolderMenu(fid, fname.clone(), e.position)), window, cx)
                }))
                .into_any_element(),
        );
        if open {
            for (k, p) in inside {
                out.push(pl_row(k, p, true, cx));
            }
        }
    }
    if !playlists.is_empty() {
        out.push(
            chrome::sidebar_item_with("nav-all-playlists", symbol("view-more", 15., pal().text_dim), "All Playlists", false)
                .text_color(rgb(pal().text_dim))
                .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Playlists, cx)))
                .into_any_element(),
        );
    }
    out
}

impl WetOwl {
    /// Listen or Perform: the music player's last page, or the booth's room.
    pub fn set_posture(&mut self, p: Posture, cx: &mut Context<Self>) {
        if p == self.posture && self.page != Page::Settings {
            return;
        }
        match p {
            Posture::Listen => {
                let to = self.music_page.clone();
                self.set_page(to, cx);
            }
            Posture::Perform => self.set_page(Page::Booth, cx),
        }
    }

    /// One of the booth's rooms.
    pub fn set_room(&mut self, r: Room, cx: &mut Context<Self>) {
        self.booth.room = r;
        if self.page != Page::Booth {
            self.set_page(Page::Booth, cx);
        }
        cx.notify();
    }

    /// Back from Settings to where it was opened.
    pub fn leave_settings(&mut self, cx: &mut Context<Self>) {
        if self.posture == Posture::Listen && self.nav.can_back() {
            return self.go_back(cx);
        }
        self.set_posture(self.posture, cx);
    }

    /// Whether the sidebar shows: hidden by hand, or by default when the window is too
    /// narrow for it (beside the decks, or beside a page of music).
    pub fn sidebar_shown(&self) -> bool {
        match self.posture {
            Posture::Listen => self.side_hand[0].unwrap_or(self.win_w >= LISTEN_SIDEBAR_MIN),
            Posture::Perform => self.side_hand[1].unwrap_or(self.win_w >= PERFORM_SIDEBAR_MIN),
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let k = (self.posture == Posture::Perform) as usize;
        let shown = self.sidebar_shown();
        self.side_hand[k] = Some(!shown);
        cx.notify();
    }

    /// A list the shelf of the crate shows (from the music: a playlist into the booth).
    pub fn crate_shelf(&self) -> Shelf {
        lock(&self.desk).crate_library().shelf.clone()
    }
}

/// The window's width under which the music hides the sidebar by default (the toolbar's
/// button still shows it).
pub const LISTEN_SIDEBAR_MIN: f32 = 1000.;

/// The window's width under which the booth hides the sidebar by default.
pub const PERFORM_SIDEBAR_MIN: f32 = 1440.;
