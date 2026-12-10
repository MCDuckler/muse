//! WetOwl: the music player and the DJ desk in one app, on GPUI + lumen-ui, so it looks like
//! Lumen's own apps (Files). Lumen's Music app on Linux; the same app, same look, standalone
//! on Windows. Plan: ~/.claude/plans/wetowl-music-player.md.
//!
//! P0 spike: the window and its sidebar (Music | Perform), the Desk core ticking on its own
//! clock, and the booth's two rekordbox waveform lanes drawn through a GPUI canvas at the
//! display's rate, with the frame times shown (and printed by `--smoke SECS`).
//!
//! Flags: `--page music|booth`, `--autoplay` (the Desk's bench start: records on both decks,
//! playing), `--smoke SECS` (quit after SECS, printing frame stats), `--size WxH`.

mod booth;
mod browser;
mod overlays;
mod plan;
mod board;
mod show;
mod rotation;
mod faves;
mod scene;
mod stills;
mod video;
mod type3d;
mod side;
mod covers;
mod frames;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(windows)]
mod smtc;
mod music;
mod library;
mod album_view;
mod toolbar;
mod settings;
mod downloads;
mod connect;
mod equalizer;
mod search;
mod nowplaying;
mod playlists;
mod paint;
mod wave;
mod prefs;
mod wake;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use gpui::{App, Context, Entity, FocusHandle, Render, SharedString, UniformListScrollHandle, Window, actions, div, prelude::*, px, rgb};
use lumen_ui::{chrome, theme::*};
use lumen_ui::input::{InputEvent, TextInput};
use wo_deskcore::{Desk, Shelf};

actions!(wetowl, [Quit, TogglePlay, NextTrack, PrevTrack, FocusSearch, SelectUp, SelectDown, PlaySelected]);

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Page {
    /// Music: what plays, big, and what comes next.
    ListenNow,
    /// Music: every record on the house.
    Songs,
    /// Music: one of this person's playlists.
    Playlist { id: i64, name: String },
    /// Music: what the toolbar's search found.
    Search(String),
    /// Music: every song the search found in the library (the table).
    SearchSongs(String),
    /// Music: a record or a list found elsewhere (its key, its title).
    Found { key: String, title: String },
    /// Music: every album, as covers.
    Albums,
    /// Music: every artist.
    Artists,
    /// Music: an album's page.
    Album { name: String, artist: String },
    /// Music: an artist's page.
    Artist { name: String },
    /// Music: what was played lately.
    Recent,
    /// Music: the record playing, big: its words, up next.
    NowPlaying,
    /// Music: the equalizer.
    Equalizer,
    /// Music: listening together.
    Jam,
    /// Music: the songs kept on this computer.
    Downloads,
    /// Music: its settings.
    Settings,
    /// Perform: the decks.
    Booth,
}

impl Page {
    fn named(s: &str) -> Option<Page> {
        match s {
            "music" | "listen" => Some(Page::ListenNow),
            "songs" => Some(Page::Songs),
            "albums" => Some(Page::Albums),
            "artists" => Some(Page::Artists),
            "recent" => Some(Page::Recent),
            "now" | "playing" => Some(Page::NowPlaying),
            "eq" | "equalizer" => Some(Page::Equalizer),
            "jam" => Some(Page::Jam),
            "downloads" => Some(Page::Downloads),
            "settings" => Some(Page::Settings),
            "booth" | "perform" => Some(Page::Booth),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Page::ListenNow => "Listen Now".into(),
            Page::Songs => "Songs".into(),
            Page::Playlist { name, .. } => name.clone(),
            Page::Search(q) => format!("“{q}”"),
            Page::SearchSongs(q) => format!("Songs: “{q}”"),
            Page::Found { title, .. } => title.clone(),
            Page::Albums => "Albums".into(),
            Page::Artists => "Artists".into(),
            Page::Album { name, .. } => name.clone(),
            Page::Artist { name } => name.clone(),
            Page::Recent => "Recently Played".into(),
            Page::NowPlaying => "Now Playing".into(),
            Page::Equalizer => "Equalizer".into(),
            Page::Jam => "Jam".into(),
            Page::Downloads => "Downloads".into(),
            Page::Settings => "Settings".into(),
            Page::Booth => "Booth".into(),
        }
    }

