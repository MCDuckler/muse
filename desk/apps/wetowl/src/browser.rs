//! The booth's browser, as rekordbox's in its layout: the tree on the left (the house's
//! shelves, the playlists, the sticks, the histories; signed out, the sticks or the sign-in),
//! the search with MASTER beside it, a strip for the shelf open, then dense rows in
//! rekordbox's columns (#, artwork, Preview, Track Title, Artist, Album, Genre, BPM, Key,
//! Time, Rating, Date Added and the Desk's Fits), the least needed dropped as it narrows.
//! A search signed in has the songs and lists found elsewhere on its other tabs. The egui
//! Desk's crate (apps/wetowl-desk/src/booth.rs crate_, club_browser.rs), ported.
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, UniformListScrollHandle, Window, canvas, div, prelude::*, px,
    uniform_list,
};
use lumen_ui::controls::{symbol, tip};
use lumen_ui::input::{InputEvent, TextInput};
use lumen_ui::menu::{self, Item};
use lumen_ui::theme::{self, Mode, pal};
use wo_deskcore::{Record, Row, Shelf, Snapshot, WaveStyle};
use wo_house::Found;

use crate::booth::{LIT, Look, button, look, words};
use crate::paint::{self, MONO, c, c_a, fx, mix, poly, rect, vline};
use crate::wave::{self, Anchor, Columns, R};
use crate::{WetOwl, lock};
use lumen_ui::chrome;

/// A row's height.
const ROW: f32 = 18.0;
const LOADED: u32 = 0x2BC46B;
const PLAYED: u32 = 0x6FA7C9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    /// The Desk's order: the decks' records first, then by fit to the master.
    Fits,
    Title,
    Artist,
    Album,
    Genre,
    Bpm,
    Key,
    Time,
    Rating,
    Added,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Col {
    Num,
    Art,
    Preview,
    Title,
    Artist,
    Album,
    Genre,
    Bpm,
    Key,
    Time,
    Rating,
    Added,
    Fits,
}

impl Col {
    fn head(self) -> &'static str {
        match self {
            Col::Num => "#",
            Col::Art => "",
            Col::Preview => "Preview",
            Col::Title => "Track Title",
            Col::Artist => "Artist",
            Col::Album => "Album",
            Col::Genre => "Genre",
            Col::Bpm => "BPM",
            Col::Key => "Key",
            Col::Time => "Time",
            Col::Rating => "Rating",
            Col::Added => "Date Added",
            Col::Fits => "Fits",
        }
    }

    fn sort(self) -> Option<Sort> {
        Some(match self {
            Col::Title => Sort::Title,
            Col::Artist => Sort::Artist,
            Col::Album => Sort::Album,
            Col::Genre => Sort::Genre,
            Col::Bpm => Sort::Bpm,
            Col::Key => Sort::Key,
            Col::Time => Sort::Time,
            Col::Rating => Sort::Rating,
            Col::Added => Sort::Added,
            Col::Fits => Sort::Fits,
            _ => return None,
        })
    }

    fn right(self) -> bool {
        matches!(self, Col::Bpm | Col::Time)
    }
}

/// The columns across a browser `w` wide, each with its width (8 px between).
fn columns_for(w: f32) -> Vec<(Col, f32)> {
    let mut fixed = vec![(Col::Num, 30.0), (Col::Art, 18.0), (Col::Preview, 104.0), (Col::Genre, 86.0), (Col::Bpm, 54.0), (Col::Key, 38.0), (Col::Time, 48.0), (Col::Rating, 70.0), (Col::Added, 80.0), (Col::Fits, 52.0)];
    let mut album = true;
    let need = |fixed: &[(Col, f32)], album: bool| fixed.iter().map(|c| c.1 + 8.0).sum::<f32>() + if album { 3.0 * 150.0 } else { 2.0 * 160.0 } + 16.0;
    for drop in [Col::Added, Col::Rating, Col::Genre, Col::Fits, Col::Preview] {
        if need(&fixed, album) <= w {
            break;
        }
        if drop == Col::Fits && album {
            album = false;
            if need(&fixed, album) <= w {
                break;
            }
        }
        fixed.retain(|c| c.0 != drop);
    }
    let flex = (w - fixed.iter().map(|c| c.1 + 8.0).sum::<f32>() - 16.0 - if album { 24.0 } else { 16.0 }).max(200.0);
    let shares: Vec<(Col, f32)> = if album { vec![(Col::Title, 0.42), (Col::Artist, 0.31), (Col::Album, 0.27)] } else { vec![(Col::Title, 0.57), (Col::Artist, 0.43)] };
    let order = [Col::Num, Col::Art, Col::Preview, Col::Title, Col::Artist, Col::Album, Col::Genre, Col::Bpm, Col::Key, Col::Time, Col::Rating, Col::Added, Col::Fits];
    order
        .into_iter()
        .filter_map(|c| fixed.iter().find(|f| f.0 == c).map(|f| f.1).or_else(|| shares.iter().find(|s| s.0 == c).map(|s| s.1 * flex)).map(|w| (c, w.floor())))
        .collect()
}

/// A row of the tree, for a controller's browse.
#[derive(Clone, Debug, PartialEq)]
enum TreeEntry {
    Open(Shelf),
    Fits,
    Similar,
}

/// What the browser keeps between frames.
pub struct Crate {
    pub input: Entity<TextInput>,
    /// What was typed, and when last (the house is asked once typing pauses).
    typed_at: Option<Instant>,
    /// What the house was last asked.
    searched: String,
    pub sort: (Sort, bool),
    pub cursor: usize,
    pub scroll: UniformListScrollHandle,
    found_scroll: UniformListScrollHandle,
    /// In the house, elsewhere, lists (a search's tabs).
    found_tab: usize,
    similar_fresh: u8,
    /// Signed out with a stick in: the sign-in shown instead of the stick's shelves.
    usb_sign_in: bool,
    form: [Entity<TextInput>; 3],
    app_sign_in: bool,
    /// LOAD pressed lately, each deck (twice quickly: Instant Doubles).
    load_pressed: [Option<Instant>; 2],
    /// A controller's browse in the tree: on, at which row, the rows.
    tree_on: bool,
    tree_at: usize,
    tree_rows: Vec<(i64, TreeEntry)>,
    tree_scroll_to: bool,
    /// The rows listed this frame (sorted).
    rows: Arc<Vec<Row>>,
    found: Arc<Vec<Found>>,
    /// The record (or the song from elsewhere) a menu was opened on.
    menu_rec: Option<Record>,
    menu_found: Option<Found>,
}

impl Crate {
    pub fn new(window: &mut Window, cx: &mut Context<WetOwl>) -> Crate {
        let input = cx.new(|cx| TextInput::new("", "Search", cx).bare());
        cx.subscribe_in(&input, window, |this: &mut WetOwl, input, ev: &InputEvent, _, cx| {
            match ev {
                InputEvent::Changed => this.crate_.typed_at = Some(Instant::now()),
                InputEvent::Submit => this.crate_.typed_at = Some(Instant::now() - std::time::Duration::from_secs(1)),
                InputEvent::Cancel => input.update(cx, |i, cx| i.set_text("", cx)),
            }
            cx.notify();
        })
        .detach();
        let form = [cx.new(|cx| TextInput::new("", "House address", cx)), cx.new(|cx| TextInput::new("", "Name", cx)), cx.new(|cx| TextInput::new("", "Password", cx).secret())];
        cx.subscribe_in(&form[2], window, |this: &mut WetOwl, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Submit) {
                this.sign_in(cx);
            }
        })
        .detach();
        Crate {
            input,
            typed_at: None,
            searched: String::new(),
            sort: (Sort::Fits, false),
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
            found_scroll: UniformListScrollHandle::new(),
            found_tab: 0,
            similar_fresh: 50,
            usb_sign_in: false,
            form,
            app_sign_in: wo_deskcore::Desk::app_sign_in_here(),
            load_pressed: [None; 2],
            tree_on: false,
            tree_at: 0,
            tree_rows: vec![],
            tree_scroll_to: false,
            rows: Arc::new(vec![]),
            found: Arc::new(vec![]),
            menu_rec: None,
            menu_found: None,
        }
    }
}

