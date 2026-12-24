// A window app on Windows: no console window from Explorer (crash.rs prints to a terminal it
// was started from, and shows crashes).
#![cfg_attr(windows, windows_subsystem = "windows")]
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
mod sidebar;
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
mod splat;
mod type3d;
mod side;
mod covers;
mod frames;
#[cfg(target_os = "linux")]
mod mpris;
#[cfg(windows)]
mod smtc;
#[cfg(windows)]
mod crash;
mod music;
mod library;
mod album_view;
mod toolbar;
mod settings;
mod downloads;
mod connect;
mod equalizer;
mod search;
mod queue;
mod pick;
mod played;
mod details;
mod discover;
mod people;
mod services;
mod sleep;
mod nowplaying;
mod stage;
mod flow;
mod album_flow;
mod playlists;
mod paint;
mod wave;
mod prefs;
mod nav;
mod places;
mod made;
mod home;
mod mylib;
mod wake;
mod background;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use gpui::{App, Context, Entity, FocusHandle, Render, UniformListScrollHandle, Window, actions, div, prelude::*, px, rgb};
use lumen_ui::{chrome, theme::*};
use lumen_ui::input::{InputEvent, TextInput};
use wo_deskcore::{Desk, Shelf};

actions!(wetowl, [Quit, TogglePlay, NextTrack, PrevTrack, FocusSearch, NavBack, NavForward, SelectUp, SelectDown, PlaySelected, ExtendUp, ExtendDown, PickAll]);

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Page {
    /// Music: what is yours and near (shortcuts, made for you, played lately).
    Home,
    /// Library: every playlist, with the folders, the stations and the smart lists.
    Playlists,
    /// Music: a list the house made for this person (its slug there, its name).
    Made { slug: String, name: String },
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
    /// Music: songs new to this person, from the lists the house made.
    Discover,
    /// Music: a list that fills itself in (the house's id, its name).
    Smart { id: String, name: String },
    /// Music: the record playing, big: its words, up next.
    NowPlaying,
    /// Music: the equalizer.
    Equalizer,
    /// Music: listening together.
    Jam,
    /// Music: everybody on the house.
    People,
    /// Music: one person's page.
    Person { id: i64, name: String },
    /// Settings: the other services music is kept on, and their playlists.
    Services,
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
            "music" | "listen" | "home" => Some(Page::Home),
            "library" => Some(mylib::last_tab()),
            "playlists" => Some(Page::Playlists),
            "songs" => Some(Page::Songs),
            "albums" => Some(Page::Albums),
            "artists" => Some(Page::Artists),
            "recent" | "history" => Some(Page::Recent),
            "discover" => Some(Page::Discover),
            "now" | "playing" => Some(Page::NowPlaying),
            "eq" | "equalizer" => Some(Page::Equalizer),
            "jam" => Some(Page::Jam),
            "people" => Some(Page::People),
            "services" => Some(Page::Services),
            "downloads" => Some(Page::Downloads),
            "settings" => Some(Page::Settings),
            "booth" | "perform" => Some(Page::Booth),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Page::Home => "Home".into(),
            Page::Playlists => "Playlists".into(),
            Page::Made { name, .. } => name.clone(),
            Page::Songs => "Songs".into(),
            Page::Playlist { name, .. } => name.clone(),
            Page::Search(q) => format!("“{q}”"),
            Page::SearchSongs(q) => format!("Songs: “{q}”"),
            Page::Found { title, .. } => title.clone(),
            Page::Albums => "Albums".into(),
            Page::Artists => "Artists".into(),
            Page::Album { name, .. } => name.clone(),
            Page::Artist { name } => name.clone(),
            Page::Recent => "History".into(),
            Page::Discover => "Discover".into(),
            Page::Smart { name, .. } => name.clone(),
            Page::NowPlaying => "Now Playing".into(),
            Page::Equalizer => "Equalizer".into(),
            Page::Jam => "Jam".into(),
            Page::People => "People".into(),
            Page::Services => "Services".into(),
            Page::Person { name, .. } => name.clone(),
            Page::Downloads => "Downloads".into(),
            Page::Settings => "Settings".into(),
            Page::Booth => "Booth".into(),
        }
    }

    pub fn is_music(&self) -> bool {
        !matches!(self, Page::Booth | Page::Settings)
    }

    /// A page with the songs table.
    pub fn is_list(&self) -> bool {
        matches!(self, Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_) | Page::Smart { .. })
    }
}