    pub fn is_music(&self) -> bool {
        !matches!(self, Page::Booth)
    }

    /// A page with the songs table.
    pub fn is_list(&self) -> bool {
        matches!(self, Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_))
    }
}

pub type SharedDesk = Arc<Mutex<Desk>>;

pub fn lock(desk: &SharedDesk) -> std::sync::MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct WetOwl {
    pub desk: SharedDesk,
    pub page: Page,
    /// The booth opening or closing: since when, and the page it comes from.
    shift: Option<(Instant, Page)>,
    focus: FocusHandle,
    frames: frames::Frames,
    pub search: Entity<TextInput>,
    pub songs_scroll: UniformListScrollHandle,
    pub selected: Option<usize>,
    pub covers: covers::Covers,
    /// The music player's library (what the house said).
    pub lib: library::Lib,
    pub found: search::SearchState,
    pub now: nowplaying::NowState,
    pub link: connect::Link,
    pub dl: downloads::Downloads,
    pub grouped: album_view::Grouped,
    /// The page Now Playing was opened from (its way back).
    pub back_page: Option<Page>,
    /// The playlist prompt open (new, rename, delete).
    pub pl_prompt: Option<playlists::Prompt>,
    /// A row selected in one of the library's lists: (the list, the row).
    pub lib_sel: Option<(&'static str, usize)>,
    /// The row the track menu was opened on.
    pub menu_target: Option<(usize, wo_deskcore::Record)>,
    pub booth: booth::BoothState,
    /// The booth's browser.
    pub crate_: browser::Crate,
    pub board: board::BoardState,
    pub show: show::ShowState,
    pub faves: faves::FavesState,
    pub show_scene: Option<String>,
    pub scene: scene::SceneState,
    pub side: side::SideState,
    /// The page over the booth, if any.
    pub overlay: Option<overlays::Overlay>,
    pub overlays: overlays::OverlayState,
    /// The Desk's settings (desk.json, the egui Desk's too).
    pub prefs: wo_deskcore::Prefs,
    /// What was said lately, each until its time is up.
    pub toasts: Vec<(String, Instant)>,
}

impl WetOwl {
    fn new(desk: SharedDesk, page: Page, window: &mut Window, cx: &mut Context<Self>) -> WetOwl {
        let search = cx.new(|cx| TextInput::new("", "Search", cx).bare());
        cx.subscribe_in(&search, window, |this: &mut WetOwl, input, ev: &InputEvent, _window, cx| {
            if matches!(ev, InputEvent::Submit) {
                let q = input.read(cx).text().to_string();
                if !q.trim().is_empty() {
                    if this.page == Page::Booth {
                        // the booth's browser finds it; the booth stays
                        lock(&this.desk).open_shelf(Shelf::Search(q));
                        this.selected = None;
                        cx.notify();
                    } else {
                        this.set_page(Page::Search(q), cx);
                    }
                }
            }
        })
        .detach();
        let mut w = WetOwl {
            desk,
            page: Page::ListenNow,
            focus: cx.focus_handle(),
            frames: frames::Frames::default(),
            shift: None,
            search,
            songs_scroll: UniformListScrollHandle::new(),
            selected: None,
            covers: covers::Covers::default(),
            menu_target: None,
            lib: library::Lib::default(),
            found: search::SearchState::default(),
            now: nowplaying::NowState::default(),
            link: connect::Link::default(),
            dl: downloads::Downloads::new(),
            grouped: Default::default(),
            back_page: None,
            pl_prompt: None,
            lib_sel: None,
            booth: booth::BoothState::default(),
            crate_: browser::Crate::new(window, cx),
            board: board::BoardState::new(window, cx),
            show: show::ShowState::new(window, cx),
            faves: faves::FavesState::new(window, cx),
            show_scene: None,
            scene: scene::SceneState::new(window, cx),
            side: side::SideState::default(),
            overlay: None,
            overlays: overlays::OverlayState::default(),
            prefs: wo_deskcore::Prefs::read(),
            toasts: Vec::new(),
        };
        w.set_page(page, cx);
        w
    }

    /// Says `s` for a few seconds at the window's foot.
    pub fn toast(&mut self, s: impl Into<String>) {
        self.toasts.push((s.into(), Instant::now()));
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Up / down a row in a song list, kept in view.
    fn move_selection(&mut self, by: i64, cx: &mut Context<Self>) {
        if self.page == Page::Booth {
            return self.crate_step(by, cx);
        }
        if !self.page.is_list() {
            return;
        }
        let n = lock(&self.desk).library().rows.len() as i64;
        if n == 0 {
            return;
        }
        let i = match self.selected {
            Some(i) => (i as i64 + by).clamp(0, n - 1),
            None => 0,
        } as usize;
        self.selected = Some(i);
        self.songs_scroll.scroll_to_item(i, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    /// The open list's shelf asked again (after the house changed it).
    pub fn reopen_list(&mut self) {
        let shelf = match &self.page {
            Page::Songs => Some(Shelf::All),
            Page::Playlist { id, name } => Some(Shelf::Playlist { id: *id, name: name.clone() }),
            Page::Search(q) | Page::SearchSongs(q) => Some(Shelf::Search(q.clone())),
            _ => None,
        };
        if let Some(shelf) = shelf {
            lock(&self.desk).open_shelf(shelf);
        }
    }

    pub fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if matches!(page, Page::NowPlaying | Page::Equalizer) && self.page != page && !matches!(self.page, Page::NowPlaying | Page::Equalizer) && self.page.is_music() {
            self.back_page = Some(self.page.clone());
        }
        // a list page opens its shelf on the Desk (the crate's, shared with the booth)
        let shelf = match &page {
            Page::Songs => Some(Shelf::All),
            Page::Playlist { id, name } => Some(Shelf::Playlist { id: *id, name: name.clone() }),
            Page::Search(q) | Page::SearchSongs(q) => Some(Shelf::Search(q.clone())),
            _ => None,
        };
        if let Some(shelf) = shelf {
            lock(&self.desk).open_shelf(shelf);
            self.selected = None;
            self.songs_scroll = UniformListScrollHandle::new();
        }
        self.page = page;
        cx.notify();
    }
}


impl WetOwl {
    /// One page as the window shows it: the sidebar and its column (the booth: the window to
    /// itself). Drawn twice while the booth opens or closes.
    fn page_layer(&mut self, snap: &wo_deskcore::Snapshot, playlists: &[wo_house::PlaylistSummary], window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let content = match &self.page {
            Page::ListenNow => library::listen_now(self, snap, cx),
            Page::NowPlaying => nowplaying::view(self, snap, window, cx),
            Page::Equalizer => equalizer::view(self, window, cx),
            Page::Jam => connect::jam_page(self, snap, window, cx),
            Page::Downloads => downloads::view(self, snap, window, cx),
            Page::Settings => settings::view(self, snap, window, cx),
            Page::Albums => library::albums(self, window, cx),
            Page::Artists => library::artists(self, window, cx),
            Page::Album { .. } | Page::Artist { .. } | Page::Recent => library::detail(self, snap, window, cx),
            Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_) => music::songs(self, &snap, window, cx).into_any_element(),
            Page::Search(q) => {
                let q = q.clone();
                search::view(self, &q, snap, window, cx)
            }
            Page::Found { .. } => search::found_page(self, cx),
            Page::Booth => {
                if let Some(z) = booth::ZOOM.take() {
                    self.booth.zoom = z;
                }
                let browser = browser::view(self, &snap, cx);
                let side = side::view(self, &snap, window, cx);
                booth::page(self, &snap, browser, side, window, cx)
            }
        };
        let pl_head = playlists::section_head(cx);
        let in_booth = self.page == Page::Booth;
        let booth_shelf = in_booth.then(|| lock(&self.desk).library().shelf.clone());
        // each playlist's own face (the house draws it from its records), small
        let pl_art: Vec<Option<std::path::PathBuf>> = {
            let d = lock(&self.desk);
            playlists.iter().map(|p| p.cover_small().and_then(|u| self.covers.url(&d, &u))).collect()
        };
        let ic = |s: &str| lumen_ui::controls::symbol(s, 16., pal().accent);
        let item = |id: SharedString, icon: gpui::AnyElement, label: SharedString, page: Page, current: &Page| {
            // in the booth a list lights when its browser shows it
            let on = match (&booth_shelf, &page) {
                (Some(Shelf::Playlist { id: a, .. }), Page::Playlist { id: b, .. }) => a == b,
                (Some(Shelf::All), Page::Songs) => true,
                (Some(_), _) => page == *current && !matches!(page, Page::Booth) || (matches!(page, Page::Booth) && matches!(booth_shelf, Some(Shelf::Queue | Shelf::Fits { .. } | Shelf::Similar { .. } | Shelf::Check | Shelf::Search(_) | Shelf::History { .. } | Shelf::Usb { .. }))),
                _ => page == *current,
            };
            chrome::sidebar_item_with(id, icon, label, on).on_click(cx.listener(move |this, _, _, cx| {
                if this.page == Page::Booth {
                    let shelf = match &page {
                        Page::Playlist { id, name } => Some(Shelf::Playlist { id: *id, name: name.clone() }),
                        Page::Songs => Some(Shelf::All),
                        _ => None,
                    };
                    if let Some(s) = shelf {
                        return this.booth_open_shelf(s, cx);
                    }
                }
                this.set_page(page.clone(), cx)
            }))
        };
        let mut nav = chrome::sidebar_scroll("sidebar-scroll")
            .child(chrome::sidebar_section("Music", true))
            .child(item("nav-listen".into(), ic("audio-x-generic"), "Listen Now".into(), Page::ListenNow, &self.page))
            .child(item("nav-songs".into(), ic("library-music"), "Songs".into(), Page::Songs, &self.page))
            .child(item("nav-albums".into(), ic("media-optical"), "Albums".into(), Page::Albums, &self.page))
            .child(item("nav-artists".into(), ic("microphone"), "Artists".into(), Page::Artists, &self.page))
            .child(item("nav-recent".into(), ic("document-open-recent"), "Recently Played".into(), Page::Recent, &self.page))
            .child(item("nav-downloads".into(), ic("folder-download"), "Downloads".into(), Page::Downloads, &self.page))
            .child(item("nav-jam".into(), ic("system-users"), if self.link.jam.is_some() { "Jam · live".into() } else { "Jam".into() }, Page::Jam, &self.page))
            .child(chrome::sidebar_section("Perform", false))
            .child(item("nav-booth".into(), ic("audio-headphones"), "Booth".into(), Page::Booth, &self.page))
            .child(item("nav-settings".into(), ic("preferences-system"), "Settings".into(), Page::Settings, &self.page));
        nav = nav.child(pl_head);
        for (k, p) in playlists.iter().enumerate() {
            let art = match pl_art.get(k).cloned().flatten() {
                Some(path) => gpui::img(path).size(px(18.)).rounded(px(4.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
                None => ic("view-queue"),
            };
            let page = Page::Playlist { id: p.id, name: p.name.clone() };
            let (id, name) = (p.id, p.name.clone());
            nav = nav.child(
                item(format!("nav-pl-{}", p.id).into(), art, p.name.clone().into(), page, &self.page)
                    .on_mouse_down(gpui::MouseButton::Right, move |e: &gpui::MouseDownEvent, window, cx| playlists::menu(id, &name, e.position, window, cx))
                    // a song dropped on a playlist: added to it
                    .drag_over::<music::Dragged>(|st, _, _, _| st.bg(gpui::rgba(lumen_ui::theme::pal().accent << 8 | 0x40)))
                    .on_drop(cx.listener(move |this, dr: &music::Dragged, _, cx| {
                        if dr.0.id > 0 {
                            lock(&this.desk).add_to_playlist(id, &dr.0);
                            this.toast(format!("“{}” added", dr.0.title));
                            cx.notify();
                        }
                    })),
            );
        }
        let sidebar = chrome::sidebar_pane(window).child(toolbar::sidebar_search(self)).child(nav);
        let music = self.page.is_music();
        if music {
            // the toolbar floats over the page (its glass refracts what scrolls under it)
            let tb = chrome::toolbar()
                .child(toolbar::transport(self, snap, cx))
                .child(div().flex_1().min_w(px(8.)))
                .child(toolbar::lcd(self, snap, window, cx))
                .child(div().flex_1().min_w(px(8.)))
                .child(toolbar::side(self, snap, window, cx))
                .child(chrome::caption_buttons(window));
            let list_page = matches!(self.page, Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_) | Page::Albums | Page::Artists);
            return chrome::window_root()
                .absolute()
                .inset_0()
                .child(sidebar)
                .child(
                    chrome::main_column()
                        .relative()
                        .child(div().absolute().inset_0().overflow_hidden().when(list_page, |d| d.pt(px(TOP))).child(content))
                        .child(chrome::scroll_edge().child(tb).child(chrome::scroll_edge_fade()))
                        .when(std::env::var_os("WETOWL_FRAMES").is_some(), |c| c.child(div().absolute().bottom_0().left_0().right_0().child(chrome::status_bar().child(self.frames.summary())))),
                );
        }
        // the booth: the same frame, the music's sidebar beside it (hidden, the decks have
        // the window), its own controls in the glass toolbar
        let with_side = self.prefs.booth_sidebar;
        let side_btn = lumen_ui::controls::round_button("bt-sidebar", "view-list", 32., 15.)
            .tooltip(lumen_ui::controls::tip(if with_side { "Hide the sidebar" } else { "Show the sidebar" }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.prefs.booth_sidebar = !this.prefs.booth_sidebar;
                this.prefs.save();
                cx.notify();
            }));
        chrome::window_root()
            .absolute()
            .inset_0()
            .when(with_side, |r| r.child(sidebar))
            .child(
                chrome::main_column()
                    .child(
                        chrome::toolbar()
                            .when(!with_side, |t| t.child(div().pl(px(8.)).child(chrome::traffic_lights(window))))
                            .child(side_btn)
                            .child(booth::toolbar(self, snap, window, cx))
                            .child(chrome::caption_buttons(window)),
                    )
                    .child(div().flex_1().min_h_0().overflow_hidden().rounded(px(lumen_ui::theme::PANE_RADIUS)).child(content))
                    .child(div().h(px(lumen_ui::theme::INSET))),
            )
    }
}

/// The room a page leaves at its top for the toolbar floating over it.
pub const TOP: f32 = lumen_ui::theme::TOOLBAR_H;

/// How long the booth takes to rise or sink.
const SHIFT_SECS: f32 = 0.38;

impl Render for WetOwl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames.mark();
        let (snap, playlists) = {
            let mut d = lock(&self.desk);
            // the stage's picture as smooth as the show while the booth shows it; else a few
            // a second (for the wallpaper's glass)
            let big = self.page == Page::Booth && self.booth.room == booth::Room::Show;
            if std::mem::take(&mut self.side.seen) && big {
                d.want_stage_pictures(30, 1280);
            } else if big || std::mem::take(&mut self.side.seen) {
                d.want_stage_pictures(60, 480);
            } else {
                d.want_stage_pictures(10, 640);
            }
            (d.snapshot(), d.library().playlists.clone())
        };
        self.link_tick(&snap, cx);
        // Decks or the player moving: draw every frame the display gives; else the slow
        // refresh of the watch loop.
        let moving = snap.decks.iter().any(|k| k.playing) || snap.player.as_ref().is_some_and(|p| p.playing);
        if moving {
            window.request_animation_frame();
        }
        let shift = self.shift.clone().and_then(|(at, from)| {
            let t = at.elapsed().as_secs_f32() / SHIFT_SECS;
            (t < 1.0).then_some((t, from))
        });
        if shift.is_none() {
            self.shift = None;
        }
        let top = self.page_layer(&snap, &playlists, window, cx);
        let mut layers: Vec<gpui::AnyElement> = vec![];
        match shift {
            None => layers.push(top.into_any_element()),
            Some((t, from)) => {
                window.request_animation_frame();
                // the page left drawn under (or over) it as it was
                let now = std::mem::replace(&mut self.page, from);
                let other = self.page_layer(&snap, &playlists, window, cx);
                self.page = now;
                let opening = self.page == Page::Booth;
                let (music, booth) = if opening { (other, top) } else { (top, other) };
                // eased: quick off the mark, settling in
                let e = 1.0 - (1.0 - t).powi(3);
                let k = if opening { e } else { 1.0 - e };
                let h = window.viewport_size().height.as_f32();
                layers.push(music.into_any_element());
                layers.push(div().absolute().inset_0().bg(gpui::black().opacity(0.45 * k)).into_any_element());
                layers.push(booth.absolute().top(px((1.0 - k) * h * 0.18)).left_0().right_0().h(px(h)).opacity(k.clamp(0.0, 1.0)).into_any_element());
            }
        }
        div()
            .size_full()
            .relative()
            .bg(rgb(pal().window_bg))
            .text_color(gpui::Hsla::from(rgb(pal().text)))
            .font_family(lumen_ui::theme::FONT)
            .key_context("WetOwl")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_track_do))
            .on_action(cx.listener(Self::on_set_fade))
            .on_action(cx.listener(Self::on_booth_pick))
            .on_action(cx.listener(Self::on_crate_do))
            .on_action(cx.listener(Self::on_overlay_pick))
            .on_action(cx.listener(Self::on_booth_key))
            .on_action(cx.listener(Self::on_fave_do))
            .on_action(cx.listener(Self::on_scene_do))
            .on_action(cx.listener(Self::on_pl_do))
            .on_action(cx.listener(Self::on_eq_do))
            .on_action(cx.listener(Self::on_setting_pick))
            .on_action(cx.listener(Self::on_sort_pick))
            .on_key_down(cx.listener(Self::board_key_down))
            .on_key_up(cx.listener(Self::board_key_up))
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| {
                if this.page == Page::Booth {
                    // the booth's Space: mix now (the v1 booth's map)
                    lock(&this.desk).mix_now();
                    return cx.notify();
                }
                this.t_toggle(cx);
            }))
            .on_action(cx.listener(|this, _: &NextTrack, _, cx| this.t_next(cx)))
            .on_action(cx.listener(|this, _: &PrevTrack, _, cx| this.t_back(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let input = if this.page == Page::Booth { &this.crate_.input } else { &this.search };
                let f = gpui::Focusable::focus_handle(input.read(cx), cx);
                window.focus(&f, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| {
                if this.page == Page::Booth {
                    return this.crate_load(None, cx);
                }
                if let Some(i) = this.selected.filter(|_| this.page.is_list()) {
                    music::play_row(this, i);
                    cx.notify();
                }
            }))
            .children(layers)
            .children(overlays::view(self, window, cx))
            .children(playlists::prompt_view(self, cx))
            .children(connect::devices_view(self, &snap, cx))
            .child({
                overlays::update_note(self);
                toasts(&mut self.toasts)
            })
            .child(lumen_ui::glass::layer())
    }
}