thread_local! {
    /// The list's width last frame (the columns follow it).
    static LIST_W: Cell<f32> = const { Cell::new(1100.0) };
    /// What a row's preview had to say (a toast), taken by the next frame.
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// What a row's menu does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Queue,
    Unqueue,
    PlayFrom,
    PlayNext,
    UpNext,
    Dismiss,
    Uncheck,
    AddTo(i64),
    OnDeck(usize),
    // a song or a list from elsewhere
    Get,
    FoundOnDeck(usize),
    Open,
    Take,
    CopyLink,
    /// A shelf from the browser's title menu.
    Shelf(ShelfPick),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShelfPick {
    All,
    Fits,
    Queue,
    Similar,
    Check,
    Playlist(i64),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct CrateDo(pub Op);

impl WetOwl {
    pub fn on_crate_do(&mut self, a: &CrateDo, _: &mut Window, cx: &mut Context<Self>) {
        if let Op::Shelf(pick) = a.0 {
            return match pick {
                ShelfPick::All => self.open_shelf_clean(Shelf::All, cx),
                ShelfPick::Fits => self.open_fits(cx),
                ShelfPick::Queue => self.open_shelf_clean(Shelf::Queue, cx),
                ShelfPick::Similar => self.open_similar(self.crate_.similar_fresh, cx),
                ShelfPick::Check => self.open_shelf_clean(Shelf::Check, cx),
                ShelfPick::Playlist(id) => {
                    let name = lock(&self.desk).crate_library().playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                    self.open_shelf_clean(Shelf::Playlist { id, name }, cx)
                }
            };
        }
        let mut d = lock(&self.desk);
        let said = match (a.0, self.crate_.menu_rec.clone(), self.crate_.menu_found.clone()) {
            (Op::Queue, Some(r), _) => {
                d.queue_add(r.clone());
                Some(format!("{} queued", r.title))
            }
            (Op::Unqueue, Some(r), _) => {
                d.queue_remove(r.id);
                None
            }
            (Op::PlayFrom, Some(r), _) => {
                d.play_shelf(Some(r.id));
                Some(format!("Playing in order from {}", r.title))
            }
            (Op::PlayNext, Some(r), _) => {
                d.list_play_next(r.clone());
                Some(format!("{} plays next", r.title))
            }
            (Op::UpNext, Some(r), _) => {
                d.list_add(r.clone());
                Some(format!("{} added to Up Next", r.title))
            }
            (Op::Dismiss, Some(r), _) => {
                d.dismiss(r.id);
                None
            }
            (Op::Uncheck, Some(r), _) => {
                d.uncheck(r.id);
                None
            }
            (Op::AddTo(p), Some(r), _) => {
                d.add_to_playlist(p, &r);
                Some(format!("{} added", r.title))
            }
            (Op::OnDeck(k), Some(r), _) => {
                d.load_by_hand(k, r.clone());
                Some(format!("{} on deck {}", r.title, k + 1))
            }
            (Op::Get, _, Some(f)) => {
                d.get_found(&f);
                None
            }
            (Op::FoundOnDeck(k), _, Some(f)) => {
                d.load_found(k, &f);
                None
            }
            (Op::Open, _, Some(f)) => {
                d.open_found(&f);
                None
            }
            (Op::Take, _, Some(f)) => {
                d.take_found_list(&f);
                None
            }
            (Op::CopyLink, _, Some(f)) => {
                if let Some(u) = f.url {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(u));
                }
                None
            }
            _ => None,
        };
        drop(d);
        if let Some(s) = said {
            self.toast(s);
        }
        cx.notify();
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let [a, b, p] = &self.crate_.form;
        let (a, b, p) = (a.read(cx).text().to_string(), b.read(cx).text().to_string(), p.read(cx).text().to_string());
        let mut d = lock(&self.desk);
        if !d.library().signing_in {
            d.sign_in(&a, &b, &p);
        }
        drop(d);
        cx.notify();
    }

    /// A list from the music's sidebar into the booth's browser.
    pub fn booth_open_shelf(&mut self, s: Shelf, cx: &mut Context<Self>) {
        self.open_shelf_clean(s, cx);
    }

    pub(crate) fn open_shelf_clean(&mut self, s: Shelf, cx: &mut Context<Self>) {
        self.booth.room = crate::booth::Room::Performance;
        self.crate_.input.update(cx, |i, cx| i.set_text("", cx));
        self.crate_.typed_at = None;
        self.crate_.searched.clear();
        self.crate_.cursor = 0;
        lock(&self.desk).open_shelf(s);
        cx.notify();
    }

    /// Up / down the browser's rows (the keys), kept in view.
    pub fn crate_step(&mut self, by: i64, cx: &mut Context<Self>) {
        let n = self.crate_.rows.len() as i64;
        if n == 0 {
            return;
        }
        self.crate_.cursor = (self.crate_.cursor as i64 + by).clamp(0, n - 1) as usize;
        self.crate_.scroll.scroll_to_item(self.crate_.cursor, gpui::ScrollStrategy::Center);
        cx.notify();
    }

    /// The row under the cursor onto the deck not the master's (Enter, a double-click).
    pub fn crate_load(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        let i = i.unwrap_or(self.crate_.cursor);
        let Some(row) = self.crate_.rows.get(i).cloned() else { return };
        if !row.record.playable() || row.on_deck.is_some() {
            return;
        }
        let mut d = lock(&self.desk);
        let free = d.snapshot().decks.iter().position(|k| !k.master).unwrap_or(1);
        d.load_by_hand(free, row.record.clone());
        drop(d);
        self.toast(format!("{} on deck {}", row.record.title, free + 1));
        cx.notify();
    }

    /// A controller's browse: SHIFT + press (−1, 0) the tree, a press (1, 0) opens the row
    /// marked there, a turn (0, dy) moves along the tree or the rows. Returns the rows' turn.
    fn tree_browse(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) -> i32 {
        let b = &mut self.crate_;
        if dx < 0 && !b.tree_rows.is_empty() {
            if !b.tree_on {
                let open = lock(&self.desk).library().shelf.clone();
                b.tree_at = b.tree_rows.iter().position(|(_, e)| matches!(e, TreeEntry::Open(s) if *s == open)).unwrap_or(b.tree_at);
                b.tree_on = true;
                b.tree_scroll_to = true;
            }
            return 0;
        }
        if dx > 0 && b.tree_on {
            b.tree_on = false;
            match b.tree_rows.get(b.tree_at).map(|r| r.1.clone()) {
                Some(TreeEntry::Open(s)) => self.open_shelf_clean(s, cx),
                Some(TreeEntry::Fits) => self.open_fits(cx),
                Some(TreeEntry::Similar) => self.open_similar(self.crate_.similar_fresh, cx),
                None => {}
            }
            return 0;
        }
        if b.tree_on {
            if dy != 0 && !b.tree_rows.is_empty() {
                b.tree_at = (b.tree_at as i64 + dy as i64).clamp(0, b.tree_rows.len() as i64 - 1) as usize;
                b.tree_scroll_to = true;
            }
            return 0;
        }
        dy
    }

    pub(crate) fn open_fits(&mut self, cx: &mut Context<Self>) {
        self.booth.room = crate::booth::Room::Performance;
        self.crate_.input.update(cx, |i, cx| i.set_text("", cx));
        self.crate_.searched.clear();
        lock(&self.desk).open_fits();
        cx.notify();
    }

    pub(crate) fn open_similar(&mut self, fresh: u8, cx: &mut Context<Self>) {
        self.booth.room = crate::booth::Room::Performance;
        self.crate_.input.update(cx, |i, cx| i.set_text("", cx));
        self.crate_.searched.clear();
        self.crate_.similar_fresh = fresh;
        lock(&self.desk).open_similar(fresh);
        cx.notify();
    }
}

/// A Camelot key in wheel order ("8A" → (8, 0)); unknown keys last.
fn camelot(k: &str) -> (u8, u8) {
    let n: String = k.chars().take_while(|c| c.is_ascii_digit()).collect();
    match (n.parse::<u8>(), k.chars().last()) {
        (Ok(n), Some('A' | 'a')) => (n, 0),
        (Ok(n), Some('B' | 'b')) => (n, 1),
        _ => (99, 9),
    }
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn place_name(place: &str) -> &'static str {
    match place {
        "library" => "the house",
        "ytmusic" => "YouTube Music",
        "youtube" => "YouTube",
        "spotify" => "Spotify",
        "soundcloud" => "SoundCloud",
        "bandcamp" => "Bandcamp",
        _ => "elsewhere",
    }
}

fn place_chip(place: &str) -> Div {
    let (w, col) = match place {
        "library" => ("HOUSE", 0x9DA1AA),
        "ytmusic" => ("YTM", 0xE54B4B),
        "youtube" => ("YT", 0xC83A3A),
        "spotify" => ("SPOT", 0x3BC16A),
        "soundcloud" => ("SC", 0xF27A2E),
        "bandcamp" => ("BC", 0x4A9FC4),
        _ => ("?", 0x888888),
    };
    div().px(px(5.)).h(px(15.)).flex().items_center().rounded(px(3.)).border_1().border_color(c_a(col, 0.45)).bg(c_a(col, 0.14)).text_size(px(9.)).font_family(MONO).font_weight(FontWeight::SEMIBOLD).text_color(c(col)).child(w)
}

/// The colours of the browser in this look.
#[derive(Clone, Copy)]
struct Ink {
    l: Look,
    selected: u32,
    shade: u32,
    head: u32,
}

fn ink() -> Ink {
    let l = look();
    let rekordbox = theme::mode() == Mode::Rekordbox;
    Ink {
        l,
        selected: if rekordbox { 0x0B4F86 } else { pal().accent },
        shade: if rekordbox { 0x1F1F22 } else { mix(l.panel, l.text, 0.035) },
        head: if rekordbox { 0x232326 } else { mix(l.panel, l.text, 0.06) },
    }
}

// ---- the browser ----

pub fn view(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let k = ink();
    // what the preview said; the house's words on songs from elsewhere
    for s in SAID.take() {
        this.toast(s);
    }
    let said = lock(&this.desk).take_elsewhere_said();
    for s in said {
        this.toast(s);
    }
    // the house is asked once typing pauses (or on Enter), not on every key
    let text = this.crate_.input.read(cx).text().to_string();
    {
        let mut d = lock(&this.desk);
        let on_usb = matches!(d.library().shelf, Shelf::Usb { .. });
        let paused = this.crate_.typed_at.is_some_and(|t| t.elapsed().as_millis() > 350);
        if paused && d.house().is_some() && !on_usb && text != this.crate_.searched {
            this.crate_.found_tab = 0;
            this.crate_.searched = text.clone();
            this.crate_.typed_at = None;
            if !text.trim().is_empty() {
                d.open_shelf(Shelf::Search(text.clone()));
            } else {
                d.open_shelf(Shelf::All);
            }
        }
    }
    // the rows, sorted
    let mut rows = lock(&this.desk).rows(&text, snap.master_bpm);
    match this.crate_.sort {
        (Sort::Fits, false) => {}
        (Sort::Fits, true) => rows.reverse(),
        (by, back) => rows.sort_by(|a, b| {
            let (a, b) = (&a.record, &b.record);
            let o = match by {
                Sort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                Sort::Artist => a.artist.to_lowercase().cmp(&b.artist.to_lowercase()),
                Sort::Bpm => a.bpm.total_cmp(&b.bpm),
                Sort::Album => a.tags.album.to_lowercase().cmp(&b.tags.album.to_lowercase()),
                Sort::Genre => a.tags.genre.to_lowercase().cmp(&b.tags.genre.to_lowercase()),
                Sort::Time => a.seconds.cmp(&b.seconds),
                Sort::Rating => b.tags.rating.cmp(&a.tags.rating),
                Sort::Added => b.tags.added.cmp(&a.tags.added),
                _ => camelot(&a.key).cmp(&camelot(&b.key)),
            };
            if back { o.reverse() } else { o }
        }),
    }
    this.crate_.rows = Arc::new(rows);
    controller(this, cx);
    this.crate_.cursor = this.crate_.cursor.min(this.crate_.rows.len().saturating_sub(1));

    main(this, snap, &text, k, cx).into_any_element()
}

/// A controller's browse moves the cursor (or the tree's mark), its LOAD loads the row under
/// it (onto any deck, playing or not, as rekordbox); twice quickly, Instant Doubles.
fn controller(this: &mut WetOwl, cx: &mut Context<WetOwl>) {
    let actions = lock(&this.desk).take_crate_actions();
    for a in actions {
        match a {
            wo_control::Action::BrowseSwitch => {
                if this.crate_.tree_on {
                    this.crate_.tree_on = false;
                } else {
                    this.tree_browse(-1, 0, cx);
                }
            }
            wo_control::Action::Zoom(dir) => this.booth.zoom = (this.booth.zoom * if dir > 0 { 1.25 } else { 0.8 }).clamp(40.0, 320.0),
            wo_control::Action::Browse(dx, dy) => {
                let dy = this.tree_browse(dx, dy, cx);
                if dy != 0 {
                    this.crate_step(dy as i64, cx);
                }
            }
            wo_control::Action::Load(d) => {
                let now = Instant::now();
                let twice = this.crate_.load_pressed[d].is_some_and(|t| now.duration_since(t).as_secs_f32() < 0.4);
                this.crate_.load_pressed[d] = (!twice).then_some(now);
                let mut dk = lock(&this.desk);
                if twice {
                    dk.instant_double(d);
                } else if let Some(row) = this.crate_.rows.get(this.crate_.cursor)
                    && row.record.playable()
                {
                    dk.load_by_hand(d, row.record.clone());
                }
            }
            _ => {}
        }
    }
}

// ---- the tree ----

/// A shelf of the crate in the window's sidebar (Perform): its symbol, name and count; the
/// shelf open is marked in the accent (the room keeps the sidebar's one selection); a
/// controller's browse marks its row with a ring.
fn shelf_item(id: impl Into<gpui::ElementId>, sym: &'static str, name: String, n: String, on: bool, marked: bool, indent: f32) -> Stateful<Div> {
    shelf_item_art(id, sym, None, name, n, on, marked, indent)
}

#[allow(clippy::too_many_arguments)]
fn shelf_item_art(id: impl Into<gpui::ElementId>, sym: &'static str, art: Option<std::path::PathBuf>, name: String, n: String, on: bool, marked: bool, indent: f32) -> Stateful<Div> {
    let p = pal();
    let icon = match art {
        Some(path) => gpui::img(path).size(px(18.)).rounded(px(4.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
        None => symbol(sym, if indent > 0. { 13. } else { 15. }, if on { p.accent } else { p.text_dim }),
    };
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(28.))
        .mx(px(10.))
        .pl(px(8. + indent))
        .pr(px(8.))
        .rounded(px(8.))
        .text_size(px(13.))
        .cursor_pointer()
        .when(on, |d| d.bg(gpui::rgba(p.hover)))
        .when(!on, |d| d.hover(|s| s.bg(gpui::rgba(p.hover))))
        .when(marked, |d| d.border_1().border_color(gpui::rgb(p.accent)))
        .child(div().flex_none().size(px(16.)).flex().items_center().justify_center().child(icon))
        .child(div().flex_1().min_w_0().truncate().text_color(gpui::rgb(if on { p.accent } else { p.text })).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(name))
        .child(div().flex_none().text_size(px(11.)).text_color(gpui::rgb(p.text_dim)).child(n))
}

/// The crate's shelves for the window's sidebar while performing: the collection (all, fits
/// the master, up next, similar, check by ear), the sticks with their playlists, the house's
/// playlists, the histories; signed out, the sticks or the sign-in. A click opens the shelf
/// in the browser (and shows the decks).
pub fn sidebar_shelves(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> Vec<AnyElement> {
    let d = lock(&this.desk);
    let house = d.house().is_some();
    let lib = d.crate_library();
    let (shelf, total, lists, sticks, signing) = (lib.shelf.clone(), lib.total, lib.playlists.iter().filter(|p| p.items > 0 && p.kind.as_deref() != Some("station")).cloned().collect::<Vec<_>>(), lib.sticks.clone(), lib.signing_in);
    let error = lib.error.clone();
    let queued = d.queue().len();
    let days = d.history_days().to_vec();
    drop(d);
    let mark = this.crate_.tree_on.then(|| this.crate_.tree_rows.get(this.crate_.tree_at).map(|r| r.0)).flatten();
    let deck_room = this.booth.room == crate::booth::Room::Performance;
    // only marked while the decks (and their browser) show
    let on = |b: bool| b && deck_room;
    // the sticks' rows (each stick, then its playlists) and the histories
    let mut usb: Vec<(i64, Shelf, String, usize, bool)> = vec![];
    for (i, s) in sticks.iter().enumerate() {
        let base = -1000 - 100_000 * i as i64;
        usb.push((base, Shelf::Usb { root: s.root.clone(), stick: s.name.clone(), playlist: None }, s.name.clone(), s.records, false));
        for (j, (id, name, n)) in s.playlists.iter().enumerate() {
            usb.push((base - 1 - j as i64, Shelf::Usb { root: s.root.clone(), stick: s.name.clone(), playlist: Some((*id, name.clone())) }, name.clone(), *n, true));
        }
    }
    let hist: Vec<(i64, Shelf, String, usize, bool)> = days.iter().enumerate().map(|(i, (day, n))| (-5_000_000 - i as i64, Shelf::History { day: day.clone() }, day.clone(), *n, true)).collect();
    let row = |e: &(i64, Shelf, String, usize, bool), sym: &'static str, cx: &mut Context<WetOwl>| {
        let s = e.1.clone();
        shelf_item(("shelf", e.0 as u64), if e.4 && sym == "drive-removable-media" { "view-queue" } else { sym }, e.2.clone(), e.3.to_string(), on(shelf == e.1), mark == Some(e.0), if e.4 && sym == "drive-removable-media" { 14. } else { 0. })
            .on_click(cx.listener(move |this, _, _, cx| this.open_shelf_clean(s.clone(), cx)))
            .into_any_element()
    };
    let mut out: Vec<AnyElement> = vec![];
    if !house {
        if sticks.is_empty() || this.crate_.usb_sign_in {
            this.crate_.tree_rows.clear();
            this.crate_.tree_on = false;
            out.push(sign_in(this, signing, error, !sticks.is_empty(), ink(), cx).into_any_element());
            return out;
        }
        this.crate_.tree_rows = usb.iter().chain(hist.iter()).map(|e| (e.0, TreeEntry::Open(e.1.clone()))).collect();
        out.push(chrome::sidebar_section("USB", false).into_any_element());
        out.extend(usb.iter().map(|e| row(e, "drive-removable-media", cx)));
        if !hist.is_empty() {
            out.push(chrome::sidebar_section("History", false).into_any_element());
            out.extend(hist.iter().map(|e| row(e, "document-open-recent", cx)));
        }
        out.push(
            div()
                .px(px(18.))
                .pt(px(10.))
                .child(lumen_ui::controls::button("usb-sign-in", Some("user-home"), "Sign in to the house").tooltip(tip("The house's records beside the stick's")).on_click(cx.listener(|this, _, _, cx| {
                    this.crate_.usb_sign_in = true;
                    cx.notify();
                })))
                .into_any_element(),
        );
        return out;
    }
    let mut rows: Vec<(i64, TreeEntry)> = vec![(-1, TreeEntry::Open(Shelf::All)), (-2, TreeEntry::Fits), (-3, TreeEntry::Open(Shelf::Queue)), (-4, TreeEntry::Similar), (-5, TreeEntry::Open(Shelf::Check))];
    rows.extend(usb.iter().map(|e| (e.0, TreeEntry::Open(e.1.clone()))));
    rows.extend(lists.iter().map(|p| (p.id, TreeEntry::Open(Shelf::Playlist { id: p.id, name: p.name.clone() }))));
    rows.extend(hist.iter().map(|e| (e.0, TreeEntry::Open(e.1.clone()))));
    this.crate_.tree_rows = rows;
    let fixed = |id: i64, sym: &'static str, name: &str, n: String, lit: bool, cx: &mut Context<WetOwl>, go: Box<dyn Fn(&mut WetOwl, &mut Context<WetOwl>)>| {
        shelf_item(("shelf", id as u64), sym, name.to_string(), n, on(lit), mark == Some(id), 0.).on_click(cx.listener(move |this, _, _, cx| go(this, cx))).into_any_element()
    };
    out.push(chrome::sidebar_section("Crate", false).into_any_element());
    out.push(fixed(-1, "library-music", "All Records", if shelf == Shelf::All && total > 0 { thousands(total) } else { String::new() }, shelf == Shelf::All, cx, Box::new(|this, cx| this.open_shelf_clean(Shelf::All, cx))));
    out.push(fixed(-2, "object-select", "Fits the Master", String::new(), matches!(shelf, Shelf::Fits { .. }), cx, Box::new(|this, cx| this.open_fits(cx))));
    out.push(fixed(-3, "view-queue", "Up Next", if queued > 0 { queued.to_string() } else { String::new() }, shelf == Shelf::Queue, cx, Box::new(|this, cx| this.open_shelf_clean(Shelf::Queue, cx))));
    out.push(fixed(-4, "radio", "Similar", String::new(), matches!(shelf, Shelf::Similar { .. }), cx, Box::new(|this, cx| this.open_similar(this.crate_.similar_fresh, cx))));
    out.push(fixed(-5, "audio-headphones", "Check by Ear", String::new(), shelf == Shelf::Check, cx, Box::new(|this, cx| this.open_shelf_clean(Shelf::Check, cx))));
    if !usb.is_empty() {
        out.push(chrome::sidebar_section("USB", false).into_any_element());
        out.extend(usb.iter().map(|e| row(e, "drive-removable-media", cx)));
    }
    if !lists.is_empty() {
        out.push(chrome::sidebar_section("Playlists", false).into_any_element());
    }
    let arts: Vec<Option<std::path::PathBuf>> = {
        let d = lock(&this.desk);
        lists.iter().map(|p| p.cover_small().and_then(|u| this.covers.url(&d, &u))).collect()
    };
    for (p, art) in lists.iter().zip(arts) {
        let s = Shelf::Playlist { id: p.id, name: p.name.clone() };
        let sym = if p.pinned.unwrap_or(false) { "starred" } else { "view-queue" };
        out.push(
            shelf_item_art(("shelf", p.id as u64), sym, art, p.name.clone(), p.items.to_string(), on(matches!(&shelf, Shelf::Playlist { id, .. } if *id == p.id)), mark == Some(p.id), 0.)
                .on_click(cx.listener(move |this, _, _, cx| this.open_shelf_clean(s.clone(), cx)))
                .into_any_element(),
        );
    }
    if !hist.is_empty() {
        out.push(chrome::sidebar_section("History", false).into_any_element());
        out.extend(hist.iter().map(|e| row(e, "document-open-recent", cx)));
    }
    out
}

/// The shelves as a menu (the browser's title, while the sidebar is hidden).
fn shelf_menu(this: &mut WetOwl, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<WetOwl>) {
    let d = lock(&this.desk);
    let lib = d.crate_library();
    let lists: Vec<_> = lib.playlists.iter().filter(|p| p.items > 0 && p.kind.as_deref() != Some("station")).map(|p| (p.id, p.name.clone())).collect();
    let shelf = lib.shelf.clone();
    drop(d);
    let mut items = vec![
        Item::new("All Records", CrateDo(Op::Shelf(ShelfPick::All))).checked(shelf == Shelf::All),
        Item::new("Fits the Master", CrateDo(Op::Shelf(ShelfPick::Fits))).checked(matches!(shelf, Shelf::Fits { .. })),
        Item::new("Up Next", CrateDo(Op::Shelf(ShelfPick::Queue))).checked(shelf == Shelf::Queue),
        Item::new("Similar", CrateDo(Op::Shelf(ShelfPick::Similar))).checked(matches!(shelf, Shelf::Similar { .. })),
        Item::new("Check by Ear", CrateDo(Op::Shelf(ShelfPick::Check))).checked(shelf == Shelf::Check),
    ];
    if !lists.is_empty() {
        items.push(Item::Separator);
    }
    for (id, name) in lists.into_iter().take(40) {
        items.push(Item::new(name, CrateDo(Op::Shelf(ShelfPick::Playlist(id)))).checked(matches!(&shelf, Shelf::Playlist { id: i, .. } if *i == id)));
    }
    menu::open(window, at, items, cx);
}

/// Signing in to the house: its address, a name, a password, or the WetOwl app's own sign-in
/// where this computer has one.
fn sign_in(this: &mut WetOwl, busy: bool, error: Option<String>, sticks: bool, k: Ink, cx: &mut Context<WetOwl>) -> Div {
    let l = k.l;
    let field = |e: &Entity<TextInput>, sym: &'static str| {
        div()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .rounded(px(3.))
            .bg(c(l.well))
            .border_1()
            .border_color(c(l.line))
            .text_size(px(12.))
            .text_color(c(l.text))
            .child(symbol(sym, 12., l.muted))
            .child(div().flex_1().min_w_0().overflow_hidden().child(e.clone()))
    };
    let [a, b, p] = this.crate_.form.clone();
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(12.))
        .child(words("THE HOUSE", 10., l.muted).font_weight(FontWeight::SEMIBOLD))
        .child(words("Sign in for its records", 11.5, l.muted))
        .child(div().h(px(4.)))
        .child(field(&a, "user-home"))
        .child(field(&b, "avatar-default"))
        .child(field(&p, "changes-prevent"))
        .child(button("sign-in", if busy { "Signing in…" } else { "Sign in" }, true, 0x1E8F55, l).h(px(28.)).mt(px(4.)).on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))))
        .children(error.map(|e| div().text_size(px(11.)).text_color(c(0xE5643A)).child(e)))
        .when(this.crate_.app_sign_in, |d| {
            d.child(button("app-sign-in", "Use the app's sign-in", false, LIT, l).h(px(26.)).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).use_app_sign_in();
                cx.notify();
            })))
        })
        .child(div().flex_1())
        .when(sticks, |d| {
            d.child(button("usb-back", "Back to the stick", false, LIT, l).h(px(26.)).on_click(cx.listener(|this, _, _, cx| {
                this.crate_.usb_sign_in = false;
                cx.notify();
            })))
        })
}

