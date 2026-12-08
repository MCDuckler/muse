//! WetOwl Desk: the glass booth of the Look board (design/tokens.json), painted by hand over
//! the live stage, blurred, driven by wo-deskcore. `--bench 30 [--out DIR]` measures it;
//! `--stage` opens the show's window from the start; `--page show` opens on the Show page,
//! `--page kit` on the kit's gallery (every control in every state); `--overlay keys` or
//! `--overlay settings` (or `milk`: MilkDrop's library) opens with that over it, `--show-tab dancers`
//! the Show page's card on that tab, `--show-room rotation` its left on the rotation, `--size
//! 1440x860` at that size (screenshots).
//!
//! The Desk keeps time on a thread of its own (the Auto DJ, the controllers, the stage's
//! frames), so the set goes on while the window is hidden — behind a full-screen stage,
//! say, where a compositor stops drawing it. The window takes the Desk for a frame, and
//! draws only when something moves: a record playing, a control easing, the clock's thread
//! telling it a controller or the house changed something.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2};
use wo_deskcore::bench::Bench;
use wo_deskcore::{Desk, Prefs, ShowHand};

mod auto_gain;
mod board;
mod booth;
mod club;
mod club_browser;
mod controllers;
mod faves;
mod fx_panel;
mod gallery;
mod overlays;
mod paint;
mod plan;
mod rekordbox;
mod platter;
mod rotation;
mod scene;
mod stills;
mod set_page;
#[cfg(test)]
mod pages;
mod show;
mod tracks;
mod wave;
mod type3d;
mod video;
mod ui;
#[cfg(target_os = "linux")]
mod mpris;
mod listen;

use paint::fonts;
use ui::motion::{self, Ease};
use ui::tokens::Tone;

/// What is over the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Overlay {
    Keys,
    Settings,
    /// PLAN A SET.
    Set,
    /// The controllers: what is plugged in, its controls, the monitor.
    Controllers,
    /// rekordbox's effects (the WetOwl's layout; rekordbox's has them under the decks).
    Fx,
    /// Following rekordbox: on and off, what it needs, how it goes.
    Rekordbox,
}

/// The Desk is to start again once its window is gone (following rekordbox turned on or off).
pub(crate) static RESTART: AtomicBool = AtomicBool::new(false);

/// How the crate is sorted: by fit (the booth's own order), title, artist, tempo or key;
/// and the other way round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Sort {
    #[default]
    Fits,
    Title,
    Artist,
    Bpm,
    Key,
    // rekordbox's browser's other columns
    Album,
    Genre,
    Time,
    Rating,
    Added,
}

