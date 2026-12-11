//! The Desk as the system's music player (MPRIS, `org.mpris.MediaPlayer2.wetowl`): Now Playing,
//! media keys and `playerctl` see the record the room hears and drive Listen mode (a list
//! playing in order: play / pause / next / back / seek / shuffle / repeat). In the booth (no
//! list) it only shows the master deck's record; Pause is refused there so a media key can't
//! stop a set, and Play starts the open shelf in order.
//!
//! Its own thread: commands take the Desk's lock briefly (never from frame code), and every
//! half second the state is read and changes are signalled.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::wake::Wake;
use wo_deskcore::{Desk, Repeat};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// What was last read off the Desk.
#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    id: i64,
    title: String,
    artist: String,
    album: String,
    length: f64,
    position: f64,
    playing: bool,
    /// A list plays (Listen mode): the transport is ours.
    list: bool,
    has_next: bool,
    shuffle: bool,
    repeat: Repeat,
    art: Option<String>,
}

fn read(desk: &mut Desk) -> Now {
    let list = desk.player();
    let Some((rec, playing, position, length)) = desk.now_playing() else {
        return Now::default();
    };
    let art = cover_file(desk, &rec);
    Now {
        id: rec.id,
        title: rec.title.clone(),
        artist: rec.artist.clone(),
        album: rec.tags.album.clone(),
        length,
        position,
        playing,
        list: list.is_some(),
        has_next: list.as_ref().is_some_and(|p| p.next.is_some()),
        shuffle: list.as_ref().is_some_and(|p| p.shuffle),
        repeat: list.as_ref().map(|p| p.repeat).unwrap_or_default(),
        art,
    }
}

/// The record's cover as a PNG in the runtime folder (MPRIS wants a URL).
fn cover_file(desk: &mut Desk, rec: &wo_deskcore::Record) -> Option<String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)?;
    let path = dir.join(format!("wetowl-cover-{}.png", rec.id));
    if !path.exists() {
        let c = desk.cover(rec)?;
        let img = image::RgbaImage::from_raw(c.side, c.side, c.rgba.clone())?;
        img.save(&path).ok()?;
    }
    Some(format!("file://{}", path.display()))
}

fn track_path(id: i64) -> ObjectPath<'static> {
    ObjectPath::try_from(format!("/io/wetowl/track/{}{}", if id < 0 { "n" } else { "" }, id.unsigned_abs())).unwrap_or_else(|_| ObjectPath::from_static_str_unchecked("/org/mpris/MediaPlayer2/TrackList/NoTrack"))
}

fn metadata(n: &Now) -> HashMap<String, OwnedValue> {
    let mut m = HashMap::new();
    let mut put = |k: &str, v: Value<'_>| {
        if let Ok(v) = OwnedValue::try_from(v) {
            m.insert(k.to_string(), v);
        }
    };
    if n.id == 0 && n.title.is_empty() {
        put("mpris:trackid", Value::from(ObjectPath::from_static_str_unchecked("/org/mpris/MediaPlayer2/TrackList/NoTrack")));
        return m;
    }
    put("mpris:trackid", Value::from(track_path(n.id)));
    put("mpris:length", Value::from((n.length * 1e6) as i64));
    put("xesam:title", Value::from(n.title.clone()));
    put("xesam:artist", Value::from(vec![n.artist.clone()]));
    if !n.album.is_empty() {
        put("xesam:album", Value::from(n.album.clone()));
    }
    if let Some(a) = &n.art {
        put("mpris:artUrl", Value::from(a.clone()));
    }
    m
}