/// What was said lately, at the window's foot (each 4 s).
fn toasts(t: &mut Vec<(String, Instant)>) -> gpui::AnyElement {
    t.retain(|(_, at)| at.elapsed() < Duration::from_secs(4));
    if t.is_empty() {
        return div().into_any_element();
    }
    div()
        .absolute()
        .bottom(px(48.))
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .children(t.iter().map(|(s, _)| {
            div()
                .px(px(14.))
                .py(px(7.))
                .rounded(px(10.))
                .bg(gpui::rgba(pal().menu_solid))
                .border_1()
                .border_color(gpui::rgba(pal().separator))
                .shadow_lg()
                .text_size(px(12.5))
                .text_color(rgb(pal().text))
                .child(s.clone())
        }))
        .into_any_element()
}

/// Following rekordbox when the settings say so (or `--follow rekordbox`): the music
/// folders and rkbx_link the settings chose (`--music <dir>`… instead, for this run) and
/// `--rkbx <addr>`.
fn follow_options(prefs: &wo_deskcore::Prefs, args: &[String]) -> Option<wo_deskcore::FollowOptions> {
    let after = |name: &str| args.windows(2).filter(|w| w[0] == name).map(|w| w[1].clone()).collect::<Vec<_>>();
    if !prefs.follow_rekordbox && !after("--follow").iter().any(|v| v == "rekordbox") {
        return None;
    }
    let mut o = wo_deskcore::FollowOptions { music: prefs.music(), rkbx_link: prefs.rkbx_link.clone(), ..Default::default() };
    let music: Vec<std::path::PathBuf> = after("--music").into_iter().map(Into::into).collect();
    if !music.is_empty() {
        o.music = music;
    }
    if let Some(addr) = after("--rkbx").pop() {
        o.addr = addr;
    }
    Some(o)
}