pub(crate) struct App {
    desk: Arc<Mutex<Desk>>,
    clock: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    /// The stage's picture, and which of its pictures it is.
    pub(crate) stage_pic: Option<(u64, TextureHandle)>,
    /// The Listen page's cover, by record id.
    pub(crate) listen_cover: Option<(i64, TextureHandle)>,
    /// The stage's picture shown in the booth this frame (it is then asked for often).
    pub(crate) preview_seen: bool,
    /// The light behind the glass.
    glass: Glass,
    ball: TextureHandle,
    search: String,
    bench: Option<Bench>,
    shot: Option<mpsc::Receiver<Arc<ColorImage>>>,
    /// CUE held, per deck (CUE acts on press and on release).
    cue_held: [bool; 2],
    /// The Auto DJ card's tab: the move (0), what is coming (1), the log (2).
    auto_tab: usize,
    /// The plan view over the waveforms (P).
    plan_open: bool,
    /// The set being shaped on the set page.
    set_shape: wo_deskcore::set::SetShape,
    /// The crate's "Fits the master" pressed (opened once the frame is drawn).
    fits_asked: bool,
    /// Signed out with a stick in: the house's sign-in shown instead of the stick's shelves.
    usb_sign_in: bool,
    /// The crate's "Similar" asked for (at this freshness), and the freshness last chosen.
    similar_asked: Option<u8>,
    similar_fresh: u8,
    /// The search as typed, when typing last changed it, what the house was last asked.
    search_at: Option<std::time::Instant>,
    searched: String,
    /// The sign-in form: house address, name, password; and whether the WetOwl app's
    /// sign-in is here to use.
    form: (String, String, String),
    app_sign_in: bool,
    /// The crate row a controller's browse is on.
    pub(crate) cursor: usize,
    /// A controller's browse in the tree (the shelves and playlists) rather than the rows,
    /// as rekordbox's: SHIFT + press the knob goes there, a press opens the one marked.
    pub(crate) tree: crate::booth::TreeBrowse,
    /// When each deck's LOAD was last pressed on a controller (twice quickly: Instant Doubles).
    pub(crate) load_pressed: [Option<std::time::Instant>; 2],
    /// A search's tab: 0 the house's records, 1 songs from elsewhere, 2 lists.
    pub(crate) found_tab: usize,
    /// The booth, the Show page (K), or the kit's gallery.
    pub(crate) page: show::Page,
    /// The stage's last word, and since when it shows.
    pub(crate) said: (u32, Option<Instant>),
    /// The strobe held down on the page.
    pub(crate) strobe: bool,
    /// The Show page's card under PERFORM: the hands (0), the dancers (1), the sets (2), the screen (3).
    pub(crate) show_tab: usize,
    /// The Show page's left: the stage (0), the rotation (1), the favourites (2).
    pub(crate) show_room: usize,
    /// A scene's page open over the rotation, and the page's own state.
    pub(crate) show_scene: Option<String>,
    /// The BOARD page's own (board.rs).
    pub(crate) board: board::BoardUi,
    pub(crate) scene_ui: scene::SceneUi,
    /// The favourites room's filters and pictures; a name being asked for.
    pub(crate) faves_ui: faves::FavesUi,
    pub(crate) prompt: Option<faves::Prompt>,
    /// MilkDrop's library open on the Show page, and what is searched for in it.
    pub(crate) milk_list: bool,
    pub(crate) milk_query: String,
    /// Which presets the library lists.
    pub(crate) milk_filter: wo_deskcore::MilkFilter,
    pub(crate) prefs: Prefs,
    pub(crate) sleeves: ui::Sleeves,
    pub(crate) toasts: ui::Toasts,
    pub(crate) overlay: Option<Overlay>,
    /// The overlay last up (drawn while it fades out).
    pub(crate) overlay_was: Option<Overlay>,
    pub(crate) sort: (Sort, bool),
    /// Each pad's presses, counted (a press flashes it).
    pub(crate) pad_fired: [[u64; 8]; 2],
    /// The waveforms' zoom: pixels a beat.
    pub(crate) zoom: f32,
    /// Each deck's overview, kept until its record, width or decoding changes.
    pub(crate) overview_kept: [tracks::OverviewKept; 2],
    /// The same, rekordbox's (each bin the mean of its columns).
    pub(crate) rb_overview_kept: [tracks::RbOverviewKept; 2],
    /// A hand on a lane (its drag), per deck.
    pub(crate) lane_held: [bool; 2],
    /// rekordbox's layout: each deck's pads' mode (HOT CUE, BEAT LOOP …), and the PAD FX
    /// held.
    pub(crate) pad_mode: [crate::club::PadMode; 2],
    pub(crate) pad_fx_held: Option<(usize, usize)>,
    /// The decks' platters: how each turns, its pictures.
    pub(crate) platters: platter::Platters,
    /// Where each deck's platter was last drawn, and records flying from the crate to a deck.
    pub(crate) platter_at: [Rect; 2],
    pub(crate) flights: Vec<(wo_deskcore::Record, Rect, usize, Instant)>,
    /// What the toasts last said of: the crate's trouble, the sign-in, the stage's trouble.
    seen: (Option<String>, bool, Option<String>),
    /// The Desk keeping itself up to date (none in tests), and the build last said ready.
    pub(crate) updates: Option<wo_update::Updater>,
    update_said: Option<String>,
    /// Following rekordbox was asked for and could not start: why.
    pub(crate) follow_failed: Option<String>,
    /// What is here for following (the rekordbox page), and when it was looked for.
    pub(crate) follow_here: Option<(Instant, wo_deskcore::FollowHere)>,
    /// rekordbox seen open, and when that was looked at.
    pub(crate) rekordbox_seen: Option<(Instant, bool)>,
}

/// The live stage behind the glass: its pictures blurred, crossfaded over [motion::GENTLE];
/// the still stage frame where no stage shows (or the settings ask for the still).
struct Glass {
    tex: [TextureHandle; 2],
    /// The texture drawn over the other, fading in since `at`.
    front: usize,
    at: Instant,
    still: ColorImage,
    on_still: bool,
    /// The stage picture the light last came from.
    from: u64,
}

impl Glass {
    fn new(ctx: &egui::Context) -> Glass {
        let b = wo_deskcore::backdrop::backdrop(480, 270);
        let still = ColorImage::from_rgba_unmultiplied([b.width as usize, b.height as usize], &b.rgba);
        let tex = [ctx.load_texture("glass 0", still.clone(), TextureOptions::LINEAR), ctx.load_texture("glass 1", still.clone(), TextureOptions::LINEAR)];
        Glass { tex, front: 0, at: Instant::now() - Duration::from_secs(1), still, on_still: true, from: 0 }
    }

    /// A new light, faded over the old (the stage's every [motion::GENTLE] at most, so each
    /// crossfade finishes: 10 pictures a second read as light moving, not flicker).
    fn update(&mut self, desk: &Desk, prefs: &Prefs) {
        let live = (!prefs.still_backdrop).then(|| desk.stage_thumb()).flatten().filter(|_| desk.stage().stages > 0);
        let due = self.at.elapsed().as_secs_f32() >= motion::GENTLE;
        let img = match live {
            Some((n, pic)) if due && n != self.from => {
                self.from = n;
                self.on_still = false;
                wo_deskcore::backdrop::live(&pic.rgba, pic.width as u32, pic.height as u32, 96, 54)
                    .map(|b| ColorImage::from_rgba_unmultiplied([b.width as usize, b.height as usize], &b.rgba))
            }
            None if due && !self.on_still => {
                self.on_still = true;
                Some(self.still.clone())
            }
            _ => None,
        };
        if let Some(img) = img {
            self.front = 1 - self.front;
            self.tex[self.front].set(img, TextureOptions::LINEAR);
            self.at = Instant::now();
        }
    }