// ---- the list side ----

fn main(this: &mut WetOwl, snap: &Snapshot, text: &str, k: Ink, cx: &mut Context<WetOwl>) -> Div {
    let l = k.l;
    let d = lock(&this.desk);
    let lib = d.library();
    let on_usb = matches!(lib.shelf, Shelf::Usb { .. });
    let signed = d.house().is_some();
    let hint = if on_usb {
        "Search the stick"
    } else if signed {
        "Search the house and everywhere else"
    } else {
        "Search these records"
    };
    let shelf = lib.shelf.clone();
    let words_ = match () {
        _ if on_usb || !signed => {
            let name = match &lib.shelf {
                Shelf::Usb { stick, playlist: Some((_, list)), .. } => format!("{stick} · {list}"),
                Shelf::Usb { stick, .. } => format!("{stick} · all records"),
                Shelf::History { day } => format!("HISTORY {day}"),
                _ => "Records on this computer".to_owned(),
            };
            format!("{name} · {}", thousands(this.crate_.rows.len() as i64))
        }
        _ => {
            let name = match &lib.shelf {
                Shelf::All => "All records".to_owned(),
                Shelf::Playlist { name, .. } | Shelf::Smart { name, .. } => name.clone(),
                Shelf::Search(q) => format!("“{q}”"),
                Shelf::Fits { title, .. } => format!("Fits {title}"),
                Shelf::Queue => "The queue".to_owned(),
                Shelf::History { day } => format!("HISTORY {day}"),
                Shelf::Similar { .. } => "Like what is on".to_owned(),
                Shelf::Check => format!("Check by ear · {} done", lib.checked.len()),
                Shelf::Usb { stick, .. } => stick.clone(),
                Shelf::Elsewhere(f) => format!("{} · {}", f.title, place_name(&f.place)),
            };
            format!("{name} · {}", if lib.loading { "…".to_owned() } else { thousands(lib.total) })
        }
    };
    let loading = lib.loading;
    let related = d.related();
    drop(d);
    // the shelf's title (a menu of the shelves while the sidebar is hidden), the master's
    // related tracks, the count; the search is the sidebar's field
    let (title, count) = match words_.rsplit_once(" · ") {
        Some((t, n)) => (t.to_owned(), n.to_owned()),
        None => (words_.clone(), String::new()),
    };
    let menu_on = !this.sidebar_shown();
    let p = pal();
    let title_el = div()
        .id("crate-title")
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .px(px(6.))
        .h(px(26.))
        .rounded(px(7.))
        .when(menu_on, |d| d.cursor_pointer().hover(|s| s.bg(gpui::rgba(p.hover))))
        .child(div().min_w_0().truncate().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(c(l.text)).child(title))
        .when(menu_on, |d| d.child(symbol("go-down", 11., l.muted)))
        .when(!count.is_empty(), |d| d.child(div().flex_none().text_size(px(12.)).text_color(c(l.muted)).child(count)))
        .when(menu_on, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| shelf_menu(this, e.position, window, cx))));
    let clear = (!text.is_empty()).then(|| {
        lumen_ui::controls::button("search-clear", Some("window-close"), "Clear Search").on_click(cx.listener(|this, _, _, cx| {
            this.crate_.input.update(cx, |i, cx| i.set_text("", cx));
            this.crate_.typed_at = Some(Instant::now() - std::time::Duration::from_secs(1));
            cx.notify();
        }))
    });
    let _ = hint;
    let head = div()
        .h(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .child(title_el)
        .child(div().flex_1())
        .children(clear)
        .child(
            button("crate-related", if l.lumen { "Goes with Master" } else { "MASTER" }, related, LIT, l)
                .px(px(10.))
                .h(px(24.))
                .tooltip(tip("Only the tracks that go with the master deck's: its key or the wheel's next, its tempo within 6 %  (SHIFT + LOAD 1)"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).set_related(!related);
                    cx.notify();
                })),
        );
    let strip_on = (matches!(shelf, Shelf::Playlist { .. } | Shelf::Similar { .. } | Shelf::Check | Shelf::Search(_) | Shelf::Elsewhere(_)) && lock(&this.desk).house().is_some()) || matches!(shelf, Shelf::Usb { playlist: Some(_), .. });
    let strip = strip_on.then(|| strip(this, snap, &shelf, k, cx));
    let elsewhere = match &shelf {
        Shelf::Search(_) => this.crate_.found_tab > 0,
        Shelf::Elsewhere(_) => true,
        _ => false,
    };
    let body: AnyElement = if elsewhere {
        let lists = matches!(shelf, Shelf::Search(_)) && this.crate_.found_tab == 2;
        found_list(this, snap, lists, k, cx)
    } else {
        rows(this, snap, text, loading, k, cx)
    };
    div().flex_1().min_w_0().h_full().flex().flex_col().child(head).children(strip).child(body)
}