/// The window's two postures over the one playback: the music player, or the booth.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Posture {
    Listen,
    Perform,
}

pub type SharedDesk = Arc<Mutex<Desk>>;

pub fn lock(desk: &SharedDesk) -> std::sync::MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct WetOwl {
    pub desk: SharedDesk,
    pub page: Page,
    /// Listening or performing (Settings keeps the one it was opened in).
    pub posture: Posture,
    /// The music player's page last shown (Listen goes back to it).
    pub music_page: Page,
    /// The sidebar shown or hidden by hand, listening and performing (none: the default).
    pub side_hand: [Option<bool>; 2],
    /// The window's size last frame.
    pub win_w: f32,
    pub win_h: f32,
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
    pub queue_ui: queue::QueueUi,
    pub pick: pick::Pick,
    pub played: played::PlayedUi,
    pub discover: discover::DiscoverUi,
    pub people: people::PeopleUi,
    pub not_for_me: discover::NotForMe,
    pub settings_scroll: gpui::ScrollHandle,
    pub eq_open: bool,
    /// A playlist's filter field, and what it holds (lowercase).
    pub list_filter: Option<gpui::Entity<lumen_ui::input::TextInput>>,
    pub filter_q: String,
    /// When it was last typed in (the house is asked a moment after).
    pub filter_at: Option<std::time::Instant>,
    /// Suggestions under playlists put away (for this run).
    pub suggest_hidden: bool,
    /// The Edit Details sheet, open.
    pub edit_sheet: Option<details::EditSheet>,
    pub services: services::ServicesUi,
    pub shelves: playlists::Shelves,
    pub dl_house: downloads::HouseQueue,
    pub sleep: Option<sleep::Sleep>,
    /// Albums as a Cover Flow (and where it is).
    pub album_flow: album_flow::AlbumFlow,
    pub link: connect::Link,
    pub dl: downloads::Downloads,
    pub grouped: album_view::Grouped,
    /// Back and Forward, and the pages' scrolls.
    pub nav: nav::Nav,
    /// Home, Discover or Library: the one lit in the sidebar (a page opened from it keeps it).
    pub section: sidebar::Section,
    /// What was played from lately (Home's shortcuts).
    pub places: Vec<places::Place>,
    /// The albums, artists and lists pinned here; what the open menu is of.
    pub pins: Vec<places::Place>,
    pub place_target: Option<places::Place>,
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
                    this.set_page(Page::Search(q), cx);
                }
            }
        })
        .detach();
        let mut w = WetOwl {
            desk,
            page: Page::Home,
            posture: Posture::Listen,
            music_page: Page::Home,
            side_hand: [None; 2],
            win_w: 1440.,
            win_h: 900.,
            focus: cx.focus_handle(),
            frames: frames::Frames::default(),
            shift: None,
            search,
            songs_scroll: UniformListScrollHandle::new(),
            selected: None,
            covers: covers::Covers::default(),
            menu_target: None,
            lib: library::Lib::saved(),
            found: search::SearchState::default(),
            now: nowplaying::NowState::default(),
            queue_ui: Default::default(),
            pick: Default::default(),
            played: Default::default(),
            discover: Default::default(),
            people: Default::default(),
            not_for_me: Default::default(),
            settings_scroll: gpui::ScrollHandle::new(),
            eq_open: false,
            list_filter: None,
            filter_q: String::new(),
            filter_at: None,
            suggest_hidden: false,
            edit_sheet: None,
            services: Default::default(),
            shelves: Default::default(),
            dl_house: Default::default(),
            sleep: None,
            album_flow: album_flow::AlbumFlow::new(),
            link: connect::Link::default(),
            dl: downloads::Downloads::new(),
            grouped: Default::default(),
            nav: Default::default(),
            section: Default::default(),
            places: places::saved(),
            pins: places::saved_pins(),
            place_target: None,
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
        w.show_page(page, cx);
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
        self.pick.set.clear();
        self.pick.anchor = Some(i);
        self.pick.cursor = Some(i);
        self.songs_scroll.scroll_to_item(i, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    /// The open list's shelf asked again (after the house changed it).
    pub fn reopen_list(&mut self) {
        let shelf = match &self.page {
            Page::Songs => Some(Shelf::All),
            Page::Playlist { id, name } => Some(Shelf::Playlist { id: *id, name: name.clone() }),
            Page::Search(q) | Page::SearchSongs(q) => Some(Shelf::Search(q.clone())),
            Page::Smart { id, name } => Some(Shelf::Smart { id: id.clone(), name: name.clone() }),
            _ => None,
        };
        if let Some(shelf) = shelf {
            lock(&self.desk).open_shelf(shelf);
        }
    }

    /// Shows `page` (nav's set_page, go_back and go_forward keep the way there).
    fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        // the posture follows the page (Settings keeps the one it was opened in); each has its
        // own shelf on the Desk (the booth's crate, the music player's list)
        match &page {
            Page::Booth => self.posture = Posture::Perform,
            Page::Settings => {}
            p => {
                self.posture = Posture::Listen;
                self.music_page = p.clone();
            }
        }
        lock(&self.desk).set_shelf_view(if self.posture == Posture::Perform { wo_deskcore::ShelfView::Crate } else { wo_deskcore::ShelfView::Music });
        // a list page opens its shelf on the Desk (the music player's)
        let shelf = match &page {
            Page::Songs => Some(Shelf::All),
            Page::Playlist { id, name } => Some(Shelf::Playlist { id: *id, name: name.clone() }),
            Page::Search(q) | Page::SearchSongs(q) => Some(Shelf::Search(q.clone())),
            Page::Smart { id, name } => Some(Shelf::Smart { id: id.clone(), name: name.clone() }),
            _ => None,
        };
        if let Some(shelf) = shelf {
            lock(&self.desk).open_shelf(shelf);
            self.selected = None;
            self.songs_scroll = UniformListScrollHandle::new();
        }
        self.pick.set.clear();
        self.pick.stay();
        // from its top
        self.nav.scroll = gpui::ScrollHandle::new();
        self.nav.grid = UniformListScrollHandle::new();
        self.section = sidebar::Section::of(&page).unwrap_or(self.section);
        if page != self.page {
            mylib::keep_tab(&page);
        }
        // a new list: its filter empty
        if page != self.page {
            self.filter_q.clear();
            if let Some(f) = &self.list_filter {
                f.update(cx, |f, cx| f.set_text("", cx));
            }
        }
        if page == Page::Recent && self.page != Page::Recent {
            self.played_stale();
        }
        if matches!(page, Page::Person { .. }) && page != self.page {
            self.person_stale();
        }
        self.page = page;
        cx.notify();
    }
}