    fn draw(&self, ctx: &egui::Context, p: &egui::Painter, full: Rect, light: f32) {
        let k = Ease::InOut.at(self.at.elapsed().as_secs_f32() / motion::GENTLE);
        if k < 1.0 {
            ctx.request_repaint();
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        // the still a little dimmer: no show is on
        let light = light * if self.on_still { 0.85 } else { 1.0 };
        let tint = |a: f32| Color32::from_rgba_unmultiplied((255.0 * light) as u8, (255.0 * light) as u8, (255.0 * light) as u8, (255.0 * a) as u8);
        // the light before only while the new one fades in: each full-window picture is
        // fill the GPU shares with the stage
        if k < 1.0 {
            p.image(self.tex[1 - self.front].id(), full, uv, tint(1.0));
        }
        p.image(self.tex[self.front].id(), full, uv, tint(k));
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // --bench plays and mixes by itself; a desk opened by hand stays quiet
        let bench = Bench::from_args(if glow() { "egui-glow" } else { "egui-wgpu" });
        // following rekordbox (the settings' choice, or --follow rekordbox [--music <dir>]…
        // [--rkbx <addr>]): the Desk silent, the show with rekordbox's decks
        let mut follow_failed = None;
        let mut desk = match follow_options(&Prefs::read()) {
            Some(o) => Desk::open_following(o).unwrap_or_else(|e| {
                eprintln!("follow: {e}; opening as usual");
                follow_failed = Some(e);
                Desk::open(false)
            }),
            None => Desk::open(bench.is_some()),
        };
        // --stage: the show's window from the start
        if std::env::args().any(|a| a == "--stage") {
            desk.open_stage();
        }
        let arg = |name: &str| std::env::args().collect::<Vec<_>>().windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
        let mut app = App::with(&cc.egui_ctx, desk, bench, true);
        app.follow_failed = follow_failed;
        // --page show: open on the Show page (screenshots, a show-only night)
        app.page = arg("--page").as_deref().and_then(page_named).unwrap_or(show::Page::Booth);
        // --board-pad N: the BOARD page with pad N's card open (screenshots)
        if let Some(n) = arg("--board-pad").and_then(|n| n.parse::<usize>().ok()) {
            app.board.edit = Some((0, n.min(15)));
        }
        app.overlay = match arg("--overlay").as_deref() {
            Some("keys") => Some(Overlay::Keys),
            Some("settings") => Some(Overlay::Settings),
            Some("set") => Some(Overlay::Set),
            Some("controllers") => Some(Overlay::Controllers),
            Some("fx") => Some(Overlay::Fx),
            Some("rekordbox") => Some(Overlay::Rekordbox),
            _ => None,
        };
        // --layout club|wetowl, --wave 3band|rgb|blue|wetowl: for this run only, the settings
        // kept as they are (screenshots)
        match arg("--layout").as_deref() {
            Some("club") => app.prefs.layout = wo_deskcore::prefs::DeskLayout::Club,
            Some("wetowl") => app.prefs.layout = wo_deskcore::prefs::DeskLayout::WetOwl,
            _ => {}
        }
        if let Some(w) = arg("--wave")
            && let Some(s) = wo_deskcore::prefs::WaveStyle::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(&w)) {
                app.prefs.wave_style = s;
            }
        // --search <words> [--found-tab 0|1|2]: the crate opens on that search (screenshots)
        if let Some(q) = arg("--search") {
            app.search = q.clone();
            app.search_at = Some(std::time::Instant::now());
            app.found_tab = arg("--found-tab").and_then(|t| t.parse().ok()).unwrap_or(0);
        }
        // --cursor <row>: the crate's cursor there (screenshots)
        if let Some(c) = arg("--cursor").and_then(|c| c.parse().ok()) {
            app.cursor = c;
        }
        // --plan: the plan view over the waveforms (screenshots)
        app.plan_open = std::env::args().any(|a| a == "--plan");
        // --overlay milk: MilkDrop's library open on the Show page (a Rust stage's)
        if arg("--overlay").as_deref() == Some("milk") {
            app.page = show::Page::Show;
            app.milk_list = true;
        }
        // --show-tab hands|dancers|sets|screen: the Show page's card on that tab; --show-room
        // stage|rotation: its left (screenshots)
        if let Some(t) = arg("--show-tab") {
            app.show_tab = ["hands", "dancers", "sets", "screen"].iter().position(|n| *n == t).unwrap_or(0);
        }
        if let Some(t) = arg("--show-room") {
            app.show_room = ["stage", "rotation", "favourites"].iter().position(|n| *n == t).unwrap_or(0);
        }
        // --shelf similar|check|queue|playlist: the crate on that shelf (screenshots, signed
        // in); usb: the first stick's first playlist, its first two records on the decks
        if let Some(sh) = arg("--shelf") {
            let mut d = app.desk.lock().unwrap();
            match sh.as_str() {
                // (like the house's record 101: a screenshot's decks hold none of the house's)
                "similar" => d.open_shelf(wo_deskcore::Shelf::Similar { fresh: 50, seeds: vec![101], exclude: vec![] }),
                "check" => d.open_check(),
                "queue" => d.open_shelf(wo_deskcore::Shelf::Queue),
                // (--usb-load 6,32: those of rekordbox's records instead)
                "usb" => {
                    let ids: Vec<u32> = arg("--usb-load").map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default();
                    d.open_first_stick(true, &ids);
                }
                _ => d.open_shelf(wo_deskcore::Shelf::Playlist { id: 1, name: "Warm up".into() }),
            }
        }
        // --seek 60,90: the decks moved there, seconds (screenshots)
        if let Some(at) = arg("--seek") {
            let mut d = app.desk.lock().unwrap();
            for (i, t) in at.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).take(2).enumerate() {
                d.seek_to(i, t);
            }
        }
        // --sync: deck 2 synced to deck 1, both playing (screenshots)
        // (once both records are in: a load stops a deck and lets its sync go)
        if std::env::args().any(|a| a == "--sync") {
            // (the Auto DJ kept off them: a bench's would load over them)
            app.desk.lock().unwrap().set_auto(false);
            let desk = app.desk.clone();
            thread::spawn(move || {
                for _ in 0..200 {
                    thread::sleep(Duration::from_millis(50));
                    let mut d = desk.lock().unwrap();
                    let s = d.snapshot();
                    if s.decks.iter().all(|v| v.record.id != 0 && v.decoded >= 1.0) {
                        for k in 0..2 {
                            if !s.decks[k].playing {
                                d.toggle_play(k);
                            }
                        }
                        if !s.decks[1].synced {
                            d.toggle_sync(1);
                        }
                        return;
                    }
                }
            });
        }
        // --pads beatloop: both decks' pads in that mode (screenshots)
        if let Some(m) = arg("--pads") {
            app.pad_mode = [crate::club::PadMode::named(&m); 2];
        }
        // --fx echo: FX1 on with that effect (screenshots)
        if let Some(name) = arg("--fx") {
            let mut d = app.desk.lock().unwrap();
            if let Some(k) = wo_deskcore::beat_fx::BeatFxKind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(&name.replace('-', " "))) {
                d.set_fx_kind(0, k);
                d.set_fx_on(0, true);
            }
        }
        // --play: the crate's shelf played in order (screenshots)
        if std::env::args().any(|a| a == "--play") {
            app.desk.lock().unwrap().play_shelf(None);
        }
        // --show-scene <id>: that scene's page over the rotation (screenshots)
        if let Some(id) = arg("--show-scene") {
            app.show_room = 1;
            app.show_scene = Some(id);
            app.scene_ui.scroll = arg("--scroll").and_then(|y| y.parse().ok());
        }
        app
    }

    /// The Desk's window over `desk`, its clock on its own thread or (`clock` false: tests)
    /// ticked by whoever draws it.
    fn with(ctx: &egui::Context, mut desk: Desk, bench: Option<Bench>, clock: bool) -> Self {
        fonts(ctx);
        ui::style(ctx);
        let prefs = Prefs::read();
        desk.set_crossfader_assign(prefs.xf_assign());
        desk.set_auto_gain_on(prefs.auto_gain);
        desk.set_fade_secs(prefs.auto_dj_fade);
        desk.set_tempo_return_secs(prefs.tempo_return_secs);
        desk.set_in_order(prefs.auto_dj_in_order);
        motion::set_reduced(ctx, prefs.reduced_motion);
        let tex = |name: &str, b: wo_deskcore::Backdrop| {
            ctx.load_texture(name, ColorImage::from_rgba_unmultiplied([b.width as usize, b.height as usize], &b.rgba), TextureOptions::LINEAR)
        };
        let desk = Arc::new(Mutex::new(desk));
        #[cfg(target_os = "linux")]
        if clock {
            mpris::start(desk.clone(), ctx.clone());
        }
        App {
            clock: clock.then(|| keep_time(desk.clone(), ctx.clone())),
            desk,
            stage_pic: None,
            preview_seen: false,
            glass: Glass::new(ctx),
            ball: tex("ball", wo_deskcore::backdrop::ball()),
            search: String::new(),
            bench,
            shot: None,
            cue_held: [false; 2],
            auto_tab: 0,
            plan_open: false,
            set_shape: Default::default(),
            fits_asked: false,
            usb_sign_in: false,
            similar_asked: None,
            similar_fresh: 50,
            search_at: None,
            searched: String::new(),
            form: (wo_house::DEFAULT_SERVER.to_owned(), String::new(), String::new()),
            app_sign_in: Desk::app_sign_in_here(),
            cursor: 0,
            tree: Default::default(),
            load_pressed: [None; 2],
            found_tab: 0,
            page: show::Page::Booth,
            listen_cover: None,
            said: (0, None),
            strobe: false,
            show_tab: 0,
            show_room: 0,
            show_scene: None,
            board: Default::default(),
            scene_ui: Default::default(),
            faves_ui: Default::default(),
            prompt: None,
            milk_list: false,
            milk_query: String::new(),
            milk_filter: Default::default(),
            prefs,
            sleeves: Default::default(),
            toasts: Default::default(),
            overlay: None,
            overlay_was: None,
            sort: (Sort::Fits, false),
            pad_fired: [[0; 8]; 2],
            zoom: 110.0,
            overview_kept: [None, None],
            rb_overview_kept: [None, None],
            lane_held: [false; 2],
            pad_mode: [crate::club::PadMode::HotCue; 2],
            pad_fx_held: None,
            platters: Default::default(),
            platter_at: [Rect::NOTHING; 2],
            flights: vec![],
            seen: (None, false, None),
            updates: None,
            follow_failed: None,
            follow_here: None,
            rekordbox_seen: None,
            update_said: None,
        }
    }

    /// What the toasts say: the crate's trouble when it comes, a sign-in, the stage's
    /// trouble.
    fn news(&mut self, desk: &Desk) {
        let lib = desk.library();
        if lib.error != self.seen.0 {
            if let Some(e) = &lib.error {
                self.toasts.say(e.clone(), Tone::Danger);
            }
            self.seen.0 = lib.error.clone();
        }
        let signed = desk.house().is_some();
        if signed != self.seen.1 {
            if signed && let Some((server, user)) = desk.house() {
                let host = server.trim_start_matches("https://").to_owned();
                self.toasts.say(match user {
                    Some(u) => format!("Signed in to {host} as {u}"),
                    None => format!("Signed in to {host}"),
                }, Tone::Ok);
            } else if !signed {
                self.sleeves.clear();
            }
            self.seen.1 = signed;
        }
        // a newer build fetched: said once
        if let Some(wo_update::State::Ready(m)) = self.updates.as_ref().map(wo_update::Updater::state)
            && self.update_said.as_ref() != Some(&m.stamp)
        {
            self.toasts.say(format!("A newer Desk ({}) is ready: it goes in at the next start, or now with Update at the top", wo_update::pretty_stamp(&m.stamp)), Tone::Ok);
            self.update_said = Some(m.stamp);
        }
        let trouble = desk.stage().trouble;
        if trouble != self.seen.2 {
            if let Some(t) = &trouble {
                self.toasts.say(t.clone(), Tone::Warm);
            }
            self.seen.2 = trouble;
        }
    }

    /// The side panels shown: the stage's picture, the Auto DJ (this layout's), neither
    /// where C folded them all away.
    pub(crate) fn side_panels(&self) -> (bool, bool) {
        let wide = self.prefs.wide_crate;
        let club = self.prefs.layout == wo_deskcore::DeskLayout::Club;
        (!wide && self.prefs.stage_panel, !wide && if club { self.prefs.club_auto_dj } else { self.prefs.auto_dj_panel })
    }

    /// The stage's picture shown or not; kept (C's fold lifted, so it shows).
    pub(crate) fn toggle_stage_panel(&mut self, ctx: &egui::Context) {
        let (on, _) = self.side_panels();
        self.prefs.stage_panel = !on;
        self.prefs.wide_crate = false;
        self.save_prefs(ctx);
    }

    /// The Auto DJ (this layout's) shown or not; kept.
    pub(crate) fn toggle_auto_dj_panel(&mut self, ctx: &egui::Context) {
        let (_, on) = self.side_panels();
        if self.prefs.layout == wo_deskcore::DeskLayout::Club {
            self.prefs.club_auto_dj = !on;
        } else {
            self.prefs.auto_dj_panel = !on;
        }
        self.prefs.wide_crate = false;
        self.save_prefs(ctx);
    }

    /// The booth's side panels folded away (the crate wide), or back; kept.
    pub(crate) fn toggle_wide_crate(&mut self, ctx: &egui::Context) {
        self.prefs.wide_crate = !self.prefs.wide_crate;
        self.save_prefs(ctx);
    }

    /// The WetOwl's layout or rekordbox's, the other one; kept.
    pub(crate) fn toggle_layout(&mut self, ctx: &egui::Context) {
        use wo_deskcore::DeskLayout;
        self.prefs.layout = if self.prefs.layout == DeskLayout::Club { DeskLayout::WetOwl } else { DeskLayout::Club };
        self.save_prefs(ctx);
    }

    /// The effects: rekordbox's layout's row under the decks shown or hidden (kept); the
    /// WetOwl's, their panel over the booth.
    pub(crate) fn toggle_fx_panel(&mut self, ctx: &egui::Context) {
        if self.prefs.layout == wo_deskcore::DeskLayout::Club {
            self.prefs.club_fx = !self.prefs.club_fx;
            self.save_prefs(ctx);
        } else {
            self.overlay = if self.overlay == Some(Overlay::Fx) { None } else { Some(Overlay::Fx) };
        }
    }

    /// The waveforms zoomed a step in (1) or out (−1), along rekordbox's halvings.
    pub(crate) fn zoom_step(&mut self, dir: i32) {
        const STEPS: [f32; 7] = [40.0, 56.0, 80.0, 112.0, 160.0, 224.0, 320.0];
        let at = STEPS.iter().position(|&z| z >= self.zoom - 1.0).unwrap_or(STEPS.len() - 1) as i32;
        let at = if dir > 0 && STEPS[at as usize] > self.zoom + 1.0 { at } else { at + dir };
        self.zoom = STEPS[at.clamp(0, STEPS.len() as i32 - 1) as usize];
    }

    pub(crate) fn save_prefs(&mut self, ctx: &egui::Context) {
        // (never the Desk's lock here: its callers, the settings and the keys, hold it already)
        motion::set_reduced(ctx, self.prefs.reduced_motion);
        self.prefs.save();
    }
}