struct Root {
    ctx: Wake,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        self.ctx.raise();
    }
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> String {
        "WetOwl".into()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "io.wetowl.WetOwl".into()
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

/// A page another launch asked for ("listen", "booth"…), taken by the next frame.
static PAGE_REQUEST: Mutex<Option<String>> = Mutex::new(None);

/// The page a second launch (`wetowl-desk --page listen`, the launcher's Listen action) asked
/// this Desk to show; the frame takes it.
pub fn take_page_request() -> Option<String> {
    PAGE_REQUEST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The Desk's own door, beside MPRIS: a later launch hands its page over and quits, so one
/// Desk (one engine, one sound card) runs.
struct DeskDoor {
    ctx: Wake,
    /// The latest timeline as JSON ("" while nothing plays), see [timeline_json].
    timeline: Arc<Mutex<String>>,
}

#[zbus::interface(name = "io.wetowl.Desk")]
impl DeskDoor {
    /// Show `page` (booth, listen, board, show, kit; empty: as it is) and come to the front.
    fn show_page(&self, page: &str) {
        if !page.is_empty() {
            *PAGE_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(page.to_owned());
        }
        self.ctx.raise();
        self.ctx.repaint();
    }

    /// Which app holds the door: "wetowl" (this one; the egui Desk has no such method).
    fn kind(&self) -> String {
        "wetowl".into()
    }

    /// The record the room hears and where (JSON of [wo_deskcore::Timeline], plus `"v": 1`);
    /// "" while nothing plays. The `Timeline` signal carries the same whenever it changes.
    fn timeline(&self) -> String {
        self.timeline.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The JSON a desktop reads the timeline from.
fn timeline_json(t: &wo_deskcore::Timeline) -> String {
    let mut v = serde_json::to_value(t).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("v".into(), 1.into());
    }
    v.to_string()
}

/// Whether `fresh` says something `old` (as last sent) doesn't: a new record, play or pause,
/// a tempo change, a jump, or a drift from where `old` predicts.
fn timeline_moved(old: Option<&wo_deskcore::Timeline>, fresh: Option<&wo_deskcore::Timeline>) -> bool {
    match (old, fresh) {
        (None, None) => false,
        (Some(o), Some(f)) => {
            if o.facts.track_id != f.facts.track_id || o.facts.title != f.facts.title || o.playing != f.playing || o.moves != f.moves || (o.rate - f.rate).abs() > 1e-3 {
                return true;
            }
            let predicted = o.heard_ms + if o.playing { (f.at_ms - o.at_ms) * o.rate } else { 0.0 };
            (predicted - f.heard_ms).abs() > 25.0
        }
        _ => true,
    }
}

const NAME: &str = "org.mpris.MediaPlayer2.wetowl";
const DOOR: &str = "/io/wetowl/Desk";

/// A Desk already runs: ask it to show `page` and come forward. True when one answered (this
/// launch then quits). The egui Desk (no Kind method) is left alone.
pub fn hand_off(page: &str) -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return false };
    let Ok(bus) = zbus::blocking::fdo::DBusProxy::new(&conn) else { return false };
    let Ok(name) = zbus::names::BusName::try_from(NAME) else { return false };
    if !bus.name_has_owner(name).unwrap_or(false) {
        return false;
    }
    // only to another WetOwl (this app), not to the egui Desk holding the same name
    if conn.call_method(Some(NAME), DOOR, Some("io.wetowl.Desk"), "Kind", &()).is_err() {
        return false;
    }
    conn.call_method(Some(NAME), DOOR, Some("io.wetowl.Desk"), "ShowPage", &(page,)).is_ok()
}

struct Player {
    desk: Arc<Mutex<Desk>>,
    now: Arc<Mutex<Now>>,
    ctx: Wake,
}

impl Player {
    fn with<T>(&self, f: impl FnOnce(&mut Desk) -> T) -> T {
        let mut d = self.desk.lock().unwrap_or_else(|e| e.into_inner());
        let out = f(&mut d);
        drop(d);
        self.ctx.repaint();
        out
    }
    fn now(&self) -> Now {
        self.now.lock().unwrap().clone()
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        // the booth mixing: next = the next record in now (as the toolbar's button)
        self.with(|d| if d.booth_mixing() { d.mix_now() } else { d.list_next() });
    }
    fn previous(&self) {
        self.with(|d| d.list_back());
    }
    fn pause(&self) {
        self.with(|d| d.list_set_playing(false));
    }
    fn play_pause(&self) {
        // the booth mixing: a headset's key never stops the room or loads a list over it
        self.with(|d| if d.player().is_some() { d.list_toggle_play() } else if !d.booth_mixing() { d.play_shelf(None) });
    }
    fn stop(&self) {
        self.with(|d| d.list_set_playing(false));
    }
    fn play(&self) {
        self.with(|d| if d.player().is_some() { d.list_set_playing(true) } else if !d.booth_mixing() { d.play_shelf(None) });
    }
    fn seek(&self, offset: i64) {
        let at = self.now().position + offset as f64 / 1e6;
        self.with(|d| d.list_seek(at));
    }
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        if track == track_path(self.now().id) {
            self.with(|d| d.list_seek(position as f64 / 1e6));
        }
    }
    fn open_uri(&self, _uri: &str) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        let n = self.now();
        if n.title.is_empty() && n.id == 0 {
            "Stopped"
        } else if n.playing {
            "Playing"
        } else {
            "Paused"
        }
        .into()
    }
    #[zbus(property)]
    fn loop_status(&self) -> String {
        match self.now().repeat {
            Repeat::Off => "None",
            Repeat::All => "Playlist",
            Repeat::One => "Track",
        }
        .into()
    }
    #[zbus(property)]
    fn set_loop_status(&self, v: String) {
        let r = match v.as_str() {
            "Playlist" => Repeat::All,
            "Track" => Repeat::One,
            _ => Repeat::Off,
        };
        self.with(|d| d.list_set_repeat(r));
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.now().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, on: bool) {
        self.with(|d| d.list_set_shuffle(on));
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata(&self.now())
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        // fresh: Now Playing's scrubber asks for it
        let p = self.with(|d| d.now_playing().map(|n| n.2).unwrap_or(0.0));
        (p * 1e6) as i64
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        let n = self.now();
        n.list && n.has_next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.now().list
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        // in the booth a media key must not stop the set
        self.now().list
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.now().list
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

/// Starts the service on its own thread; quietly does nothing without a session bus.
pub fn start(desk: Arc<Mutex<Desk>>, ctx: Wake) {
    let _ = std::thread::Builder::new().name("mpris".into()).spawn(move || {
        if let Err(e) = run(desk, ctx) {
            eprintln!("mpris: {e}");
        }
    });
}

fn run(desk: Arc<Mutex<Desk>>, ctx: Wake) -> zbus::Result<()> {
    let now = Arc::new(Mutex::new(Now::default()));
    let timeline = Arc::new(Mutex::new(String::new()));
    let conn = zbus::blocking::connection::Builder::session()?
        .serve_at(DOOR, DeskDoor { ctx: ctx.clone(), timeline: timeline.clone() })?
        .serve_at(PATH, Root { ctx: ctx.clone() })?
        .serve_at(PATH, Player { desk: desk.clone(), now: now.clone(), ctx })?
        .build()?;
    // The name, when free. The egui Desk (still installed while this app grows) may hold
    // it: then media keys go to that one, but the Timeline signal below still reaches
    // Lumen's wallpaper (it listens by interface and path, from any sender).
    if let Err(e) = conn.request_name(NAME) {
        eprintln!("mpris: {NAME} not ours ({e}); the wallpaper's Timeline is still sent");
    }
    let mut sent: Option<wo_deskcore::Timeline> = None;
    let mut sent_at = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let (fresh, line) = {
            let mut d = desk.lock().unwrap_or_else(|e| e.into_inner());
            (read(&mut d), d.timeline())
        };
        // The timeline: on every change, and again every 10 s so a listener that missed one
        // (or started late) catches up.
        if timeline_moved(sent.as_ref(), line.as_ref()) || (line.is_some() && sent_at.elapsed() > Duration::from_secs(10)) {
            let json = line.as_ref().map(timeline_json).unwrap_or_default();
            *timeline.lock().unwrap_or_else(|e| e.into_inner()) = json.clone();
            let _ = conn.emit_signal(None::<()>, DOOR, "io.wetowl.Desk", "Timeline", &(json,));
            sent = line;
            sent_at = std::time::Instant::now();
        }
        let old = std::mem::replace(&mut *now.lock().unwrap(), fresh.clone());
        let mut changed: HashMap<&str, Value<'_>> = HashMap::new();
        let same_track = old.id == fresh.id && old.title == fresh.title && old.art == fresh.art && (old.length - fresh.length).abs() < 0.5;
        if !same_track {
            changed.insert("Metadata", Value::from(metadata(&fresh)));
        }
        if old.playing != fresh.playing || same_track != (old.id == fresh.id) || (old.title.is_empty()) != (fresh.title.is_empty()) {
            let status = if fresh.title.is_empty() && fresh.id == 0 { "Stopped" } else if fresh.playing { "Playing" } else { "Paused" };
            changed.insert("PlaybackStatus", Value::from(status));
        }
        if old.shuffle != fresh.shuffle {
            changed.insert("Shuffle", Value::from(fresh.shuffle));
        }
        if old.repeat != fresh.repeat {
            let l = match fresh.repeat {
                Repeat::Off => "None",
                Repeat::All => "Playlist",
                Repeat::One => "Track",
            };
            changed.insert("LoopStatus", Value::from(l));
        }
        if old.list != fresh.list || old.has_next != fresh.has_next {
            changed.insert("CanGoNext", Value::from(fresh.list && fresh.has_next));
            changed.insert("CanGoPrevious", Value::from(fresh.list));
            changed.insert("CanPause", Value::from(fresh.list));
            changed.insert("CanSeek", Value::from(fresh.list));
        }
        // a jump (a seek, a new record) tells the scrubber
        let expected = old.position + if old.playing { 0.5 } else { 0.0 };
        if same_track && (fresh.position - expected).abs() > 1.5 {
            let _ = conn.emit_signal(None::<()>, PATH, PLAYER, "Seeked", &((fresh.position * 1e6) as i64));
        }
        if !changed.is_empty() {
            let _ = conn.emit_signal(None::<()>, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(PLAYER, changed, Vec::<&str>::new()));
        }
    }
}