impl WetOwl {
    /// One page as the window shows it: the sidebar (hideable) and the column, the toolbar
    /// on top in both postures with its parts in the same places (left: the transport,
    /// middle: what plays, right: the level and the side panels).
    fn page_layer(&mut self, snap: &wo_deskcore::Snapshot, playlists: &[wo_house::PlaylistSummary], window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let perform = self.posture == Posture::Perform;
        let content = match &self.page {
            Page::Home => home::view(self, snap, window, cx),
            Page::Playlists => mylib::playlists(self, window, cx),
            Page::Made { slug, .. } => {
                let slug = slug.clone();
                made::view(self, &slug, snap, window, cx)
            }
            Page::NowPlaying => nowplaying::view(self, snap, window, cx),
            Page::Equalizer => equalizer::view(self, window, cx),
            Page::Jam => connect::jam_page(self, snap, window, cx),
            Page::Downloads => downloads::view(self, snap, window, cx),
            Page::Settings => settings::view(self, snap, window, cx),
            Page::Albums => library::albums(self, window, cx),
            Page::Artists => library::artists(self, window, cx),
            Page::Recent => played::view(self, window, cx),
            Page::Discover => discover::view(self, snap, window, cx),
            Page::People => people::view(self, window, cx),
            Page::Services => services::view(self, window, cx),
            Page::Person { id, .. } => {
                let id = *id;
                people::person(self, id, snap, window, cx)
            }
            Page::Album { .. } | Page::Artist { .. } | Page::Found { .. } => library::detail(self, snap, window, cx),
            Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_) | Page::Smart { .. } => music::songs(self, &snap, window, cx).into_any_element(),
            Page::Search(q) => {
                let q = q.clone();
                search::view(self, &q, snap, window, cx)
            }
            Page::Booth => {
                if let Some(z) = booth::ZOOM.take() {
                    self.booth.zoom = z;
                }
                let browser = browser::view(self, &snap, cx);
                let side = side::view(self, &snap, window, cx);
                booth::page(self, &snap, browser, side, window, cx)
            }
        };
        let with_side = self.sidebar_shown();
        let side_btn = lumen_ui::controls::round_button("tb-sidebar", "view-list", 32., 15.)
            .tooltip(lumen_ui::controls::tip(if with_side { "Hide the sidebar" } else { "Show the sidebar" }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)));
        let tb = chrome::toolbar()
            .when(!with_side, |t| t.child(div().pl(px(8.)).child(chrome::traffic_lights(window))))
            .child(side_btn)
            .when(!perform, |t| t.child(toolbar::back_forward(self, cx)));
        let tb = if perform {
            tb.child(booth::toolbar(self, snap, window, cx))
        } else {
            tb.child(toolbar::transport(self, snap, cx))
                .child(div().flex_1().min_w(px(8.)))
                .child(toolbar::lcd(self, snap, window, cx))
                .child(div().flex_1().min_w(px(8.)))
                .child(toolbar::side(self, snap, window, cx))
        }
        .child(chrome::caption_buttons(window));
        let root = chrome::window_root().absolute().inset_0().when(with_side, |r| r.child(sidebar::view(self, playlists, window, cx)));
        if self.page == Page::Booth {
            // the decks: under the toolbar, not under its glass
            return root.child(
                chrome::main_column()
                    .child(tb)
                    .child(div().flex_1().min_h_0().overflow_hidden().rounded(px(lumen_ui::theme::PANE_RADIUS)).child(content))
                    .child(div().h(px(lumen_ui::theme::INSET))),
            );
        }
        // the music's pages (and Settings) scroll under the toolbar (its glass refracts them)
        let list_page = matches!(self.page, Page::Songs | Page::Playlist { .. } | Page::SearchSongs(_) | Page::Smart { .. } | Page::Albums | Page::Artists | Page::Playlists);
        root.child(
            chrome::main_column()
                .relative()
                .child(div().absolute().inset_0().overflow_hidden().when(list_page, |d| d.pt(px(TOP))).child(content))
                .child(chrome::scroll_edge().child(tb).child(chrome::scroll_edge_fade()))
                .when(std::env::var_os("WETOWL_FRAMES").is_some(), |c| c.child(div().absolute().bottom_0().left_0().right_0().child(chrome::status_bar().child(self.frames.summary())))),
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
        self.win_w = window.viewport_size().width.as_f32();
        self.win_h = window.viewport_size().height.as_f32();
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
            if let Some(n) = d.take_queue_note() {
                self.toasts.push((n, Instant::now()));
            }
            (d.snapshot(), d.library().playlists.clone())
        };
        self.link_tick(&snap, cx);
        self.sleep_tick(&snap);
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
                // the music's toolbar glass is drawn above the app: gone once the booth mostly covers it
                layers.push(div().absolute().inset_0().bg(gpui::black().opacity(0.45 * k)).when(k > 0.5, |d| d.child(lumen_ui::glass::occluder())).into_any_element());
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
            .on_action(cx.listener(Self::on_queue_do))
            .on_action(cx.listener(Self::on_take_guess))
            .on_action(cx.listener(Self::on_look_for))
            .on_action(cx.listener(Self::on_sel_do))
            .on_action(cx.listener(Self::on_sleep_do))
            .on_action(cx.listener(Self::on_dl_cap))
            .on_action(cx.listener(Self::on_set_fade))
            .on_action(cx.listener(Self::on_booth_pick))
            .on_action(cx.listener(Self::on_crate_do))
            .on_action(cx.listener(Self::on_overlay_pick))
            .on_action(cx.listener(Self::on_booth_key))
            .on_action(cx.listener(Self::on_fave_do))
            .on_action(cx.listener(Self::on_scene_do))
            .on_action(cx.listener(Self::on_place_do))
            .on_action(cx.listener(Self::on_pl_do))
            .on_action(cx.listener(Self::on_eq_do))
            .on_action(cx.listener(Self::on_setting_pick))
            .on_action(cx.listener(Self::on_sort_pick))
            .on_key_down(cx.listener(Self::board_key_down))
            // Delete: the row picked in Playing Next taken off
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && this.pick.set.len() > 1 {
                    this.pick.set.clear();
                    cx.notify();
                    return cx.stop_propagation();
                }
                if e.keystroke.key == "delete" && this.page == Page::NowPlaying && this.now.side == nowplaying::Side::UpNext && this.queue_delete_picked(cx) {
                    cx.stop_propagation();
                }
            }))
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
            .on_action(cx.listener(|this, _: &NavBack, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &NavForward, _, cx| this.go_forward(cx)))
            // a mouse's side buttons
            .on_mouse_down(gpui::MouseButton::Navigate(gpui::NavigationDirection::Back), cx.listener(|this, _, _, cx| this.go_back(cx)))
            .on_mouse_down(gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward), cx.listener(|this, _, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let input = if this.page == Page::Booth { &this.crate_.input } else { &this.search };
                let f = gpui::Focusable::focus_handle(input.read(cx), cx);
                window.focus(&f, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &ExtendUp, _, cx| this.pick_extend(-1, cx)))
            .on_action(cx.listener(|this, _: &ExtendDown, _, cx| this.pick_extend(1, cx)))
            .on_action(cx.listener(|this, _: &PickAll, _, cx| this.pick_all(cx)))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| {
                if this.page == Page::Booth {
                    return this.crate_load(None, cx);
                }
                if let Some(i) = this.selected.filter(|_| this.page.is_list()) {
                    music::play_row(this, i, cx);
                    cx.notify();
                }
            }))
            .children(layers)
            .children(overlays::view(self, window, cx))
            .children(playlists::prompt_view(self, cx))
            .children(details::view(self, cx))
            .children(connect::devices_view(self, &snap, cx))
            .children(equalizer::popover(self, window, cx))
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
    #[cfg(windows)]
    crash::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
    let page = flag("--page").as_deref().and_then(Page::named).unwrap_or(Page::Home);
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
    desk.set_autoplay(crate::prefs::word("autoplay").as_deref() != Some("off"));
    desk.set_library_sort(crate::pick::saved_sort());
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
    // (kept back for the end: what was being heard is told to the house as WetOwl quits)
    let desk_at_quit = desk.clone();
    keep_time(desk.clone(), stop.clone());
    // the system's Now Playing and media keys, and the door a second launch knocks on
    #[cfg(target_os = "linux")]
    mpris::start(desk.clone(), wake::Wake);
    #[cfg(windows)]
    smtc::start(desk.clone(), wake::Wake);
    // the tray, and the lid held while music plays
    background::start(desk.clone());

    // a newer build fetched last time goes in now (and is started instead of this one)
    wo_update::at_start();
    let _ = UPDATES.set(wo_update::Updater::start());
    lumen_ui::app::application().run(move |cx: &mut App| {
        lumen_ui::app::init(cx);
        // the window closing decides itself whether WetOwl goes on (see on_window_closed below)
        cx.set_quit_mode(gpui::QuitMode::Explicit);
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
            gpui::KeyBinding::new("ctrl-1", booth::BoothKey("ctrl-1"), Some("WetOwl")),
            gpui::KeyBinding::new("ctrl-2", booth::BoothKey("ctrl-2"), Some("WetOwl")),
            gpui::KeyBinding::new("up", SelectUp, typing_not),
            gpui::KeyBinding::new("down", SelectDown, typing_not),
            gpui::KeyBinding::new("shift-up", ExtendUp, typing_not),
            gpui::KeyBinding::new("shift-down", ExtendDown, typing_not),
            gpui::KeyBinding::new("ctrl-a", PickAll, typing_not),
            gpui::KeyBinding::new("enter", PlaySelected, typing_not),
            gpui::KeyBinding::new("ctrl-right", NextTrack, Some("WetOwl")),
            gpui::KeyBinding::new("ctrl-left", PrevTrack, Some("WetOwl")),
            gpui::KeyBinding::new("ctrl-f", FocusSearch, Some("WetOwl")),
            gpui::KeyBinding::new("alt-left", NavBack, Some("WetOwl")),
            gpui::KeyBinding::new("alt-right", NavForward, Some("WetOwl")),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        open_main(desk.clone(), page, w, h, cx);
        // The window closed: playing on in the background, back from the tray; with nothing
        // playing, or no tray to come back from, WetOwl quits.
        {
            let desk = desk.clone();
            cx.on_window_closed(move |cx, _| {
                if !cx.windows().is_empty() {
                    return;
                }
                if background::tray_up() && background::room_playing(&lock(&desk)) {
                    eprintln!("window closed: playing on (the tray brings it back)");
                } else {
                    cx.quit();
                }
            })
            .detach();
        }
        // Asked with no window open (the tray, MPRIS's Raise, a second launch): a window
        // again; the tray's Quit.
        {
            let desk = desk.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    let gone = cx.update(|cx| {
                        if wake::take_quit() {
                            cx.quit();
                            return true;
                        }
                        if cx.windows().is_empty() && wake::raise_pending() {
                            open_main(desk.clone(), Page::Home, w, h, cx);
                            cx.activate(true);
                        }
                        false
                    });
                    if gone {
                        break;
                    }
                }
            })
            .detach();
        }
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
    // what was being heard ends here: sent if it can be in a moment, else kept for next time
    if let Ok(mut d) = desk_at_quit.lock() {
        d.listens_close();
    }
    std::thread::sleep(Duration::from_millis(400));
    // "Restart now" in the settings: the window gone, the update in, the new WetOwl started
    if UPDATES.get().is_some_and(wo_update::Updater::restarting)
        && let Err(e) = wo_update::relaunch_into_update()
    {
        eprintln!("updates: {e}");
    }
    // Gone now: the audio engine's, the house's and the tray's threads, and the libraries'
    // exit handlers (one of which hangs), must not keep a quit WetOwl alive, still playing
    // with no window.
    use std::io::Write;
    let _ = std::io::stdout().flush();
    #[cfg(unix)]
    unsafe {
        libc::_exit(0)
    };
    #[cfg(not(unix))]
    std::process::exit(0);
}

/// WetOwl's window, on `page` (at the start, and again from the tray after it was closed).
fn open_main(desk: SharedDesk, page: Page, w: f32, h: f32, cx: &mut App) {
    // never bigger than the screen it opens on (a small display, a big scale)
    // (Wayland names no primary display: the smallest one known, so it fits whichever)
    let screen = cx.primary_display().into_iter().chain(cx.displays()).map(|d| d.bounds().size).filter(|s| s.width.as_f32() > 200. && s.height.as_f32() > 200.).min_by(|a, b| (a.width.as_f32() * a.height.as_f32()).total_cmp(&(b.width.as_f32() * b.height.as_f32())));
    let (w, h) = match screen {
        Some(s) => (w.min(s.width.as_f32() - 32.), h.min(s.height.as_f32() - 72.)),
        None => (w, h),
    };
    let options = lumen_ui::app::window_options("io.wetowl.WetOwl", w, h, cx);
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
}

/// Keeping this build up to date (off for a build made by hand).
pub static UPDATES: std::sync::OnceLock<wo_update::Updater> = std::sync::OnceLock::new();