impl eframe::App for App {
    /// The window going: following stopped first (rkbx_link with it, its port let go).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Ok(mut d) = self.desk.lock() {
            d.stop_following();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t0 = Instant::now();
        // another launch asked for a page (the launcher's Listen action)
        #[cfg(target_os = "linux")]
        if let Some(p) = mpris::take_page_request().as_deref().and_then(page_named) {
            self.page = p;
        }
        let (full, moving, stage) = self.frame(ui);
        let work = t0.elapsed().as_secs_f32() * 1000.0;
        if let Some(b) = &mut self.bench {
            b.size = (full.width() as u32, full.height() as u32);
            if self.shot.is_none() && b.frame(work) {
                let (tx, rx) = mpsc::channel();
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let _ = tx.send(img);
                })));
                self.shot = Some(rx);
            }
            if let Some(rx) = &self.shot
                && let Ok(img) = rx.try_recv() {
                    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    println!("{}", b.finish(Some((img.size[0] as u32, img.size[1] as u32, &rgba))));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            ui.ctx().request_repaint();
        } else if moving {
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(if stage { 100 } else { 250 }));
        }
    }
}

impl App {
    /// One frame of the window: the keys, the pictures, the page and what is over it. The
    /// window's rect, whether anything moves (a frame wanted at once) and whether a stage
    /// shows (a picture ten times a second).
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui) -> (Rect, bool, bool) {
        let t0 = Instant::now();
        ui::fit(ui.ctx());
        ui::tokens::set_club(self.prefs.layout == wo_deskcore::DeskLayout::Club);
        let shared = self.desk.clone();
        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        let desk: &mut Desk = &mut guard;
        let locked = t0.elapsed().as_secs_f32() * 1000.0;
        // the keyboard, unless a field is being typed in
        if !ui.ctx().egui_wants_keyboard_input() {
            let keys: Vec<(egui::Key, egui::Modifiers)> = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                        _ => None,
                    })
                    .collect()
            });
            for (k, m) in keys {
                self.key(desk, k, m, &ui.ctx().clone());
            }
            self.board_keys(desk, ui);
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.overlay = None;
        }
        self.stage_picture(ui.ctx(), desk);
        self.glass.update(desk, &self.prefs);
        self.news(desk);
        // the set taken up again after a restart, said once
        if let Some(w) = desk.take_resumed() {
            self.toasts.say(w, ui::tokens::Tone::Ok);
        }
        let s = desk.snapshot();
        let full = ui.max_rect();
        let p = ui.painter().clone();
        // (the glass is opaque: no ground under it)
        self.glass.draw(ui.ctx(), &p, full, self.prefs.backdrop_light);
        self.preview_seen = false;
        if self.page == show::Page::Kit {
            gallery::draw(self, ui, &p, full);
        } else {
            self.draw(desk, ui, &p, full, &s);
        }
        // the stage's picture as smooth as the show while the booth shows it; else a few a
        // second for the glass
        if self.preview_seen {
            desk.want_stage_pictures(60, 480);
        } else {
            desk.want_stage_pictures(10, 640);
        }
        self.overlays(desk, ui, full);
        // a control being mapped stops listening with the controllers page closed (Esc, ×)
        if self.overlay != Some(Overlay::Controllers) && matches!(desk.learning_control(), wo_control::Learning::Listening(_)) {
            desk.stop_learning_control();
        }
        self.prompt_window(desk, ui.ctx(), full);
        self.toasts.draw(ui.ctx(), full);
        // repaint while anything moves; else a few times a second (the set's clock, a search
        // pausing), and at once when the clock's thread hears of a change
        let moving = s.decks.iter().any(|d| d.playing || d.decoded < 1.0) || s.mix.is_some_and(|m| m.mixing) || desk.library().loading || desk.library().signing_in;
        let stage = desk.stage().stages > 0;
        drop(guard);
        if std::env::var_os("WO_UI_TIMES").is_some() {
            eprintln!("ui: {:.2} ms, {locked:.2} of it waiting for the Desk", t0.elapsed().as_secs_f32() * 1000.0);
        }
        (full, moving, stage)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some((stop, t)) = self.clock.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = t.join();
        }
    }
}