/// The strip for the shelf open: a playlist played, mixed or queued whole; the similar ones
/// this person's, a mix, or new to them; a search's tabs; a list from elsewhere got or taken;
/// the record on a deck checked by ear.
fn strip(this: &mut WetOwl, snap: &Snapshot, shelf: &Shelf, k: Ink, cx: &mut Context<WetOwl>) -> Div {
    let l = k.l;
    let bar = div().h(px(26.)).flex_none().flex().items_center().gap(px(6.)).px(px(10.)).pb(px(4.));
    let faint = |s: String| div().flex_1().min_w_0().truncate().ml(px(6.)).text_size(px(11.)).text_color(c(l.muted)).child(s);
    match shelf {
        Shelf::Playlist { name, .. } | Shelf::Usb { playlist: Some((_, name)), .. } => {
            let (n1, n2) = (name.clone(), name.clone());
            bar.child(button("play-list", "PLAY", false, LIT, l).w(px(64.)).h(px(22.)).tooltip(tip(format!("{name} from its first record, in order: each whole, a short fade between"))).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).play_shelf(None);
                this.toast(format!("Playing {n1}"));
                cx.notify();
            })))
            .child(button("mix-it", "MIX IT", false, LIT, l).w(px(72.)).h(px(22.)).tooltip(tip(format!("The Auto DJ mixes {name} from now, in its order"))).on_click(cx.listener(move |this, _, _, cx| {
                lock(&this.desk).mix_shelf();
                this.toast(format!("Mixing {n2}"));
                cx.notify();
            })))
            .child(button("queue-all", "QUEUE ALL", false, LIT, l).w(px(84.)).h(px(22.)).tooltip(tip("Its records at the end of the queue")).on_click(cx.listener(|this, _, _, cx| {
                let n = lock(&this.desk).queue_shelf();
                this.toast(format!("{n} queued"));
                cx.notify();
            })))
        }
        Shelf::Similar { fresh, seeds, .. } => {
            let fresh = *fresh;
            let w = if seeds.is_empty() { "Nothing on the decks or in the queue yet" } else { "Like the records on the decks and the next in the queue · a right click: not for me" };
            bar.children([(0u8, "MINE"), (50, "MIX"), (100, "NEW")].map(|(f, w)| {
                button(SharedString::from(format!("fresh-{f}")), w, fresh == f, LIT, l).w(px(56.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| this.open_similar(f, cx)))
            }))
            .child(button("similar-again", "↻", false, LIT, l).w(px(26.)).h(px(22.)).tooltip(tip("Ask again, for what is on now")).on_click(cx.listener(move |this, _, _, cx| this.open_similar(fresh, cx))))
            .child(faint(w.to_owned()))
        }
        Shelf::Search(_) => {
            let d = lock(&this.desk);
            let lib = d.library();
            let songs = lib.found.iter().filter(|f| f.place != "library" && f.plays()).count();
            let lists = lib.found.iter().filter(|f| f.is_list()).count();
            let wait = |n: usize| if lib.found_loading { "…".to_owned() } else { n.to_string() };
            let tabs = [format!("IN THE HOUSE {}", if lib.loading { "…".to_owned() } else { lib.total.to_string() }), format!("ELSEWHERE {}", wait(songs)), format!("LISTS {}", wait(lists))];
            drop(d);
            let w = match this.crate_.found_tab {
                0 => "The house's records · Elsewhere: songs from YouTube Music, SoundCloud, Bandcamp… got onto the house",
                1 => "Get one and it is fetched · double-click: onto a free deck once it is here",
                _ => "Public playlists and records · open one for its songs, or take it whole as a playlist of yours",
            };
            let tab = this.crate_.found_tab;
            bar.children(tabs.into_iter().enumerate().map(|(i, t)| {
                button(("found-tab", i), t, tab == i, LIT, l).px(px(10.)).h(px(22.)).on_click(cx.listener(move |this, _, _, cx| {
                    this.crate_.found_tab = i;
                    cx.notify();
                }))
            }))
            .child(faint(w.to_owned()))
        }
        Shelf::Elsewhere(f) => {
            let f2 = f.clone();
            bar.child(button("found-back", "‹", false, LIT, l).w(px(26.)).h(px(22.)).tooltip(tip("Back to the search")).on_click(cx.listener(|this, _, _, cx| {
                let q = this.crate_.searched.clone();
                this.crate_.found_tab = 2;
                lock(&this.desk).open_shelf(Shelf::Search(q));
                cx.notify();
            })))
            .child(button("found-get-all", "GET ALL", false, LIT, l).w(px(70.)).h(px(22.)).tooltip(tip("Every song on it not here yet: the house takes them and they are fetched")).on_click(cx.listener(|this, _, _, cx| {
                lock(&this.desk).get_all_found();
                cx.notify();
            })))
            .when(f.place != "library", |b| {
                b.child(button("found-take", "TAKE IT AS A PLAYLIST", false, LIT, l).px(px(10.)).h(px(22.)).tooltip(tip("A playlist of yours that mirrors it: the house lists it and fetches its songs")).on_click(cx.listener(move |this, _, _, cx| {
                    lock(&this.desk).take_found_list(&f2);
                    cx.notify();
                })))
            })
            .child(faint(format!("{} · {}", f.subtitle, place_name(&f.place))))
        }
        Shelf::Check => {
            let d = lock(&this.desk);
            let lib = d.library();
            let ids: Vec<i64> = lib.rows.iter().map(|r| r.id).collect();
            let on = (0..2).find(|&k| ids.contains(&snap.decks[k].record.id) && !lib.checked.contains_key(&snap.decks[k].record.id) && snap.decks[k].record.id > 0);
            drop(d);
            match on {
                Some(dk) => {
                    let v = &snap.decks[dk];
                    let pad = |n: usize| match v.pads[n - 1] {
                        Some(p) => format!("{n} {} {}:{:02}", if p.auto.is_some() { "booth" } else { "yours" }, (p.at / 60.0) as i64, (p.at % 60.0) as i64),
                        None => format!("{n} —"),
                    };
                    bar.child(words(format!("Deck {} · pads {} · {}", dk + 1, pad(1), pad(4)), 11., l.text).font_family(MONO).mr(px(6.))).children(wo_deskcore::GRID_VERDICTS.iter().map(|(g, w, t)| {
                        let g = *g;
                        button(SharedString::from(format!("verdict-{g}")), *w, false, LIT, l).px(px(8.)).h(px(22.)).tooltip(tip(*t)).on_click(cx.listener(move |this, _, _, cx| {
                            lock(&this.desk).check(dk, g);
                            this.toast(format!("Checked: {}", wo_deskcore::verdict_word(Some(g))));
                            cx.notify();
                        }))
                    }))
                }
                None => bar.child(faint("Load one. Put pad 1 where it is on and pad 4 where you would leave it, then say what its grid is like".to_owned())),
            }
        }
        _ => bar,
    }
}