/// The Desk's own clock, as the egui Desk's: a tick every few ms (sooner when a controller
/// rings), whatever the window does.
fn keep_time(desk: SharedDesk, stop: Arc<AtomicBool>) {
    let bell = lock(&desk).doorbell();
    thread::Builder::new()
        .name("desk clock".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                lock(&desk).tick();
                match &bell {
                    Some(b) => {
                        if b.wait(Duration::from_millis(4)) {
                            thread::sleep(Duration::from_millis(1).saturating_sub(t0.elapsed()));
                        }
                    }
                    None => thread::sleep(Duration::from_millis(4)),
                }
            }
        })
        .expect("desk clock");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
    let page = flag("--page").as_deref().and_then(Page::named).unwrap_or(Page::ListenNow);
    let autoplay = args.iter().any(|a| a == "--autoplay");
    let smoke: Option<f64> = flag("--smoke").and_then(|s| s.parse().ok());
    let (w, h) = flag("--size")
        .and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
        .unwrap_or((1440.0, 900.0));

    // Started again while WetOwl runs (the launcher, a dock action): that one shows the page
    // and comes forward, this one quits. Only for a plain start or `--page X`, so test runs
    // (other flags, or WETOWL_DESK_NEW=1) start their own.
    #[cfg(target_os = "linux")]
    {
        let handed = match args.as_slice() {
            [] => Some(String::new()),
            [f, p] if f == "--page" => Some(p.clone()),
            _ => None,
        };
        if let Some(p) = handed
            && std::env::var_os("WETOWL_DESK_NEW").is_none()
            && mpris::hand_off(&p)
        {
            eprintln!("WetOwl already runs: handed it {p:?}");
            return;
        }
    }

    // the settings the egui Desk keeps (desk.json): following rekordbox, the crossfader, Auto
    // Gain, the Auto DJ's fade and order, the tempo's way back
    let prefs = wo_deskcore::Prefs::read();
    let mut desk = match follow_options(&prefs, &args) {
        Some(o) => Desk::open_following(o).unwrap_or_else(|e| {
            eprintln!("follow: {e}; opening as usual");
            Desk::open(autoplay)
        }),
        None => Desk::open(autoplay),
    };
    desk.set_crossfader_assign(prefs.xf_assign());
    desk.set_auto_gain_on(prefs.auto_gain);
    desk.set_fade_secs(prefs.auto_dj_fade);
    desk.set_tempo_return_secs(prefs.tempo_return_secs);
    desk.set_in_order(prefs.auto_dj_in_order);
    let desk: SharedDesk = Arc::new(Mutex::new(desk));
    // --play-bench (with --autoplay): the bench's records played as a list in order, for
    // screenshots of Music without a house
    if args.iter().any(|a| a == "--play-bench") {
        let desk = desk.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(3));
            let mut d = lock(&desk);
            let recs: Vec<_> = d.snapshot().decks.iter().map(|k| k.record.clone()).collect();
            d.play_list("Bench".into(), recs, 0);
        });
    }
    let stop = Arc::new(AtomicBool::new(false));
    keep_time(desk.clone(), stop.clone());
    // the system's Now Playing and media keys, and the door a second launch knocks on
    #[cfg(target_os = "linux")]
    mpris::start(desk.clone(), wake::Wake);
    #[cfg(windows)]
    smtc::start(desk.clone(), wake::Wake);

    // a newer build fetched last time goes in now (and is started instead of this one)
    wo_update::at_start();
    let _ = UPDATES.set(wo_update::Updater::start());
    lumen_ui::app::application().run(move |cx: &mut App| {
        lumen_ui::app::init(cx);
        if prefs::rekordbox_look() && std::env::var_os("LUMEN_UI_MODE").is_none() {
            lumen_ui::theme::set_mode(lumen_ui::theme::Mode::Rekordbox);
        }
        lumen_ui::menu::bind_keys(cx);
        lumen_ui::input::bind_keys(cx);
        cx.bind_keys([gpui::KeyBinding::new("ctrl-q", Quit, None)]);
        // the player's keys; the plain ones not while typing in the search
        let typing_not = Some("WetOwl && !TextInput");
        cx.bind_keys([
            gpui::KeyBinding::new("space", TogglePlay, typing_not),
        ]);
        // the booth's keys (booth::BoothKey says what each does)
        cx.bind_keys(
            [
                "1", "2", "k", "q", "w", "z", "x", "f", "g", "a", "m", "s", "n", "p", "c", "e", "j", "l", "v", "h", "b", ",", ".", "[", "]", "+", "=", "-", "left", "right", "shift-left", "shift-right", "?", "shift-/", "shift-?", "escape",
            ]
            .map(|k| gpui::KeyBinding::new(k, booth::BoothKey(k), typing_not)),
        );
        cx.bind_keys([
            gpui::KeyBinding::new("ctrl-,", booth::BoothKey("ctrl-,"), Some("WetOwl")),
            gpui::KeyBinding::new("up", SelectUp, typing_not),
            gpui::KeyBinding::new("down", SelectDown, typing_not),
            gpui::KeyBinding::new("enter", PlaySelected, typing_not),
            gpui::KeyBinding::new("ctrl-right", NextTrack, Some("WetOwl")),
            gpui::KeyBinding::new("ctrl-left", PrevTrack, Some("WetOwl")),
            gpui::KeyBinding::new("ctrl-f", FocusSearch, Some("WetOwl")),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let options = lumen_ui::app::window_options("io.wetowl.WetOwl", w, h, cx);
        let desk = desk.clone();
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                lumen_ui::app::watch_appearance(window);
                let w = WetOwl::new(desk, page, window, cx);
                window.focus(&w.focus, cx);
                // Asked from outside (MPRIS, a second launch): raise, a page; and with
                // nothing moving still look at the Desk a few times a second (a record
                // arriving, the house answering).
                cx.spawn_in(window, async move |this, cx| {
                    let mut idle = 0u32;
                    loop {
                        cx.background_executor().timer(Duration::from_millis(50)).await;
                        idle += 1;
                        let (raise, repaint, page) = wake::take();
                        #[cfg(target_os = "linux")]
                        let page = page.or_else(mpris::take_page_request);
                        let alive = this.update_in(cx, |this: &mut WetOwl, window, cx| {
                            if raise {
                                window.activate_window();
                            }
                            if let Some(p) = page.as_deref().and_then(Page::named) {
                                this.set_page(p, cx);
                            }
                            if raise || repaint || page.is_some() || idle >= 5 {
                                cx.notify();
                            }
                        });
                        if idle >= 5 {
                            idle = 0;
                        }
                        if alive.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                w
            })
        })
        .detach();
        if let Some(secs) = smoke {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
                let _ = cx.update(|cx| {
                    println!("{}", frames::REPORT.lock().unwrap());
                    cx.quit();
                });
            })
            .detach();
        }
        cx.activate(true);
    });
    stop.store(true, Ordering::Relaxed);
    // "Restart now" in the settings: the window gone, the update in, the new WetOwl started
    if UPDATES.get().is_some_and(wo_update::Updater::restarting)
        && let Err(e) = wo_update::relaunch_into_update()
    {
        eprintln!("updates: {e}");
    }
}

/// Keeping this build up to date (off for a build made by hand).
pub static UPDATES: std::sync::OnceLock<wo_update::Updater> = std::sync::OnceLock::new();