/// The Desk's own clock: a tick every few milliseconds, whatever the window does, and at
/// once when a controller says something (its doorbell); the window told when something
/// from outside it changed the Desk (a controller, the house).
fn keep_time(desk: Arc<Mutex<Desk>>, ctx: egui::Context) -> (Arc<AtomicBool>, JoinHandle<()>) {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let bell = desk.lock().unwrap_or_else(|e| e.into_inner()).doorbell();
    let t = thread::Builder::new()
        .name("desk clock".into())
        .spawn(move || {
            let mut seen = 0;
            while !s.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                let changes = {
                    let mut d = desk.lock().unwrap_or_else(|e| e.into_inner());
                    d.tick();
                    d.changes()
                };
                if changes != seen {
                    seen = changes;
                    ctx.request_repaint();
                }
                // 4 ms between ticks, or less when a controller speaks — never under 1 ms,
                // so a spinning jog (a message a millisecond) leaves the window its turns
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
        .expect("the Desk's clock");
    (stop, t)
}

impl App {
    /// The stage's newest picture into a texture, when there is a new one.
    fn stage_picture(&mut self, ctx: &egui::Context, desk: &Desk) {
        let Some((n, pic)) = desk.stage_thumb() else {
            self.stage_pic = None;
            return;
        };
        if self.stage_pic.as_ref().is_some_and(|(m, _)| *m == n) {
            return;
        }
        let img = ColorImage::from_rgba_unmultiplied([pic.width, pic.height], &pic.rgba);
        match &mut self.stage_pic {
            Some((m, tex)) => {
                tex.set(img, TextureOptions::LINEAR);
                *m = n;
            }
            None => self.stage_pic = Some((n, ctx.load_texture("stage", img, TextureOptions::LINEAR))),
        }
    }
}

/// The window's icon (the launcher's, for X11 and Windows; Wayland takes the launcher's).
/// Following rekordbox, when the settings say so or `--follow rekordbox` does: the music
/// folders and rkbx_link the settings chose (`--music <dir>`… instead, for this run) and
/// `--rkbx <addr>` (where rkbx_link sends).
fn follow_options(prefs: &Prefs) -> Option<wo_deskcore::FollowOptions> {
    let a: Vec<String> = std::env::args().collect();
    let after = |name: &str| a.windows(2).filter(|w| w[0] == name).map(|w| w[1].clone()).collect::<Vec<_>>();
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

/// `args` without `--follow <what>` (the settings decide that now).
fn restart_args(mut args: Vec<String>) -> Vec<String> {
    while let Some(i) = args.iter().position(|a| a == "--follow") {
        args.drain(i..(i + 2).min(args.len()));
    }
    args
}

/// This Desk started again, with its arguments but `--follow rekordbox`.
fn restart() {
    let args = restart_args(std::env::args().skip(1).collect());
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(&args).spawn()) {
        Ok(_) => {}
        Err(e) => eprintln!("restarting the Desk: {e}"),
    }
}

#[cfg(test)]
mod follow_tests {
    use super::*;

    #[test]
    fn a_restart_leaves_following_to_the_settings() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(restart_args(a(&["--follow", "rekordbox", "--stage"])), a(&["--stage"]));
        assert_eq!(restart_args(a(&["--size", "1440x860", "--follow", "rekordbox"])), a(&["--size", "1440x860"]));
        assert_eq!(restart_args(a(&["--follow"])), a(&[]));
    }

    #[test]
    fn the_settings_alone_turn_following_on() {
        // (this test's own arguments carry no --follow)
        assert!(follow_options(&Prefs::default()).is_none());
        let p = Prefs { follow_rekordbox: true, music_folders: vec!["D:/Music".into()], rkbx_link: Some("D:/rkbx".into()), ..Default::default() };
        let o = follow_options(&p).unwrap();
        assert_eq!(o.music, vec![std::path::PathBuf::from("D:/Music")]);
        assert_eq!(o.rkbx_link, Some("D:/rkbx".into()));
        assert!(o.run_rkbx);
    }
}

fn icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../../../deploy/icon-64.png")).expect("the icon").to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// OpenGL on Linux (measured: 60 fps on the HP's Vega 8), wgpu elsewhere;
/// WO_RENDERER=glow|wgpu chooses.
fn glow() -> bool {
    match std::env::var("WO_RENDERER").as_deref() {
        Ok("glow") => true,
        Ok("wgpu") => false,
        _ => cfg!(target_os = "linux"),
    }
}

/// A Mac opens the Desk from Finder with its output going nowhere: there it writes to
/// ~/Library/Logs/WetOwl Desk.log instead (the stage window it starts writes there too).
/// From a terminal it writes to the terminal, as everywhere.
#[cfg(target_os = "macos")]
fn log_to_file() {
    use std::io::IsTerminal;
    use std::os::fd::AsRawFd;
    if std::io::stderr().is_terminal() {
        return;
    }
    let Some(home) = std::env::var_os("HOME") else { return };
    let dir = std::path::Path::new(&home).join("Library/Logs");
    let _ = std::fs::create_dir_all(&dir);
    let Ok(log) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("WetOwl Desk.log")) else { return };
    // SAFETY: dup2 onto the standard descriptors, before any thread writes to them.
    unsafe {
        libc::dup2(log.as_raw_fd(), 1);
        libc::dup2(log.as_raw_fd(), 2);
    }
    eprintln!("---- WetOwl Desk {} started", env!("CARGO_PKG_VERSION"));
}