/// The column heads (a click sorts by it, again the other way round) and the rows.
fn rows(this: &mut WetOwl, snap: &Snapshot, text: &str, loading: bool, k: Ink, cx: &mut Context<WetOwl>) -> AnyElement {
    let l = k.l;
    let cols = columns_for(LIST_W.get());
    let sort = this.crate_.sort;
    let heads = div()
        .h(px(20.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(8.))
        .bg(c(k.head))
        .border_b_1()
        .border_color(c(l.line))
        .relative()
        .child(canvas(|b, _, _| b.size.width, |_, w, window, _| {
            let w = f32::from(w);
            if (LIST_W.get() - w).abs() > 0.5 {
                LIST_W.set(w);
                window.refresh();
            }
        }).absolute().inset_0())
        .children(cols.iter().enumerate().map(|(i, &(col, w))| {
            let on = col.sort() == Some(sort.0) && col.sort().is_some();
            let arrow = on.then(|| symbol(if sort.1 { "go-up" } else { "go-down" }, 9., l.text));
            div()
                .id(("head", i))
                .w(px(w))
                .flex_none()
                .h_full()
                .flex()
                .items_center()
                .gap(px(4.))
                .when(col.right(), |d| d.justify_end())
                .when(i > 0, |d| d.border_l_1().border_color(c(l.line)).pl(px(4.)))
                .child(div().truncate().text_size(px(11.)).text_color(c(if on { l.text } else { l.muted })).child(col.head()))
                .children(arrow)
                .when_some(col.sort(), |d, s| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.crate_.sort = if this.crate_.sort.0 == s { (s, !this.crate_.sort.1) } else { (s, false) };
                        cx.notify();
                    }))
                })
        }));
    let n = this.crate_.rows.len();
    if n == 0 {
        let why = if loading {
            "…"
        } else if text.is_empty() {
            "Nothing on this shelf"
        } else {
            "Nothing found"
        };
        return div().flex_1().flex().flex_col().child(heads).child(div().flex_1().flex().items_center().justify_center().child(words(why, 12., l.muted))).into_any_element();
    }
    let style = match this.prefs.wave_style {
        WaveStyle::WetOwl => WaveStyle::ThreeBand,
        s => s,
    };
    let decks: [(f64, f64); 2] = [(snap.decks[0].heard, snap.decks[0].length), (snap.decks[1].heard, snap.decks[1].length)];
    let list = uniform_list(
        "crate",
        n,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, _window, cx| {
            let k = ink();
            let l = k.l;
            let cols = columns_for(LIST_W.get());
            let rows = this.crate_.rows.clone();
            if range.end + 30 >= rows.len() {
                lock(&this.desk).more_rows();
            }
            let lists: Vec<(i64, String)> = lock(&this.desk).library().playlists.iter().map(|p| (p.id, p.name.clone())).collect();
            let previewing = lock(&this.desk).previewing();
            range
                .map(|i| {
                    let row = &rows[i];
                    let r = row.record.clone();
                    let cursor = i == this.crate_.cursor;
                    let ink_ = if cursor {
                        0xffffff
                    } else if row.on_deck.is_some() {
                        LOADED
                    } else if !r.playable() {
                        l.muted
                    } else if row.played {
                        PLAYED
                    } else {
                        l.text
                    };
                    let preview = cols.iter().any(|c| c.0 == Col::Preview).then(|| lock(&this.desk).preview(&r)).flatten();
                    let cover = cols.iter().any(|c| c.0 == Col::Art).then(|| this.covers.get(&mut lock(&this.desk), &r)).flatten();
                    let cells = cols.iter().map(|&(col, w)| {
                        let right = col.right();
                        let mk = move || div().w(px(w)).flex_none().h_full().flex().items_center().overflow_hidden().when(right, |d| d.justify_end());
                        let cell = mk();
                        let t = move |s: String| mk().child(div().truncate().child(s));
                        match col {
                            Col::Num => match row.on_deck {
                                Some(d) => cell.child(words((d + 1).to_string(), 11., if cursor { 0xffffff } else { LOADED }).font_weight(FontWeight::SEMIBOLD)),
                                None => cell.child(words((i + 1).to_string(), 10.5, if cursor { 0xffffff } else { l.muted }).font_family(MONO)),
                            },
                            Col::Art => match &cover {
                                Some(p) => cell.child(gpui::img(p.clone()).size(px(16.)).object_fit(gpui::ObjectFit::Cover)),
                                None => cell.child(div().size(px(16.)).bg(c(r.cover_rgb.unwrap_or(l.raised))).flex().items_center().justify_center().text_size(px(7.)).text_color(c(0xffffff)).child(r.initials())),
                            },
                            Col::Preview => {
                                let bins = preview.clone();
                                let rec = r.clone();
                                let desk = this.desk.clone();
                                let on = previewing.filter(|p| p.0 == r.id).map(|p| p.1);
                                let deck_at = row.on_deck.map(|d| decks[d]).filter(|d| d.1 > 0.0).map(|d| (d.0 / d.1).clamp(0.0, 1.0) as f32);
                                cell.child(
                                    canvas(|_, _, _| (), move |b: Bounds<Pixels>, _, window, _| {
                                        let (x, y, w, h) = fx(b);
                                        let pr = R { x, y: y + 2., w, h: h - 4. };
                                        if let Some(bins) = &bins {
                                            wave::columns(window, pr, bins, x, w / bins.len().max(1) as f32, &Columns { style, anchor: Anchor::Up(1.0), gain: 1.45, reflect: 0.0, heard: None });
                                        }
                                        if let Some(at) = on {
                                            let px_ = x + w * at as f32;
                                            rect(window, x, pr.y, px_ - x, pr.h, c_a(LOADED, 0.16));
                                            vline(window, px_, pr.y, pr.y + pr.h, 1.5, c(LOADED));
                                            window.request_animation_frame();
                                        }
                                        if let Some(k) = deck_at {
                                            vline(window, x + w * k, pr.y, pr.y + pr.h, 1.0, c(0xffffff));
                                        }
                                        let rec = rec.clone();
                                        let desk = desk.clone();
                                        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                                            if phase.bubble() && e.button == MouseButton::Left && b.contains(&e.position) {
                                                let at = ((f32::from(e.position.x) - x) / w).clamp(0., 1.) as f64;
                                                let mut d = lock(&desk);
                                                if !d.play_preview(&rec, at) {
                                                    let why = match d.preview_way() {
                                                        wo_deskcore::preview::PreviewWay::NotNow => "A preview needs headphones while a deck plays (Settings → Sound)",
                                                        _ => "This record cannot be previewed",
                                                    };
                                                    SAID.with_borrow_mut(|s| s.push(why.to_owned()));
                                                }
                                                cx.stop_propagation();
                                                window.refresh();
                                            }
                                        });
                                    })
                                    .size_full(),
                                )
                            }
                            Col::Title => t(r.title.clone()),
                            Col::Artist => t(r.artist.clone()),
                            Col::Album => t(r.tags.album.clone()),
                            Col::Genre => t(r.tags.genre.clone()),
                            Col::Bpm => t(if r.bpm > 0.0 { format!("{:.2}", r.bpm) } else { String::new() }),
                            Col::Key => t(r.key.clone()),
                            Col::Time => t(if r.seconds > 0 { format!("{:02}:{:02}", r.seconds / 60, r.seconds % 60) } else { String::new() }),
                            Col::Rating => {
                                let rating = r.tags.rating;
                                let (on_c, off_c) = (if cursor { 0xffffff } else { l.text }, if l.dark { 0x5A5A60 } else { 0xb0b0b8 });
                                cell.child(canvas(|_, _, _| (), move |b, _, window, _| {
                                    let (x, y, _, h) = fx(b);
                                    for s in 0..5 {
                                        star(window, x + 6.0 + s as f32 * 13.0, y + h / 2., 5.0, s < rating, if s < rating { on_c } else { off_c });
                                    }
                                }).size_full())
                            }
                            Col::Added => t(r.tags.added.clone()),
                            Col::Fits => {
                                if row.on_deck.is_some() {
                                    cell
                                } else {
                                    let fit = row.fits as f32 / 100.0;
                                    cell.gap(px(4.))
                                        .child(div().flex_1().h(px(4.)).rounded(px(2.)).bg(c(l.line)).child(div().h_full().w(px((w - 24.) * fit)).rounded(px(2.)).bg(c(if fit > 0.7 { LOADED } else { l.muted }))))
                                        .child(words(row.fits.to_string(), 10., if cursor { 0xffffff } else { l.muted }).font_family(MONO))
                                }
                            }
                        }
                    });
                    let playable = r.playable() && row.on_deck.is_none();
                    let menu_rec = r.clone();
                    let lists = lists.clone();
                    div()
                        .id(("crow", i))
                        .h(px(ROW))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(8.))
                        .text_size(px(11.))
                        .text_color(c(ink_))
                        .when(cursor, |d| d.bg(c(k.selected)))
                        .when(!cursor && i % 2 == 1, |d| d.bg(c(k.shade)))
                        .when(!cursor, |d| d.hover(|s| s.bg(c(mix(k.shade, l.text, 0.06)))))
                        .children(cells)
                        .when(playable, |d| d.on_drag(crate::music::Dragged(r.clone()), |dr: &crate::music::Dragged, _, _, cx| cx.new(|_| dr.clone())))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            this.crate_.cursor = i;
                            if e.click_count() >= 2 {
                                this.crate_load(Some(i), cx);
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            this.crate_.cursor = i;
                            this.crate_.menu_rec = Some(menu_rec.clone());
                            let d = lock(&this.desk);
                            let shelf = d.library().shelf.clone();
                            let checked = d.library().checked.contains_key(&menu_rec.id);
                            let listing = d.snapshot().player.is_some();
                            drop(d);
                            let ok = menu_rec.playable();
                            let mut items = vec![];
                            if shelf == Shelf::Queue {
                                items.push(Item::new("Out of the queue", CrateDo(Op::Unqueue)));
                            } else {
                                items.push(Item::new("Queue it for the Auto DJ", CrateDo(Op::Queue)).enabled(ok));
                            }
                            items.push(Item::new("Play from here, in order", CrateDo(Op::PlayFrom)).enabled(ok));
                            if ok && listing {
                                items.push(Item::new("Play next", CrateDo(Op::PlayNext)));
                                items.push(Item::new("Add to Up Next", CrateDo(Op::UpNext)));
                            }
                            if matches!(shelf, Shelf::Similar { .. }) {
                                items.push(Item::new("Not for me: never offered again", CrateDo(Op::Dismiss)));
                            }
                            if shelf == Shelf::Check && checked {
                                items.push(Item::new("Check it again", CrateDo(Op::Uncheck)));
                            }
                            items.push(Item::Separator);
                            for dk in 0..2 {
                                items.push(Item::new(format!("On deck {}", dk + 1), CrateDo(Op::OnDeck(dk))).enabled(playable));
                            }
                            if !lists.is_empty() && menu_rec.id > 0 {
                                items.push(Item::Separator);
                                for (pid, name) in lists.iter().take(24) {
                                    items.push(Item::new(format!("Add to {name}"), CrateDo(Op::AddTo(*pid))));
                                }
                            }
                            menu::open(window, e.position, items, cx);
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect()
        }),
    )
    .track_scroll(&this.crate_.scroll)
    .flex_1();
    div().flex_1().min_h_0().flex().flex_col().child(heads).child(list).into_any_element()
}

/// A five-pointed star, filled or its outline only.
fn star(window: &mut Window, cx_: f32, cy: f32, r: f32, filled: bool, ink: u32) {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            (cx_ + rr * a.cos(), cy + rr * a.sin())
        })
        .collect();
    if filled {
        for i in 0..10 {
            poly(window, &[(cx_, cy), pts[i], pts[(i + 1) % 10]], c(ink));
        }
    } else {
        let mut ring = pts.clone();
        ring.push(pts[0]);
        paint::line(window, &ring, 0.8, c(ink));
    }
}

/// A search's songs or lists from elsewhere (or an opened list's songs): where each is
/// from, and Get / Open / Take, a song's progress as it is fetched, onto a deck once here.
fn found_list(this: &mut WetOwl, snap: &Snapshot, lists: bool, k: Ink, cx: &mut Context<WetOwl>) -> AnyElement {
    let l = k.l;
    let mut d = lock(&this.desk);
    let lib = d.library();
    let items: Vec<Found> = lib.found.iter().filter(|f| if lists { f.is_list() } else { f.plays() && f.place != "library" }).cloned().collect();
    let notes = lib.found_notes.clone();
    let loading = lib.found_loading;
    let error = lib.error.clone();
    let mut foot: Vec<String> = notes.iter().map(|(w, n)| format!("{}: {n}", place_name(w))).collect();
    if !lists && items.iter().any(|f| f.place == "ytmusic" || f.place == "youtube")
        && let Err(why) = d.fetch_tools()
    {
        foot.push(format!("YouTube songs are fetched by the house's pool, not here. {why}"));
    }
    drop(d);
    let heads = div()
        .h(px(20.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(8.))
        .bg(c(k.head))
        .border_b_1()
        .border_color(c(l.line))
        .text_size(px(11.))
        .text_color(c(l.muted))
        .child(div().w(px(30.)).child("#"))
        .child(div().w(px(50.)).child("Where"))
        .child(div().flex_1().child("Title"))
        .child(div().w(px(220.)).child(if lists { "By" } else { "Artist" }))
        .child(div().w(px(60.)).child(if lists { "Songs" } else { "Time" }))
        .child(div().w(px(220.)));
    if items.is_empty() {
        let why = if loading {
            "Asking everywhere…".to_owned()
        } else if let Some(e) = error {
            e
        } else if lists {
            "No lists found".to_owned()
        } else {
            "Nothing found elsewhere".to_owned()
        };
        return div().flex_1().flex().flex_col().child(heads).child(div().flex_1().flex().items_center().justify_center().child(words(why, 12., l.muted))).into_any_element();
    }
    let free = snap.decks.iter().position(|d| !d.playing);
    let busy: [bool; 2] = [snap.decks[0].playing, snap.decks[1].playing];
    this.crate_.found = Arc::new(items);
    let n = this.crate_.found.len();
    let list = uniform_list(
        ("found", lists as usize),
        n,
        cx.processor(move |this: &mut WetOwl, range: std::ops::Range<usize>, window, cx| {
            let k = ink();
            let l = k.l;
            let items = this.crate_.found.clone();
            range
                .map(|i| {
                    let f = items[i].clone();
                    let view = if lists { None } else { lock(&this.desk).getting(&f) };
                    let title = if lists && f.kind == "album" { format!("{}  · record", f.title) } else { f.title.clone() };
                    let time = if lists { f.tracks.map(|n| n.to_string()).unwrap_or_default() } else { f.duration_ms.map(|ms| format!("{}:{:02}", ms / 60000, ms / 1000 % 60)).unwrap_or_default() };
                    let small = |id: (&'static str, usize), w: &str| button(id, w.to_string(), false, LIT, l).px(px(8.)).h(px(16.));
                    let act: AnyElement = if lists {
                        let (f1, f2) = (f.clone(), f.clone());
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(small(("found-open", i), "OPEN").tooltip(tip("Its songs")).on_click(cx.listener(move |this, _, _, cx| {
                                lock(&this.desk).open_found(&f1);
                                cx.notify();
                            })))
                            .when(f.place != "library", |d| {
                                d.child(small(("found-take", i), if f.known { "TAKEN · AGAIN" } else { "TAKE" }).tooltip(tip("A playlist of yours that mirrors it; its songs fetched by the house")).on_click(cx.listener(move |this, _, _, cx| {
                                    lock(&this.desk).take_found_list(&f2);
                                    cx.notify();
                                })))
                            })
                            .into_any_element()
                    } else if let Some(why) = &f.unavailable {
                        div().truncate().text_color(c(l.muted)).child(why.clone()).into_any_element()
                    } else {
                        match &view {
                            None => {
                                let f1 = f.clone();
                                small(("found-get", i), "GET")
                                    .tooltip(tip("The house takes it, and it is fetched"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        lock(&this.desk).get_found(&f1);
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }
                            Some(v) if v.ready => {
                                let rec = v.record.clone();
                                div()
                                    .id(("found-drag", i))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(words("here", 11., LOADED))
                                    .children((0..2).map(|dk| {
                                        let f1 = f.clone();
                                        button(("found-deck", i * 2 + dk), (dk + 1).to_string(), false, LIT, l).w(px(24.)).h(px(16.)).when(busy[dk], |b| b.opacity(0.4)).tooltip(tip(format!("On deck {}", dk + 1))).on_click(cx.listener(move |this, _, _, cx| {
                                            if !busy[dk] {
                                                lock(&this.desk).load_found(dk, &f1);
                                            }
                                            cx.notify();
                                        }))
                                    }))
                                    .when_some(rec, |d, r| d.on_drag(crate::music::Dragged(r), |dr: &crate::music::Dragged, _, _, cx| cx.new(|_| dr.clone())))
                                    .into_any_element()
                            }
                            Some(v) if v.error.is_some() => {
                                let f1 = f.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(small(("found-again", i), "AGAIN").on_click(cx.listener(move |this, _, _, cx| {
                                        lock(&this.desk).get_found(&f1);
                                        cx.notify();
                                    })))
                                    .child(div().truncate().text_color(c(0xE5643A)).child(v.error.clone().unwrap_or_default()))
                                    .into_any_element()
                            }
                            Some(v) => {
                                window.request_animation_frame();
                                let k_ = v.percent;
                                let phase = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f32()).unwrap_or(0.0) * 0.8).fract();
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .child(div().truncate().text_size(px(10.)).text_color(c(l.muted)).child(v.words.clone()))
                                    .child(div().h(px(3.)).w_full().rounded(px(2.)).bg(c(l.line)).relative().child(match k_ {
                                        Some(p) => div().h_full().w(gpui::relative(p.clamp(0., 1.))).rounded(px(2.)).bg(c(if v.here { LOADED } else { l.text })),
                                        None => div().absolute().h_full().w(px(30.)).left(gpui::relative(phase * 0.85)).rounded(px(2.)).bg(c(l.text)),
                                    }))
                                    .into_any_element()
                            }
                        }
                    };
                    let mf = f.clone();
                    let dbl = f.clone();
                    div()
                        .id(("frow", i))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(8.))
                        .text_size(px(11.5))
                        .text_color(c(if f.unavailable.is_some() { l.muted } else { l.text }))
                        .when(i % 2 == 1, |d| d.bg(c(k.shade)))
                        .hover(|s| s.bg(c(mix(k.shade, l.text, 0.06))))
                        .child(words((i + 1).to_string(), 10.5, l.muted).font_family(MONO).w(px(30.)))
                        .child(div().w(px(50.)).child(place_chip(&f.place)))
                        .child(div().flex_1().min_w_0().truncate().child(title))
                        .child(div().w(px(220.)).truncate().text_color(c(l.muted)).child(f.subtitle.clone()))
                        .child(div().w(px(60.)).font_family(MONO).text_color(c(l.muted)).child(time))
                        .child(div().w(px(220.)).pr(px(8.)).child(act))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            if e.click_count() >= 2 {
                                let mut d = lock(&this.desk);
                                if lists {
                                    d.open_found(&dbl);
                                } else if let Some(k) = free {
                                    d.load_found(k, &dbl);
                                } else {
                                    d.get_found(&dbl);
                                    drop(d);
                                    this.toast("Both decks are playing: it waits in the crate");
                                }
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            this.crate_.menu_found = Some(mf.clone());
                            let mut items = vec![];
                            if mf.plays() && mf.unavailable.is_none() {
                                items.push(Item::new("Get it", CrateDo(Op::Get)));
                                for dk in 0..2 {
                                    items.push(Item::new(format!("On deck {} (once it is here)", dk + 1), CrateDo(Op::FoundOnDeck(dk))).enabled(!busy[dk]));
                                }
                            }
                            if mf.is_list() {
                                items.push(Item::new("Open", CrateDo(Op::Open)));
                                if mf.place != "library" {
                                    items.push(Item::new("Take it as a playlist", CrateDo(Op::Take)));
                                }
                            }
                            if mf.url.as_ref().is_some_and(|u| u.starts_with("http")) {
                                items.push(Item::new("Copy its link", CrateDo(Op::CopyLink)));
                            }
                            if !items.is_empty() {
                                menu::open(window, e.position, items, cx);
                            }
                        }))
                        .into_any_element()
                })
                .collect()
        }),
    )
    .track_scroll(&this.crate_.found_scroll)
    .flex_1();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(heads)
        .child(list)
        .when(!foot.is_empty(), |d| d.child(div().h(px(22.)).px(px(12.)).flex().items_center().truncate().text_size(px(11.)).text_color(c(l.muted)).child(foot.join("   ·   "))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_drop_as_the_browser_narrows() {
        let has = |v: &[(Col, f32)], c: Col| v.iter().any(|x| x.0 == c);
        let wide = columns_for(1700.0);
        for c in [Col::Title, Col::Artist, Col::Album, Col::Genre, Col::Rating, Col::Added, Col::Preview, Col::Fits] {
            assert!(has(&wide, c), "{c:?} at 1700");
        }
        let narrow = columns_for(900.0);
        assert!(has(&narrow, Col::Title) && has(&narrow, Col::Bpm) && has(&narrow, Col::Key));
        assert!(!has(&narrow, Col::Added) && !has(&narrow, Col::Rating));
        for (v, w) in [(&wide, 1700.0), (&narrow, 900.0)] {
            assert!(8.0 + v.iter().map(|c| c.1 + 8.0).sum::<f32>() <= w, "too wide at {w}");
        }
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(thousands(12774), "12,774");
        assert_eq!(thousands(-1000), "-1,000");
    }
}