/// A page by its name on the command line or over D-Bus.
fn page_named(name: &str) -> Option<show::Page> {
    Some(match name {
        "booth" => show::Page::Booth,
        "show" => show::Page::Show,
        "kit" => show::Page::Kit,
        "board" => show::Page::Board,
        "listen" => show::Page::Listen,
        _ => return None,
    })
}

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    log_to_file();
    // Started again while a Desk runs (the launcher, its Listen action): that Desk shows the
    // page and comes forward, this one quits. Only for a plain start or `--page X`, so test
    // and screenshot runs (other flags, or WETOWL_DESK_NEW=1) still start their own.
    #[cfg(target_os = "linux")]
    {
        let a: Vec<String> = std::env::args().skip(1).collect();
        let page = match a.as_slice() {
            [] => Some(String::new()),
            [f, p] if f == "--page" => Some(p.clone()),
            _ => None,
        };
        if let Some(page) = page
            && std::env::var_os("WETOWL_DESK_NEW").is_none()
            && mpris::hand_off(&page)
        {
            eprintln!("a Desk already runs: handed it {page:?}");
            return Ok(());
        }
    }
    // a newer build fetched last time goes in now (and is started instead of this one)
    wo_update::at_start();
    let updates = wo_update::Updater::start();
    let renderer = if glow() { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu };
    // A laptop's screen on a Mac is about 1500 points wide: the full design at 1920 would
    // open past its edges. The booth lays itself out for whatever the window is.
    let size = if cfg!(target_os = "macos") { [1440.0, 860.0] } else { [1920.0, 1080.0] };
    // --size 1440x860: the window at that size (screenshots of the smaller layouts)
    let args: Vec<String> = std::env::args().collect();
    let size = args
        .windows(2)
        .find(|w| w[0] == "--size")
        .and_then(|w| w[1].split_once('x').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?])))
        .unwrap_or(size);
    let options = eframe::NativeOptions {
        renderer,
        viewport: egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size([960.0, 600.0]).with_title("WetOwl Desk").with_app_id("wetowl-desk").with_icon(icon()),
        ..Default::default()
    };
    let u = updates.clone();
    let r = eframe::run_native(
        "WetOwl Desk",
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc);
            app.updates = Some(u);
            Ok(Box::new(app))
        }),
    );
    // following rekordbox turned on or off: this Desk again, as it was started (but for a
    // --follow, which the settings now decide)
    if RESTART.load(Ordering::Relaxed) && !updates.restarting() {
        restart();
    }
    // "Restart now" in the settings: the window gone, the update in, the new Desk started
    if updates.restarting()
        && let Err(e) = wo_update::relaunch_into_update()
    {
        eprintln!("updates: {e}");
    }
    r
}


impl App {
    /// The booth's keys, the v1 booth's map: 1 2 play, Q W sync, Z X start in step, F G
    /// kill the bass, A the Auto DJ, M or Space mix now, S or N not that, P the plan, ← → the
    /// crossfader (with shift: nudge the master), [ ] a 16-beat loop, H the show's hit,
    /// B its blackout, ? the keys, ⌘, (Ctrl ,) the settings, Esc closes what is over the page.
    fn key(&mut self, d: &mut Desk, k: egui::Key, m: egui::Modifiers, ctx: &egui::Context) {
        use egui::Key as K;
        // Listening: Space plays / pauses, ← → 10 s, ⌘← ⌘→ the record before / after.
        if self.page == show::Page::Listen && d.player().is_some() {
            match k {
                K::Space => return d.list_toggle_play(),
                K::ArrowLeft if m.command => return d.list_back(),
                K::ArrowRight if m.command => return d.list_next(),
                K::ArrowLeft | K::ArrowRight => {
                    if let Some(pl) = d.player() {
                        let to = pl.position + if k == K::ArrowLeft { -10.0 } else { 10.0 };
                        d.list_seek(to.clamp(0.0, (pl.length - 1.0).max(0.0)));
                    }
                    return;
                }
                _ => {}
            }
        }
        match k {
            K::Num1 => d.toggle_play(0),
            K::Num2 => d.toggle_play(1),
            K::Q => d.toggle_sync(0),
            K::W => d.toggle_sync(1),
            K::Z => d.start_in_step(0),
            K::X => d.start_in_step(1),
            K::F => d.kill(0, 0),
            K::G => d.kill(1, 0),
            K::A => {
                let on = d.snapshot().auto;
                d.set_auto(!on);
            }
            K::M | K::Space => d.mix_now(),
            K::S | K::N => d.not_that(),
            K::P => self.plan_open = !self.plan_open,
            K::C => self.toggle_wide_crate(ctx),
            K::ArrowLeft | K::ArrowRight => {
                let dir = if k == K::ArrowLeft { -1.0 } else { 1.0 };
                if m.shift {
                    d.nudge_by(d.master(), dir * 0.01);
                } else {
                    let x = d.crossfader() + dir as f32 * 0.05;
                    d.hand_crossfader(x);
                }
            }
            K::K => self.page = if self.page == show::Page::Show { show::Page::Booth } else { show::Page::Show },
            K::Comma if m.command => self.overlay = if self.overlay == Some(Overlay::Settings) { None } else { Some(Overlay::Settings) },
            K::Comma => d.show(ShowHand::Previous),
            K::Period => d.show(ShowHand::Next),
            K::J => d.show(ShowHand::Mosh),
            K::L if m.command => self.toggle_layout(ctx),
            K::E => self.toggle_fx_panel(ctx),
            K::Plus | K::Equals => self.zoom_step(1),
            K::Minus => self.zoom_step(-1),
            K::L => {
                let held = d.stage().held;
                d.show(ShowHand::Hold(!held));
            }
            K::V => {
                let on = !d.stage().freeze;
                d.show(ShowHand::Freeze(on));
            }
            K::H => d.show(ShowHand::Hit),
            K::B => {
                let on = !d.stage().blackout;
                d.show(ShowHand::Blackout(on));
            }
            K::OpenBracket => d.loop_beats(0, 16.0),
            K::CloseBracket => d.loop_beats(1, 16.0),
            K::Questionmark | K::Slash if m.shift || k == K::Questionmark => {
                self.overlay = if self.overlay == Some(Overlay::Keys) { None } else { Some(Overlay::Keys) };
            }
            K::Escape => {
                self.overlay = None;
                self.milk_list = false;
            }
            _ => {}
        }
    }
}
