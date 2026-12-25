//! The house: the WetOwl server the Desk plays from. Sign-in (or the WetOwl app's own,
//! on this computer), the library, search, playlists; a record's analysis as a beat grid
//! and the booth's pads; the pads a hand set; the audio, kept in a cache.
//!
//! Blocking calls (ureq): the Desk makes them on its worker threads, never the UI's.
pub mod growing;
pub mod tube;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use wo_booth::{Grid, PadKind};

#[derive(Debug)]
pub enum Error {
    /// The house said no (401: the sign-in is gone).
    Status(u16),
    /// The house could not be reached, or answered nonsense.
    Net(String),
    /// The house said no, and why (its words).
    Said(u16, String),
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Status(401) => write!(f, "the sign-in is no longer good"),
            Error::Status(404) => write!(f, "the house doesn't have that (or it isn't ready)"),
            Error::Status(c) => write!(f, "the house said {c}"),
            Error::Net(e) => write!(f, "can't reach the house: {e}"),
            Error::Said(_, why) => write!(f, "{why}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(c) => Error::Status(c),
            e => Error::Net(e.to_string()),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A record as the house lists it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Track {
    pub id: i64,
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub bpm: Option<f64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// "ready" when its audio is on the house.
    #[serde(default)]
    pub state: String,
    /// Where its cover is (None: it has none), and the cover's colour (`#rrggbb`).
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub cover_color: Option<String>,
    /// How loud the box measured it (EBU R128): the gain to the house's reference (−14
    /// LUFS), its true peak (dBFS) — how far it can be turned up before it clips.
    #[serde(default)]
    pub gain_db: Option<f64>,
    #[serde(default)]
    pub true_peak_db: Option<f64>,
    /// While it is being fetched: what is happening ("downloading", "converting"…) and
    /// how far (0..100 where the house knows).
    #[serde(default)]
    pub progress: Option<Progress>,
    /// What the place it comes from calls it (YouTube's video id).
    #[serde(default)]
    pub provider_id: Option<String>,
    /// Why it failed, in words, when it did.
    #[serde(default)]
    pub fail_reason: Option<String>,
    /// Where its audio comes from ("ytmusic", "soundcloud", "bandcamp"…).
    #[serde(default)]
    pub source: Option<String>,
    /// On a playlist kept on a service as well: that service has not got this one.
    #[serde(default)]
    pub only_here: bool,
}

/// A record's tempo and key, as the house has them on file (/booth/traits).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Traits {
    #[serde(default)]
    pub bpm: Option<f64>,
    /// "8A"; none for a record in no key.
    #[serde(default)]
    pub camelot: Option<String>,
    #[serde(default)]
    pub key_confidence: f64,
}

/// A fetch under way, as the house tells it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Progress {
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub percent: Option<f64>,
}

/// Something found by a search, wherever it lives (GET /search/everything): a song, a
/// record, a playlist… `place` is where (`library` here, or `ytmusic`, `youtube`,
/// `spotify`, `soundcloud`, `bandcamp`), `id` what that place calls it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Found {
    pub kind: String,
    pub place: String,
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// The house's own record for it, where it has one.
    #[serde(default, skip_serializing)]
    pub track: Option<Track>,
    /// The house knows it already (it may still be fetching).
    #[serde(default)]
    pub known: bool,
    /// It is in this person's own library (none: an older house, which does not say).
    #[serde(default, skip_serializing)]
    pub mine: Option<bool>,
    /// Songs, for a record or a list.
    #[serde(default)]
    pub tracks: Option<i64>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Can't be had (a Bandcamp song only streamed once bought): why.
    #[serde(default)]
    pub unavailable: Option<String>,
}

impl Found {
    /// A song (or a video kept as its sound): something that plays.
    pub fn plays(&self) -> bool {
        self.kind == "song" || self.kind == "video"
    }

    /// A list of songs: a record or a playlist.
    pub fn is_list(&self) -> bool {
        self.kind == "album" || self.kind == "playlist"
    }

    /// One key for it, whatever it is.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.place, self.kind, self.id)
    }
}

/// What is on a record or a list somebody found (GET /search/album).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FoundList {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub tracks: Vec<Found>,
}

/// A job the house hands to a computer that fetches (POST /internal/jobs/claim).
#[derive(Clone, Debug, PartialEq)]
pub struct IngestJob {
    pub id: i64,
    pub track_id: i64,
    pub video_id: String,
}

impl Track {
    pub fn ready(&self) -> bool {
        self.state == "ready"
    }

    pub fn artist(&self) -> String {
        self.artists.join(", ")
    }

    /// The cover's colour as 0xRRGGBB.
    pub fn cover_rgb(&self) -> Option<u32> {
        let c = self.cover_color.as_deref()?.trim().trim_start_matches('#');
        (c.len() == 6).then(|| u32::from_str_radix(c, 16).ok()).flatten()
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Page {
    pub items: Vec<Track>,
    pub total: i64,
    pub offset: i64,
}

/// An artist's page, as /library/artists/detail gives it.
#[derive(Clone, Debug, Deserialize)]
pub struct ArtistDetail {
    pub artist: ArtistAbout,
    #[serde(default)]
    pub albums: Vec<TheirRecord>,
    #[serde(default)]
    pub yours: ArtistYours,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ArtistAbout {
    pub name: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub fans: Option<i64>,
    /// Why the world's list could not be read (nothing found is not this).
    #[serde(default)]
    pub unavailable: Option<String>,
}

/// One of an artist's records as the world lists them.
#[derive(Clone, Debug, Deserialize)]
pub struct TheirRecord {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    /// album, ep, single, compile.
    #[serde(default)]
    pub record_type: Option<String>,
    #[serde(default)]
    pub tracks: Option<i64>,
    /// How many of its songs are here.
    #[serde(default)]
    pub have: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ArtistYours {
    #[serde(default)]
    pub plays: i64,
    #[serde(default)]
    pub last_played: Option<String>,
    #[serde(default)]
    pub top: Vec<PlayedOften>,
    #[serde(default)]
    pub house: Vec<OtherListener>,
    #[serde(default)]
    pub with: Vec<Beside>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlayedOften {
    pub plays: i64,
    pub track: Track,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OtherListener {
    pub id: i64,
    pub name: String,
    pub plays: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Beside {
    pub name: String,
    pub songs: i64,
}

/// A service a profile can be linked from (Deezer, SoundCloud, Bandcamp, YouTube Music).
#[derive(Clone, Debug, Deserialize)]
pub struct Service {
    pub provider: String,
    pub label: String,
    #[serde(default)]
    pub hint: String,
    /// "name" (a profile's name or link), "code" or "paste" (a sign-in: the phone app).
    #[serde(default)]
    pub sign_in: String,
    #[serde(default)]
    pub linked: Option<ServiceAccount>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ServiceAccount {
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

/// A playlist on a linked service, and its mirror here if it has one.
#[derive(Clone, Debug, Deserialize)]
pub struct RemoteList {
    pub remote_id: String,
    pub name: String,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub mirror: Option<Mirror>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Mirror {
    pub playlist_id: i64,
    /// Its songs here (the linked services say items, Spotify tracks).
    #[serde(default, alias = "tracks")]
    pub items: i64,
    /// Spotify's songs not found yet.
    #[serde(default)]
    pub unmatched: i64,
    #[serde(default)]
    pub last_synced_at: Option<String>,
}

/// Everybody, as /people gives them.
#[derive(Clone, Debug, Deserialize)]
pub struct People {
    pub you: i64,
    pub people: Vec<Someone>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Someone {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub avatar_version: Option<String>,
    #[serde(default)]
    pub songs: i64,
    #[serde(default)]
    pub playlists: i64,
    #[serde(default)]
    pub last_seen: Option<String>,
    #[serde(default)]
    pub last_listened: Option<String>,
    #[serde(default)]
    pub playing: Option<TheirPlaying>,
    #[serde(default)]
    pub jam: Option<TheirJam>,
}

/// What somebody has on: their queue's song, and whether that is now or a while ago.
#[derive(Clone, Debug, Deserialize)]
pub struct TheirPlaying {
    pub track: Track,
    #[serde(default)]
    pub queue: Option<String>,
    #[serde(default)]
    pub now: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TheirJam {
    pub code: String,
    #[serde(default)]
    pub people: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Person {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub songs: i64,
    #[serde(default)]
    pub playlists: i64,
    #[serde(default)]
    pub played: i64,
    #[serde(default)]
    pub jam: Option<TheirJam>,
    #[serde(default)]
    pub recent: Vec<Track>,
}

/// One of somebody's lists, and whether you keep it.
#[derive(Clone, Debug, Deserialize)]
pub struct TheirPlaylist {
    #[serde(flatten)]
    pub list: PlaylistSummary,
    #[serde(default)]
    pub saved: bool,
}

/// A playlist as the house lists them (its records counted, not included).
#[derive(Clone, Debug, Deserialize)]
pub struct PlaylistSummary {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
    /// How many records.
    #[serde(default)]
    pub items: i64,
    #[serde(default)]
    pub pinned: Option<bool>,
    /// The folder it is filed in (this person's).
    #[serde(default)]
    pub folder_id: Option<i64>,
    /// Somebody else's, kept here: whose.
    #[serde(default)]
    pub owner_name: Option<String>,
    /// The order it is shown in (the house's sort name).
    #[serde(default)]
    pub sort: Option<String>,
    /// A picture of its owner's rather than the drawn one.
    #[serde(default)]
    pub custom_cover: Option<bool>,
    /// Its face, drawn by the house from its records or chosen ("/playlists/{id}/cover"),
    /// and the version that changes with it.
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub cover_version: Option<String>,
    /// When this person last opened it, on any of their devices (ISO 8601).
    #[serde(default)]
    pub last_opened_at: Option<String>,
    /// The service it comes from, when it was not made here.
    #[serde(default)]
    pub source: Option<ListSource>,
    /// A copy of a service's list that can be changed from here, and changes there too.
    #[serde(default)]
    pub both_ways: bool,
    /// The list its missing songs are looked for on, when it is not this one.
    #[serde(default)]
    pub missing_on: Option<i64>,
}

/// Where a playlist comes from (`source` on /playlists).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ListSource {
    pub provider: String,
    #[serde(default)]
    pub label: String,
    /// Whose it is over there.
    #[serde(default)]
    pub owner: Option<String>,
    /// The service's own list of what this person likes.
    #[serde(default)]
    pub liked: bool,
    /// Made here, and kept there as well.
    #[serde(default)]
    pub born_here: bool,
    #[serde(default)]
    pub synced_at: Option<String>,
    /// Why it is not in step, when it is not.
    #[serde(default)]
    pub trouble: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// A song that is on a playlist and not here: its name, where it stands, and why.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Missing {
    pub pos: i64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artists: Option<Vec<String>>,
    #[serde(default)]
    pub reason: Option<String>,
}

impl Missing {
    pub fn artist(&self) -> String {
        self.artists.as_deref().unwrap_or_default().join(", ")
    }
}

/// A guess at a missing song (/spotify/playlists/{id}/suggestions).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Guess {
    /// The song on YouTube Music.
    #[serde(alias = "videoId", alias = "provider_id")]
    pub video_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
}

/// A linked service (or one that could be), as /linked/all tells it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct LinkedService {
    pub provider: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub linked: bool,
    #[serde(default)]
    pub name: Option<String>,
    /// Its playlists that are playlists here, and how many of them are in trouble.
    #[serde(default)]
    pub lists_here: i64,
    #[serde(default)]
    pub troubled: i64,
    #[serde(default)]
    pub checked_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// How it is linked: `name`, `browser`, or a sign-in only the phone has.
    #[serde(default)]
    pub sign_in: Option<String>,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub hint: Option<String>,
    /// The house keeps it in step by itself.
    #[serde(default)]
    pub keeps_up: bool,
    #[serde(default)]
    pub needs_relink: bool,
    /// When its sign-in ends (ISO 8601).
    #[serde(default)]
    pub ends_at: Option<String>,
    /// How changing things there goes (only Spotify's, and only linked).
    #[serde(default)]
    pub writing: Option<Writing>,
}

/// Hearts, follows and playlists changed on a service as well.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Writing {
    pub on: bool,
    /// The sign-in allows it.
    pub allowed: bool,
    pub error: Option<String>,
    /// Changes on their way; held until a person says yes; turned down.
    pub waiting: i64,
    pub held: i64,
    pub failed: i64,
    /// Hearts given here before it was on.
    pub hearts_unsent: i64,
    /// (In the preview.) This person's own playlists there, and those open here.
    pub lists: i64,
    pub lists_here: i64,
}

/// One change sent to a service, or on its way.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sent {
    pub id: i64,
    pub kind: String,
    pub state: String,
    pub name: Option<String>,
    pub playlist: Option<String>,
    /// `there`: it was changed on the service.
    pub origin: String,
    pub error: Option<String>,
    pub made_at: Option<String>,
    pub can_undo: bool,
}

/// What keeping a playlist on a service as well would take.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct KeepPlan {
    pub songs: i64,
    pub known: i64,
    pub to_find: i64,
}

/// A playlist on a linked service that is not one here yet: it becomes one when opened.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ListThere {
    pub provider: String,
    pub remote_id: String,
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub mine: bool,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub image: Option<String>,
}

/// Whether a listing of the library has what the linked services add to it: the records
/// saved there, the artists followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Among {
    /// Only what has songs here.
    #[default]
    Here,
    All,
    /// Only what is saved, or followed.
    Theirs,
}

impl Among {
    fn asked(self, only: &'static str) -> &'static str {
        match self {
            Among::Here => "",
            Among::All => "&services=1",
            Among::Theirs => only,
        }
    }
}

/// An artist this person follows, here or on a service.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Follow {
    pub name: String,
    /// Followed on the house (its feed watches them).
    #[serde(default)]
    pub here: bool,
    #[serde(default)]
    pub on: Vec<FollowedOn>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct FollowedOn {
    pub provider: String,
    pub remote_id: String,
    /// A follow of the house's own, not one read from the service.
    #[serde(default)]
    pub here: bool,
}

impl PlaylistSummary {
    /// The small cover's address (versioned: a changed list asks anew).
    pub fn cover_small(&self) -> Option<String> {
        let u = self.cover_url.as_deref()?;
        Some(match &self.cover_version {
            Some(v) => format!("{u}?size=sm&v={v}"),
            None => format!("{u}?size=sm"),
        })
    }

    pub fn cover_large(&self) -> Option<String> {
        let u = self.cover_url.as_deref()?;
        Some(match &self.cover_version {
            Some(v) => format!("{u}?v={v}"),
            None => u.to_owned(),
        })
    }
}

/// A record that goes with others (GET /recommend): where it is (`library`: this person's,
/// `house`: here, not theirs yet), why, the record.
#[derive(Clone, Debug, Deserialize)]
pub struct Pick {
    #[serde(default, rename = "where")]
    pub where_: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub track: Option<Track>,
}

/// A section of the house's picks for this person (GET /recommend/home).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PickSection {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub blurb: String,
    #[serde(default)]
    pub items: Vec<Pick>,
}

/// A list the house made for this person overnight (GET /discover/lists): this week's
/// finds, a daily mix, the radar, ListenBrainz's lists (`lb:…`) and the rest.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct MadeList {
    pub slug: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub blurb: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// Why each song is on it, by its id in words (the lists that say so).
    #[serde(default)]
    why: serde_json::Value,
}

impl MadeList {
    /// Why song `id` is on the list, when the house said.
    pub fn why(&self, id: i64) -> Option<&str> {
        self.why.get(id.to_string())?.as_str().filter(|s| !s.is_empty())
    }
}

/// Where the listening diary stands (GET /scrobbling): ListenBrainz connected, as whom,
/// and how many listens went or wait.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Diary {
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sent: i64,
    #[serde(default)]
    pub owed: i64,
    #[serde(default)]
    pub error: Option<String>,
}

/// The Spotify link (GET /spotify/account): whom, and whether it was made before Spotify
/// was asked what somebody plays there (then only linking again asks).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct SpotifyLink {
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub linked: bool,
    #[serde(default)]
    pub needs_relink: bool,
}

/// An album on the house (GET /library/albums).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DownloadQueue {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub worker: QueueWorker,
    #[serde(default)]
    pub counts: QueueCounts,
    #[serde(default)]
    pub active: Vec<QueueJob>,
    #[serde(default)]
    pub waiting: Vec<QueueJob>,
    #[serde(default)]
    pub failed: Vec<QueueJob>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct QueueWorker {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub online: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct QueueCounts {
    #[serde(default)]
    pub waiting: i64,
    #[serde(default)]
    pub downloading: i64,
    #[serde(default)]
    pub done: i64,
    #[serde(default)]
    pub failed: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct QueueJob {
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub track: Option<Track>,
    #[serde(default)]
    pub batch_label: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// How far along (the house's own shape: a fraction or bytes).
    #[serde(default)]
    pub progress: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Folder {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub count: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SmartList {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub blurb: String,
    #[serde(default)]
    pub count: i64,
}

#[derive(Clone, Debug)]
pub struct Played {
    pub track: Track,
    /// When (as the house writes it: ISO 8601).
    pub at: String,
    pub completed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StatsTotals {
    #[serde(default)]
    pub plays: i64,
    #[serde(default)]
    pub minutes: i64,
    #[serde(default)]
    pub tracks: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StatsSong {
    pub id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub plays: i64,
    #[serde(default)]
    pub rank: i64,
    #[serde(default)]
    pub last_rank: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct StatsName {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub plays: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Stats {
    #[serde(default)]
    pub totals: StatsTotals,
    #[serde(default)]
    pub songs: Vec<StatsSong>,
    #[serde(default)]
    pub artists: Vec<StatsName>,
    #[serde(default)]
    pub albums: Vec<StatsName>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Card {
    pub track: Track,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub list_name: String,
    #[serde(default)]
    pub service: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct AlbumSummary {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub tracks: i64,
    #[serde(default)]
    pub year: Option<i64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The service it is saved on, and how many songs it has there.
    #[serde(default)]
    pub saved_on: Option<String>,
    #[serde(default)]
    pub tracks_there: Option<i64>,
}

/// An artist on the house (GET /library/artists).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ArtistSummary {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tracks: i64,
    #[serde(default)]
    pub albums: i64,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub following: bool,
}

/// A record's words (GET /tracks/{id}/lyrics): timed ("[mm:ss.xx] line"), plain, or none.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Lyrics {
    #[serde(default)]
    pub synced: Option<String>,
    #[serde(default)]
    pub plain: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

/// A list page from the house: its items and how many in all.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Listing<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
    #[serde(default)]
    pub total: Option<i64>,
}

/// A record to check by ear, and what was said of it.
#[derive(Clone, Debug, Deserialize)]
pub struct CueCheck {
    pub track: Track,
    #[serde(default)]
    pub grid: Option<String>,
    #[serde(default)]
    pub checked_at: Option<String>,
}

/// One playlist, its records with it.
#[derive(Clone, Debug, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub items: Vec<Track>,
    /// The station this list is (the machine writes it), when it is one.
    #[serde(default)]
    pub station: Option<StationRef>,
    /// The songs on it that are not here.
    #[serde(default)]
    pub missing: Vec<Missing>,
}

/// Which station a list is (its own id, not the list's).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct StationRef {
    pub id: i64,
}

/// One play of a house record, as POST /listens takes it: how long it was heard, whether
/// it was heard through, when it began (Unix seconds) and what put it on — a word
/// (`playlist`, `album`, `station`, `home`, `booth`, `autodj`, ...), which one of them, and
/// where in it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Listen {
    pub track_id: i64,
    pub ms_played: i64,
    pub completed: bool,
    pub started_at: f64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub position: Option<usize>,
}

/// The house's analysis of a record (GET /tracks/{id}/analysis?structure=1), the parts
/// the booth plays by.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Analysis {
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// How loud each bar is, 0..255 (by the downbeats), the song's shape.
    #[serde(default)]
    pub energy: Vec<i64>,
    /// "cold", "fade" or "".
    #[serde(default)]
    pub ends: String,
    #[serde(default)]
    pub four_bars: Vec<i64>,
    #[serde(default)]
    pub phrases: Vec<i64>,
    #[serde(default)]
    pub hand_cues: Option<HandCues>,
    #[serde(default)]
    pub bpm: Option<f64>,
    /// Beat times, ms.
    #[serde(default)]
    pub beats: Vec<i64>,
    /// Which beat is a bar's first.
    #[serde(default)]
    pub bar_starts_on: Option<usize>,
    #[serde(default)]
    pub camelot: Option<String>,
    #[serde(default)]
    pub key_confidence: Option<f64>,
    #[serde(default)]
    pub drops: Vec<i64>,
    #[serde(default)]
    pub cues: Cues,
    #[serde(default)]
    pub structure: Option<Structure>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Cues {
    pub first_downbeat_ms: Option<i64>,
    pub mix_in_ms: Option<i64>,
    pub mix_out_ms: Option<i64>,
    #[serde(default)]
    pub sound_end_ms: Option<i64>,
}

/// Where a hand said a record leaves and comes in.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct HandCues {
    pub out_ms: Option<i64>,
    pub in_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SectionRow {
    #[serde(default)]
    pub label: String,
    pub start_ms: i64,
    pub end_ms: i64,
    /// Whether a voice / the drums are heard in it (the structure's, where it says).
    #[serde(default)]
    pub vocals: Option<bool>,
    #[serde(default)]
    pub drums: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PlaceRow {
    pub ms: i64,
    #[serde(default)]
    pub why: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Places {
    #[serde(default)]
    pub outs: Vec<PlaceRow>,
    #[serde(default)]
    pub ins: Vec<PlaceRow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Structure {
    #[serde(default)]
    pub drops_ms: Vec<i64>,
    #[serde(default)]
    pub breakdowns_ms: Vec<i64>,
    #[serde(default)]
    pub sections: Vec<SectionRow>,
    #[serde(default)]
    pub cues: Option<Places>,
    #[serde(default)]
    pub bars_ms: Vec<i64>,
    #[serde(default)]
    pub mix_db: Vec<f64>,
    /// The voice stem's loudness a bar, where the record's stems were measured (else the
    /// sections' `vocals` say nothing).
    #[serde(default)]
    pub vocals_db: Option<Vec<Option<f64>>>,
}

/// Both passes' drops in seconds, sorted, the loudness pass's dropped where the structure has one
/// within `near` seconds (the structure places them better).
pub fn all_drops(structure_ms: &[i64], energy_ms: &[i64], near: f64) -> Vec<f64> {
    let mut out: Vec<f64> = structure_ms.iter().map(|&m| m as f64 / 1000.0).collect();
    for &e in energy_ms {
        let e = e as f64 / 1000.0;
        if !out.iter().any(|&d| (d - e).abs() <= near) {
            out.push(e);
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// How much of a record's drummed time has a voice over it, 0..1, by its sections (all of them
/// where none says it has drums); None where the structure says nothing of voices. A techno
/// record with a sung intro or a vocal break is still a record of drums without words.
pub fn voice_over_drums(sections: &[SectionRow]) -> Option<f64> {
    let known: Vec<&SectionRow> = sections.iter().filter(|x| x.vocals.is_some() && x.end_ms > x.start_ms).collect();
    if known.is_empty() {
        return None;
    }
    let drummed: Vec<&SectionRow> = known.iter().copied().filter(|x| x.drums == Some(true)).collect();
    let over = if drummed.is_empty() { known } else { drummed };
    let len = |x: &&SectionRow| (x.end_ms - x.start_ms) as f64;
    let total: f64 = over.iter().map(len).sum();
    (total > 0.0).then(|| over.iter().filter(|x| x.vocals == Some(true)).map(len).sum::<f64>() / total)
}

impl Analysis {
    /// Everything the booth mixes by, in seconds (wo_booth::Timing).
    pub fn timing(&self) -> wo_booth::Timing {
        let s = |ms: i64| ms as f64 / 1000.0;
        let grid = self.grid();
        let mut t = wo_booth::Timing::from_grid(grid, self.duration_ms.map(s).unwrap_or(0.0));
        t.bpm = self.bpm.or(t.bpm);
        t.camelot = self.camelot.clone();
        t.key_confidence = self.key_confidence.unwrap_or(0.0);
        t.ends = self.ends.clone();
        t.first_downbeat = self.cues.first_downbeat_ms.map(s).or(t.first_downbeat);
        t.mix_in = self.cues.mix_in_ms.map(s);
        t.mix_out = self.cues.mix_out_ms.map(s);
        t.sound_end = self.cues.sound_end_ms.map(s);
        if !self.four_bars.is_empty() {
            t.markers = self.four_bars.iter().map(|&m| s(m)).collect();
        }
        t.phrases = self.phrases.iter().map(|&m| s(m)).collect();
        t.energy = self.energy.iter().map(|&e| e.clamp(0, 255) as u8).collect();
        let st = self.structure.clone().unwrap_or_default();
        let drops = if st.drops_ms.is_empty() { &self.drops } else { &st.drops_ms };
        t.drops = drops.iter().map(|&m| s(m)).collect();
        t.show_drops = all_drops(&st.drops_ms, &self.drops, t.bar().unwrap_or(2.0) * 4.0);
        t.sections = st.sections.iter().map(|x| wo_booth::mix::Section { label: x.label.clone(), start: s(x.start_ms), end: s(x.end_ms) }).collect();
        t.voice = if st.vocals_db.is_some() { voice_over_drums(&st.sections) } else { None };
        let places = |v: &[PlaceRow]| v.iter().map(|p| wo_booth::mix::Place { at: s(p.ms), why: p.why.clone() }).collect();
        if let Some(c) = &st.cues {
            t.outs = places(&c.outs);
            t.ins = places(&c.ins);
        }
        t.bars_db = st.bars_ms.iter().zip(&st.mix_db).map(|(&b, &d)| (s(b), d)).collect();
        if let Some(h) = &self.hand_cues {
            t.hand_out = h.out_ms.map(s);
            t.hand_in = h.in_ms.map(s);
        }
        t
    }

    pub fn grid(&self) -> Grid {
        Grid::new(self.beats.iter().map(|&b| b as f64 / 1000.0).collect(), self.bar_starts_on.unwrap_or(0))
    }

    /// The booth's own pads, the v1 booth's way (auto_pads.dart): 1 where to come in, 2
    /// the first drop after that, 3 the first breakdown at least eight bars past the
    /// drop, 4 where to go out — each on a bar's one.
    pub fn auto_pads(&self) -> Vec<(usize, f64, PadKind)> {
        let g = self.grid();
        let Some(spb) = g.spb() else { return vec![] };
        let bar = 4.0 * spb;
        let on_bar = |ms: i64| -> f64 {
            let t = ms as f64 / 1000.0;
            g.next_beat(t - bar / 2.0, 4).unwrap_or(t)
        };
        let first = self.cues.first_downbeat_ms.map(on_bar).unwrap_or(0.0);
        let mix_in = self.cues.mix_in_ms.map(on_bar).unwrap_or(first);
        let drops = self.structure.as_ref().map(|s| s.drops_ms.as_slice()).filter(|d| !d.is_empty()).unwrap_or(&self.drops);
        let drop = drops.iter().map(|&d| on_bar(d)).find(|&d| d >= mix_in);
        let out = self.cues.mix_out_ms.map(on_bar);
        let mut pads = vec![(0, mix_in, PadKind::Intro)];
        if let Some(d) = drop {
            // the intro ending on the drop: one place, the drop's
            if (d - mix_in).abs() < bar / 2.0 {
                pads.clear();
            }
            pads.push((1, d, PadKind::Drop));
            let breaks = self.structure.as_ref().map(|s| s.breakdowns_ms.as_slice()).unwrap_or(&[]);
            if let Some(b) = breaks.iter().map(|&b| on_bar(b)).find(|&b| b >= d + 8.0 * bar && out.is_none_or(|o| b < o)) {
                pads.push((2, b, PadKind::Break));
            }
        }
        if let Some(o) = out.filter(|&o| o > first) {
            pads.push((3, o, PadKind::Out));
        }
        pads
    }
}

/// The pads a hand set (Some(ms)) or cleared (None) on a record, by index 0..8.
pub type HandPads = Vec<(usize, Option<f64>)>;

#[derive(Deserialize)]
struct CuesRow {
    #[serde(default)]
    pads: std::collections::BTreeMap<String, Option<i64>>,
}

/// The Desk's own folders: as `dirs` gives them, except that XDG_CONFIG_HOME, XDG_CACHE_HOME
/// and XDG_DATA_HOME (absolute) win on every system. On Linux `dirs` reads them itself; on a
/// Mac or Windows it would not, and tests and headless runs that point them at a scratch
/// folder would read and write the computer's real ones (a CI runner's session kept by one
/// test, found by the next).
pub mod folders {
    use std::path::PathBuf;

    fn xdg(var: &str) -> Option<PathBuf> {
        std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
    }

    pub fn config() -> Option<PathBuf> {
        xdg("XDG_CONFIG_HOME").or_else(dirs::config_dir)
    }

    pub fn cache() -> Option<PathBuf> {
        xdg("XDG_CACHE_HOME").or_else(dirs::cache_dir)
    }

    pub fn data() -> Option<PathBuf> {
        xdg("XDG_DATA_HOME").or_else(dirs::data_dir)
    }
}

/// Where a sign-in is kept between runs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub server: String,
    pub token: String,
    #[serde(default)]
    pub user: Option<String>,
}

impl Session {
    fn file() -> Option<PathBuf> {
        folders::config().map(|d| d.join("wetowl-desk").join("session.json"))
    }

    /// The Desk's own saved sign-in.
    pub fn saved() -> Option<Session> {
        serde_json::from_str(&std::fs::read_to_string(Self::file()?).ok()?).ok()
    }

    pub fn save(&self) -> Result<()> {
        let file = Self::file().ok_or_else(|| Error::Net("no config folder".into()))?;
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, serde_json::to_string_pretty(self).unwrap())?;
        Ok(())
    }

    pub fn forget() {
        if let Some(f) = Self::file() {
            let _ = std::fs::remove_file(f);
        }
    }

    /// The WetOwl app's sign-in on this computer (its shared_preferences.json), if any.
    pub fn from_wetowl_app() -> Option<Session> {
        if cfg!(target_os = "macos") {
            return Self::from_mac_defaults();
        }
        let prefs = app_folder()?.join("shared_preferences.json");
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(prefs).ok()?).ok()?;
        Some(Session {
            server: v.get("flutter.muse.server")?.as_str()?.trim_end_matches('/').to_owned(),
            token: v.get("flutter.muse.token")?.as_str()?.to_owned(),
            user: None,
        })
    }

    /// On a Mac the app's preferences are the user defaults of its bundle id
    /// (io.wetowl.muse), not a file: `defaults read` gives them.
    fn from_mac_defaults() -> Option<Session> {
        let read = |key: &str| -> Option<String> {
            let out = std::process::Command::new("/usr/bin/defaults").args(["read", "io.wetowl.muse", key]).output().ok()?;
            let v = String::from_utf8(out.stdout).ok()?.trim().to_owned();
            (out.status.success() && !v.is_empty()).then_some(v)
        };
        Some(Session {
            server: read("flutter.muse.server")?.trim_end_matches('/').to_owned(),
            token: read("flutter.muse.token")?,
            user: None,
        })
    }
}

/// The WetOwl app's folder on this computer (its fetched records, its sign-in).
pub fn app_folder() -> Option<PathBuf> {
    let candidates = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("io.wetowl").join("muse"))
    } else if cfg!(target_os = "macos") {
        dirs::home_dir().map(|h| h.join("Library/Application Support/io.wetowl.muse"))
    } else {
        dirs::data_dir().map(|d| d.join("io.wetowl.muse"))
    };
    candidates.filter(|p| p.is_dir())
}

/// A query value, percent-encoded (everything but letters and digits).
fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A signed-in connection to the house.
#[derive(Clone)]
pub struct House {
    pub session: Session,
    agent: ureq::Agent,
}

pub const DEFAULT_SERVER: &str = "https://89-58-49-140.nip.io";

impl House {
    pub fn new(session: Session) -> House {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent("WetOwl Desk")
            .build()
            .into();
        House { session, agent }
    }

    /// Signs in with a name and password; the session is saved for next time.
    pub fn sign_in(server: &str, user: &str, password: &str) -> Result<House> {
        let server = server.trim().trim_end_matches('/').to_owned();
        let agent = House::new(Session { server: server.clone(), token: String::new(), user: None }).agent;
        let device = format!("WetOwl Desk ({})", std::env::consts::OS);
        let mut resp = agent
            .post(format!("{server}/auth/login"))
            .send_form([("user", user), ("password", password), ("device", device.as_str()), ("platform", "desk")])?;
        let v: serde_json::Value = resp.body_mut().read_json()?;
        let token = v.get("token").and_then(|t| t.as_str()).ok_or_else(|| Error::Net("no token in the answer".into()))?;
        let session = Session { server, token: token.to_owned(), user: Some(user.to_owned()) };
        session.save()?;
        Ok(House::new(session))
    }

    fn get(&self, path: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.agent.get(format!("{}{path}", self.session.server)).header("Authorization", &format!("Bearer {}", self.session.token))
    }

    fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        Ok(self.get(path).call()?.body_mut().read_json()?)
    }

    /// The library, `sort` one of added/title/artist/album/duration/tempo; ready records only.
    pub fn tracks(&self, sort: &str, offset: i64, limit: i64) -> Result<Page> {
        self.json(&format!("/library/tracks?sort={sort}&offset={offset}&limit={limit}&ready_only=true"))
    }

    /// Where each letter starts in the whole library ordered by `sort` (title, artist or
    /// album; the others have no letters): (letter or '#', offset, how many).
    pub fn tracks_index(&self, sort: &str) -> Result<Vec<(String, i64, i64)>> {
        #[derive(Deserialize)]
        struct L {
            letter: String,
            offset: i64,
            count: i64,
        }
        #[derive(Deserialize)]
        struct I {
            letters: Vec<L>,
        }
        let i: I = self.json(&format!("/library/tracks/index?sort={sort}&ready_only=true"))?;
        Ok(i.letters.into_iter().map(|l| (l.letter, l.offset, l.count)).collect())
    }

    /// The house's own search (no outside services): ready records first.
    pub fn search(&self, q: &str) -> Result<Vec<Track>> {
        #[derive(Deserialize)]
        struct Found {
            #[serde(default)]
            local: Vec<Track>,
        }
        let mut found: Found = self.json(&format!("/search?q={}&limit=60&remote=false", enc(q)))?;
        found.local.sort_by_key(|t| !t.ready());
        Ok(found.local)
    }

    pub fn playlists(&self) -> Result<Vec<PlaylistSummary>> {
        // (Favourites and the songs liked on a linked service as the one list they are)
        self.json("/playlists?services=1")
    }

    pub fn playlist(&self, id: i64) -> Result<Playlist> {
        self.json(&format!("/playlists/{id}?services=1"))
    }

    /// Playlist `id` as this house alone has it: of the liked songs, those hearted here.
    pub fn playlist_here(&self, id: i64) -> Result<Playlist> {
        self.json(&format!("/playlists/{id}"))
    }

    /// A record's cover, as the file is (a JPEG, a PNG…).
    pub fn cover(&self, id: i64) -> Result<Vec<u8>> {
        let mut r = self.get(&format!("/tracks/{id}/cover?size=lg")).call()?;
        Ok(r.body_mut().with_config().limit(16 << 20).read_to_vec()?)
    }

    /// A picture by its address, as the file is: the house's own ("/…", signed in) or one
    /// elsewhere (a found song's cover).
    pub fn picture(&self, url: &str) -> Result<Vec<u8>> {
        let mut r = if url.starts_with('/') { self.get(url).call()? } else { self.agent.get(url).call()? };
        Ok(r.body_mut().with_config().limit(8 << 20).read_to_vec()?)
    }

    /// A record's small cover (the house's `sm`: rows and sleeves), as the file is.
    pub fn cover_small(&self, id: i64) -> Result<Vec<u8>> {
        let mut r = self.get(&format!("/tracks/{id}/cover?size=sm")).call()?;
        Ok(r.body_mut().with_config().limit(4 << 20).read_to_vec()?)
    }

    /// Tempo and key of the records named, as the house has them on file (/booth/traits),
    /// a thousand at most a call; one not measured is left out.
    pub fn traits(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Traits>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            traits: std::collections::HashMap<String, Traits>,
        }
        let mut out = std::collections::HashMap::new();
        for chunk in ids.chunks(1000) {
            if chunk.is_empty() {
                continue;
            }
            let list: Vec<String> = chunk.iter().map(i64::to_string).collect();
            let all: All = self.json(&format!("/booth/traits?ids={}", list.join(",")))?;
            out.extend(all.traits.into_iter().filter_map(|(k, v)| Some((k.parse().ok()?, v))));
        }
        Ok(out)
    }

    pub fn analysis(&self, id: i64) -> Result<Analysis> {
        self.json(&format!("/tracks/{id}/analysis?structure=1"))
    }

    /// POST `body`; a refusal comes back with the house's own words (its `detail`).
    fn post_said(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        let mut r = self
            .agent
            .post(format!("{}{path}", self.session.server))
            .config()
            .http_status_as_error(false)
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .send_json(body)?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
        if status >= 300 {
            let why = v.get("detail").and_then(|d| d.as_str()).map(str::to_owned).unwrap_or_else(|| format!("the house said {status}"));
            return Err(Error::Said(status, why));
        }
        Ok(v)
    }

    /// The same for a GET.
    fn get_said<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let mut r = self.get(path).config().http_status_as_error(false).build().call()?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
        if status >= 300 {
            let why = v.get("detail").and_then(|d| d.as_str()).map(str::to_owned).unwrap_or_else(|| format!("the house said {status}"));
            return Err(Error::Said(status, why));
        }
        serde_json::from_value(v).map_err(|e| Error::Net(e.to_string()))
    }

    /// Everything a search finds, here and elsewhere, ranked together (GET
    /// /search/everything): `kind` all/song/playlist/…, `place` all or one service. The
    /// rows, and what each service that could not be asked said.
    pub fn everything(&self, q: &str, kind: &str, place: &str) -> Result<(Vec<Found>, Vec<(String, String)>)> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            items: Vec<Found>,
            #[serde(default)]
            notes: std::collections::BTreeMap<String, String>,
        }
        let a: Answer = self.get_said(&format!("/search/everything?q={}&kind={kind}&where={place}&limit=40", enc(q)))?;
        Ok((a.items, a.notes.into_iter().collect()))
    }

    /// The app YouTube is to be asked as, where the house names another than this program was
    /// built with (GET /search/tube).
    pub fn tube_client(&self) -> Result<Option<tube::Client>> {
        let v: serde_json::Value = self.get_said("/search/tube")?;
        Ok(v.get("client").and_then(|c| serde_json::from_value(c.clone()).ok()))
    }

    /// What is on a record or a list found elsewhere (GET /search/album).
    pub fn found_list(&self, f: &Found) -> Result<FoundList> {
        self.get_said(&format!("/search/album?place={}&id={}&kind={}", enc(&f.place), enc(&f.id), enc(&f.kind)))
    }

    /// A song file sent to the house (POST /uploads): its record — new, or the one it has
    /// for the same bytes already. The house analyses it as any other record.
    pub fn upload(&self, path: &std::path::Path) -> Result<Track> {
        let bytes = std::fs::read(path).map_err(|e| Error::Net(format!("{}: {e}", path.display())))?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("song").replace(['"', '\r', '\n'], "_");
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let boundary = format!("wetowl-desk-{nanos:x}-{:x}", bytes.len());
        let mut body = Vec::with_capacity(bytes.len() + 512);
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"audio\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut r = self
            .agent
            .post(format!("{}/uploads", self.session.server))
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send(&body[..])?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
        if status >= 300 {
            let why = v.get("detail").and_then(|d| d.as_str()).map(str::to_owned).unwrap_or_else(|| format!("the house said {status}"));
            return Err(Error::Said(status, why));
        }
        serde_json::from_value(v).map_err(|e| Error::Net(e.to_string()))
    }

    /// One song found elsewhere, taken (POST /search/add): the house's record for it —
    /// ready when it had it, else queued to be fetched.
    pub fn add_found(&self, f: &Found) -> Result<Track> {
        let v = self.post_said(
            "/search/add",
            &serde_json::json!({
                "place": f.place, "id": f.id, "title": f.title, "subtitle": f.subtitle,
                "album": f.album, "duration_ms": f.duration_ms, "url": f.url,
            }),
        )?;
        serde_json::from_value(v).map_err(|e| Error::Net(e.to_string()))
    }

    /// A whole list found elsewhere, mirrored as a playlist of this person's (POST
    /// /search/take): the house lists it and queues its songs on its own.
    pub fn take_list(&self, f: &Found) -> Result<String> {
        let v = self.post_said("/search/take", &serde_json::json!({ "place": f.place, "id": f.id, "kind": f.kind, "title": f.title }))?;
        Ok(v.get("name").and_then(|n| n.as_str()).unwrap_or(&f.title).to_owned())
    }

    /// Not for me, said of a song (never offered again, held against its artist when the
    /// lists are made); `undo` takes it back. Whether it now is.
    pub fn dislike(&self, track: i64, undo: bool) -> Result<bool> {
        let v = self.post_said("/recommend/dislike", &serde_json::json!({ "track_id": track, "undo": undo }))?;
        Ok(v["disliked"].as_bool().unwrap_or(!undo))
    }

    /// The songs said Not For Me, latest first.
    pub fn dislikes(&self) -> Result<Vec<i64>> {
        let v: serde_json::Value = self.json("/recommend/dislikes")?;
        Ok(v["track_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default())
    }

    /// One record as it is now (GET /tracks/{id}): its state and progress.
    pub fn track(&self, id: i64) -> Result<Track> {
        self.json(&format!("/tracks/{id}"))
    }

    /// These to the front of the house's fetching, in this order (POST /downloads/promote).
    pub fn promote(&self, ids: &[i64]) -> Result<()> {
        self.post_said("/downloads/promote", &serde_json::json!({ "track_ids": ids })).map(|_| ())
    }

    /// The job for one song, claimed for this computer to fetch now (none: it is ready,
    /// or another computer has it).
    pub fn claim(&self, track_id: i64) -> Result<Option<IngestJob>> {
        let v = self.post_said("/internal/jobs/claim", &serde_json::json!({ "kind": "ingest", "track_id": track_id }))?;
        let Some(j) = v.get("job").filter(|j| j.is_object()) else { return Ok(None) };
        let p = j.get("payload").cloned().unwrap_or_default();
        Ok(match (j.get("id").and_then(|x| x.as_i64()), p.get("track_id").and_then(|x| x.as_i64()), p.get("video_id").and_then(|x| x.as_str())) {
            (Some(id), Some(track_id), Some(video)) => Some(IngestJob { id, track_id, video_id: video.to_owned() }),
            _ => None,
        })
    }

    pub fn job_progress(&self, job: &IngestJob, stage: &str, percent: Option<f64>, speed: Option<&str>) -> Result<()> {
        self.post_said(&format!("/internal/jobs/{}/progress", job.id), &serde_json::json!({ "track_id": job.track_id, "stage": stage, "percent": percent, "speed": speed })).map(|_| ())
    }

    pub fn job_fail(&self, job: &IngestJob, reason: &str, retryable: bool) -> Result<()> {
        let reason: String = reason.chars().take(500).collect();
        self.post_said(&format!("/internal/jobs/{}/fail", job.id), &serde_json::json!({ "reason": reason, "retryable": retryable, "track_id": job.track_id })).map(|_| ())
    }

    pub fn job_release(&self, job: &IngestJob) -> Result<()> {
        self.post_said(&format!("/internal/jobs/{}/release", job.id), &serde_json::json!({ "track_id": job.track_id })).map(|_| ())
    }

    /// The fetched song handed in (multipart: `meta` JSON, `audio` the file).
    pub fn job_complete(&self, job: &IngestJob, audio: &Path, meta: &serde_json::Value) -> Result<()> {
        let boundary = format!("wetowl-desk-{}-{}", job.id, std::process::id());
        let name = audio.file_name().and_then(|n| n.to_str()).unwrap_or("audio.m4a");
        let mut body: Vec<u8> = vec![];
        write!(body, "--{boundary}\r\nContent-Disposition: form-data; name=\"meta\"\r\n\r\n{meta}\r\n")?;
        write!(body, "--{boundary}\r\nContent-Disposition: form-data; name=\"audio\"; filename=\"{name}\"\r\nContent-Type: audio/mp4\r\n\r\n")?;
        body.extend(std::fs::read(audio)?);
        write!(body, "\r\n--{boundary}--\r\n")?;
        let mut r = self
            .agent
            .post(format!("{}/internal/jobs/{}/complete", self.session.server, job.id))
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send(&body[..])?;
        let status = r.status().as_u16();
        if status >= 300 {
            let v: serde_json::Value = r.body_mut().read_json().unwrap_or_default();
            return Err(Error::Said(status, v.get("detail").and_then(|d| d.as_str()).unwrap_or("the house would not take it").to_owned()));
        }
        Ok(())
    }

    /// Writes down a play (POST /listens): what the house learns what somebody likes from.
    pub fn listen(&self, l: &Listen) -> Result<()> {
        let body = serde_json::to_value(l).map_err(|e| Error::Net(e.to_string()))?;
        self.post_json("/listens", &body).map(|_| ())
    }

    fn post_json(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        let mut r = self
            .agent
            .post(format!("{}{path}", self.session.server))
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .send_json(body)?;
        Ok(r.body_mut().read_json()?)
    }

    /// Keeps a hand's cues on a record (PUT /tracks/{id}/cues): `out_ms` / `in_ms`
    /// (null clears one), `pads` {"1": ms | null | "auto"} — only what the body names
    /// changes.
    pub fn set_cues(&self, id: i64, body: &serde_json::Value) -> Result<()> {
        self.agent
            .put(format!("{}/tracks/{id}/cues", self.session.server))
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .send_json(body)?;
        Ok(())
    }

    // ------------------------------------------------------------- the show's shared sets

    fn authed(&self, b: ureq::RequestBuilder<ureq::typestate::WithBody>) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
        b.header("Authorization", &format!("Bearer {}", self.session.token))
    }

    /// The show's shared sets, every account's, the newest saved first (each: id, name, doc,
    /// rev, owner, mine, updated_by, updated_at).
    pub fn show_snapshots(&self) -> Result<Vec<serde_json::Value>> {
        let v: serde_json::Value = self.json("/booth/show/snapshots")?;
        Ok(v.get("snapshots").and_then(|s| s.as_array()).cloned().unwrap_or_default())
    }

    /// A set shared with everyone: the one kept, as the list has it.
    pub fn share_show_snapshot(&self, name: &str, doc: &serde_json::Value) -> Result<serde_json::Value> {
        self.post_json("/booth/show/snapshots", &serde_json::json!({"name": name, "doc": doc}))
    }

    /// A shared set saved over — if `rev` is still its revision. Stale: Ok(Err(it as kept)).
    pub fn save_show_snapshot(&self, id: i64, doc: &serde_json::Value, rev: i64, name: Option<&str>) -> Result<std::result::Result<serde_json::Value, serde_json::Value>> {
        let mut body = serde_json::json!({"doc": doc, "rev": rev});
        if let Some(n) = name {
            body["name"] = n.into();
        }
        let mut r = self
            .authed(self.agent.put(format!("{}/booth/show/snapshots/{id}", self.session.server)))
            .config()
            .http_status_as_error(false)
            .build()
            .send_json(&body)?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or_default();
        match status {
            200..=299 => Ok(Ok(v)),
            409 => Ok(Err(v.get("detail").cloned().unwrap_or(v))),
            c => Err(Error::Status(c)),
        }
    }

    /// The board (the soundboard) as the house keeps it, and its revision (None: never saved).
    pub fn board(&self) -> Result<(Option<serde_json::Value>, i64)> {
        let v: serde_json::Value = self.json("/booth/board")?;
        let doc = v.get("doc").filter(|d| d.is_object()).cloned();
        Ok((doc, v.get("rev").and_then(|r| r.as_i64()).unwrap_or(0)))
    }

    /// The board saved over the house's — if `rev` is still its revision: Ok(Ok(the new
    /// revision)); stale: Ok(Err((the board as kept, its revision))).
    pub fn put_board(&self, doc: &serde_json::Value, rev: i64) -> Result<std::result::Result<i64, (serde_json::Value, i64)>> {
        let mut r = self
            .authed(self.agent.put(format!("{}/booth/board", self.session.server)))
            .config()
            .http_status_as_error(false)
            .build()
            .send_json(serde_json::json!({"doc": doc, "rev": rev}))?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or_default();
        match status {
            200..=299 => Ok(Ok(v.get("rev").and_then(|r| r.as_i64()).unwrap_or(rev + 1))),
            409 => {
                let d = v.get("detail").cloned().unwrap_or(v);
                Ok(Err((d.get("doc").cloned().unwrap_or_default(), d.get("rev").and_then(|r| r.as_i64()).unwrap_or(0))))
            }
            c => Err(Error::Status(c)),
        }
    }

    /// The sounds a board can play: this account's own, and the house shelf's.
    pub fn samples(&self) -> Result<Vec<SampleRow>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            samples: Vec<SampleRow>,
            #[serde(default)]
            house: Vec<SampleRow>,
        }
        let all: All = self.json("/samples")?;
        Ok(all.samples.into_iter().chain(all.house.into_iter().map(|r| SampleRow { house: true, ..r })).collect())
    }

    /// A sample's sound on this computer: the WetOwl app's copy, else the Desk's cache,
    /// else downloaded into the cache now.
    pub fn sample_audio(&self, id: i64) -> Result<PathBuf> {
        if let Some(local) = sample_here(id) {
            return Ok(local);
        }
        let file = folders::cache().map(|c| c.join("wetowl-desk").join("samples").join(format!("{id}.audio"))).ok_or_else(|| Error::Net("no cache folder".into()))?;
        std::fs::create_dir_all(file.parent().unwrap())?;
        download(self.get(&format!("/samples/{id}/audio")).call()?, &file)?;
        Ok(file)
    }

    /// A set this account shared, taken away from everyone.
    pub fn unshare_show_snapshot(&self, id: i64) -> Result<()> {
        self.agent.delete(format!("{}/booth/show/snapshots/{id}", self.session.server)).header("Authorization", &format!("Bearer {}", self.session.token)).call()?;
        Ok(())
    }

    /// What this person thought of the booth's mixes, newest first (the thumbs, the hands
    /// on the plan): for the planner's taste.
    pub fn feedback_list(&self, limit: u32) -> Result<Vec<wo_booth::taste::FeedbackRow>> {
        #[derive(Deserialize)]
        struct Row {
            #[serde(default)]
            event: String,
            #[serde(default)]
            from_track: Option<i64>,
            #[serde(default)]
            to_track: Option<i64>,
            #[serde(default)]
            kind: Option<String>,
            #[serde(default)]
            rating: Option<f64>,
            #[serde(default)]
            detail: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            feedback: Vec<Row>,
        }
        let all: All = self.json(&format!("/booth/feedback?limit={limit}"))?;
        Ok(all
            .feedback
            .into_iter()
            .map(|r| wo_booth::taste::FeedbackRow {
                event: r.event,
                from_track: r.from_track,
                to_track: r.to_track,
                kind: r.kind,
                rating: r.rating,
                was: r.detail.as_ref().and_then(|d| d.get("was")).and_then(|w| w.as_str()).map(str::to_owned),
            })
            .collect())
    }

    /// What the booth did between two records, or what was thought of it: kept by the
    /// house for the planner to learn from (POST /booth/feedback).
    pub fn feedback(&self, body: &serde_json::Value) -> Result<()> {
        self.post_json("/booth/feedback", body).map(|_| ())
    }

    /// Records that go with `seeds` (GET /recommend): `fresh` 0..1 how much of the answer is
    /// not this person's already (0 theirs, 1 new to them); never one of `exclude`. Only the
    /// ones the house has (a record found elsewhere is not one the Desk can play).
    pub fn recommend(&self, seeds: &[i64], exclude: &[i64], fresh: f64, limit: u32) -> Result<Vec<Pick>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            items: Vec<Pick>,
        }
        let join = |v: &[i64]| v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("%2C");
        let mut path = format!("/recommend?seeds={}&fresh={fresh}&limit={limit}", join(seeds));
        if !exclude.is_empty() {
            path.push_str(&format!("&exclude={}", join(exclude)));
        }
        let all: All = self.json(&path)?;
        Ok(all.items.into_iter().filter(|p| p.track.is_some()).collect())
    }

    /// Not for me: a pick never offered to this person again.
    pub fn dismiss_pick(&self, track_id: i64) -> Result<()> {
        self.post_json("/recommend/dismiss", &serde_json::json!({"track_id": track_id})).map(|_| ())
    }

    /// Records to check by ear (GET /booth/check): the same list each time, spread over the
    /// tempos, each with what was said of it.
    pub fn cue_checks(&self, n: u32) -> Result<Vec<CueCheck>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            items: Vec<CueCheck>,
        }
        Ok(self.json::<All>(&format!("/booth/check?n={n}"))?.items)
    }

    /// One checked: what its grid is like (ok, double, half, off, one, other), and where the
    /// pads were left (pad → ms, and whether the booth placed it).
    pub fn check_cues(&self, id: i64, grid: &str, pads: &[(usize, i64, bool)]) -> Result<()> {
        let pads: serde_json::Map<String, serde_json::Value> = pads.iter().map(|(n, ms, auto)| (n.to_string(), serde_json::json!({"ms": ms, "auto": auto}))).collect();
        self.agent
            .put(format!("{}/booth/check/{id}", self.session.server))
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .send_json(serde_json::json!({"grid": grid, "pads": pads}))?;
        Ok(())
    }

    /// Checked again: what was said of it taken back.
    pub fn uncheck_cues(&self, id: i64) -> Result<()> {
        self.agent.delete(format!("{}/booth/check/{id}", self.session.server)).header("Authorization", &format!("Bearer {}", self.session.token)).call()?;
        Ok(())
    }

    /// The records in the library that would follow `from` best (GET /booth/partners),
    /// coarse, best first; `in_key`: only those in a key that mixes with it.
    pub fn partners(&self, from: i64, exclude: &[i64], limit: u32, in_key: bool) -> Result<Vec<(Track, f64, String)>> {
        #[derive(Deserialize)]
        struct P {
            track: Track,
            #[serde(default)]
            fit: f64,
            #[serde(default)]
            why: String,
        }
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            partners: Vec<P>,
        }
        let ex: Vec<String> = exclude.iter().map(|i| i.to_string()).collect();
        let all: All = self.json(&format!("/booth/partners?from_track={from}&limit={limit}&exclude={}{}", ex.join("%2C"), if in_key { "&in_key=true" } else { "" }))?;
        Ok(all.partners.into_iter().map(|p| (p.track, p.fit, p.why)).collect())
    }

    /// Records added to one of this person's playlists (POST /playlists/{id}/items).
    // ---- the music player's (the Android app's endpoints) ----

    fn send(&self, method: &str, path: &str, body: Option<&serde_json::Value>) -> Result<serde_json::Value> {
        let url = format!("{}{path}", self.session.server);
        let auth = format!("Bearer {}", self.session.token);
        let mut r = match (method, body) {
            ("DELETE", _) => self.agent.delete(url).header("Authorization", &auth).call()?,
            ("PATCH", Some(b)) => self.agent.patch(url).header("Authorization", &auth).send_json(b)?,
            ("PUT", Some(b)) => self.agent.put(url).header("Authorization", &auth).send_json(b)?,
            (_, Some(b)) => self.agent.post(url).header("Authorization", &auth).send_json(b)?,
            (_, None) => self.agent.post(url).header("Authorization", &auth).send_empty()?,
        };
        Ok(r.body_mut().read_json().unwrap_or(serde_json::Value::Null))
    }

    /// This person's favourites: the playlist that holds them and the records' ids.
    pub fn favourites(&self) -> Result<(i64, Vec<i64>)> {
        #[derive(Deserialize)]
        struct F {
            #[serde(default)]
            playlist_id: i64,
            #[serde(default)]
            track_ids: Vec<i64>,
        }
        let f: F = self.json("/favourites?services=1")?;
        Ok((f.playlist_id, f.track_ids))
    }

    /// A heart on a record or off it (None toggles); whether it is a favourite now, and
    /// whether it is still liked on a service that may not be changed from here.
    pub fn set_favourite(&self, id: i64, on: Option<bool>) -> Result<(bool, bool)> {
        let body = match on {
            Some(b) => serde_json::json!({ "favourite": b }),
            None => serde_json::json!({}),
        };
        let v = self.send("POST", &format!("/favourites/{id}"), Some(&body))?;
        let is = |k: &str| v.get(k).and_then(|f| f.as_bool()).unwrap_or(false);
        Ok((is("favourite"), is("liked_there")))
    }

    /// The house's picks for this person, in sections.
    pub fn home(&self) -> Result<Vec<PickSection>> {
        #[derive(Deserialize)]
        struct H {
            #[serde(default)]
            sections: Vec<PickSection>,
        }
        Ok(self.json::<H>("/recommend/home")?.sections)
    }

    /// The lists the house made for this person, in its order.
    pub fn made_lists(&self) -> Result<Vec<MadeList>> {
        #[derive(Deserialize)]
        struct L {
            #[serde(default)]
            items: Vec<MadeList>,
        }
        Ok(self.json::<L>("/discover/lists")?.items)
    }

    /// A made list kept as a playlist of this person's, as it is now: the playlist's id.
    pub fn keep_made(&self, slug: &str) -> Result<i64> {
        let v = self.send("POST", &format!("/discover/lists/{}/keep", enc(slug)), Some(&serde_json::json!({})))?;
        v.get("playlist_id").and_then(|i| i.as_i64()).ok_or_else(|| Error::Net("no playlist came back".into()))
    }

    /// Where the listening diary stands.
    pub fn diary(&self) -> Result<Diary> {
        #[derive(Deserialize)]
        struct S {
            #[serde(default)]
            listenbrainz: Diary,
        }
        Ok(self.json::<S>("/scrobbling")?.listenbrainz)
    }

    /// Connects ListenBrainz with a user token (listenbrainz.org/settings): checked by the
    /// house first. What was played here before goes to it too; the count of those comes back.
    pub fn connect_diary(&self, token: &str) -> Result<(Diary, i64)> {
        let mut r = self
            .agent
            .put(format!("{}/scrobbling/listenbrainz", self.session.server))
            .config()
            .http_status_as_error(false)
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .send_json(serde_json::json!({ "token": token }))?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
        if status >= 300 {
            let why = v.get("detail").and_then(|d| d.as_str()).map(str::to_owned).unwrap_or_else(|| format!("the house said {status}"));
            return Err(Error::Said(status, why));
        }
        let d: Diary = serde_json::from_value(v.get("listenbrainz").cloned().unwrap_or_default()).map_err(|e| Error::Net(e.to_string()))?;
        Ok((d, v.get("history").and_then(|h| h.as_i64()).unwrap_or(0)))
    }

    pub fn disconnect_diary(&self) -> Result<()> {
        self.send("DELETE", "/scrobbling/listenbrainz", None).map(|_| ())
    }

    /// The Spotify link as it stands.
    pub fn spotify(&self) -> Result<SpotifyLink> {
        let v: serde_json::Value = self.json("/spotify/account")?;
        let acc = v.get("account").filter(|a| !a.is_null());
        Ok(SpotifyLink {
            configured: v.get("configured").and_then(|c| c.as_bool()).unwrap_or(false),
            name: acc.and_then(|a| a.get("display_name")).and_then(|n| n.as_str()).map(str::to_owned),
            linked: acc.is_some(),
            needs_relink: acc.and_then(|a| a.get("needs_relink")).and_then(|n| n.as_bool()).unwrap_or(false),
        })
    }

    /// Where to send the browser to link Spotify (again).
    /// Spotify's sign-in page; with `write`, one that also allows changing things there.
    pub fn spotify_authorize(&self, write: bool) -> Result<String> {
        let v: serde_json::Value = self.json(if write { "/spotify/authorize?write=1" } else { "/spotify/authorize" })?;
        v.get("url").and_then(|u| u.as_str()).map(str::to_owned).ok_or_else(|| Error::Net("no link came back".into()))
    }

    /// The albums, `sort` name/artist/added/year; `q` narrows them.
    pub fn albums(&self, q: &str, sort: &str, offset: i64, limit: i64, saved: Among) -> Result<Listing<AlbumSummary>> {
        let q = if q.trim().is_empty() { String::new() } else { format!("&q={}", enc(q.trim())) };
        let saved = saved.asked("&saved=1");
        self.json(&format!("/library/albums?limit={limit}&offset={offset}&sort={sort}{saved}{q}"))
    }

    /// An album's records, in order.
    pub fn album_tracks(&self, album: &str, artist: Option<&str>) -> Result<Vec<Track>> {
        let a = artist.map(|a| format!("&artist={}", enc(a))).unwrap_or_default();
        Ok(self.json::<Listing<Track>>(&format!("/library/albums/tracks?album={}{a}", enc(album)))?.items)
    }

    /// The artists, `sort` name/tracks/added; `q` narrows them.
    pub fn artists(&self, q: &str, sort: &str, offset: i64, limit: i64, following: Among) -> Result<Listing<ArtistSummary>> {
        let q = if q.trim().is_empty() { String::new() } else { format!("&q={}", enc(q.trim())) };
        let following = following.asked("&following=1");
        self.json(&format!("/library/artists?limit={limit}&offset={offset}&sort={sort}{following}{q}"))
    }

    /// An artist's records.
    pub fn artist_tracks(&self, artist: &str) -> Result<Vec<Track>> {
        Ok(self.json::<Listing<Track>>(&format!("/library/artists/tracks?artist={}", enc(artist)))?.items)
    }

    /// An artist beyond the songs kept: how you (and the others here) play them, who they
    /// turn up with, and their records as the world lists them (Deezer), each with how
    /// much of it is here.
    pub fn artist_detail(&self, artist: &str) -> Result<ArtistDetail> {
        self.json(&format!("/library/artists/detail?artist={}", enc(artist)))
    }

    /// What this person played lately, newest first.
    pub fn history(&self) -> Result<Vec<Track>> {
        self.json("/history")
    }

    /// Every play, newest first, with when (the library's /history, up to 500).
    pub fn plays(&self, limit: u32) -> Result<Vec<Played>> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(flatten)]
            track: Track,
            #[serde(default)]
            played_at: String,
            #[serde(default)]
            completed: bool,
        }
        let l: Listing<Raw> = self.json(&format!("/library/history?limit={limit}"))?;
        Ok(l.items.into_iter().map(|r| Played { track: r.track, at: r.played_at, completed: r.completed }).collect())
    }

    /// The house's download queue: what it is fetching, what waits, what failed.
    pub fn download_queue(&self) -> Result<DownloadQueue> {
        self.json("/downloads")
    }

    /// The house's fetching stopped (in-flight ones finish) or started again.
    pub fn download_queue_pause(&self, paused: bool) -> Result<()> {
        self.send("POST", "/downloads/pause", Some(&serde_json::json!({ "paused": paused }))).map(|_| ())
    }

    /// Every failure put back in the queue.
    pub fn download_queue_retry(&self) -> Result<()> {
        self.send("POST", "/downloads/retry-failed", Some(&serde_json::json!({}))).map(|_| ())
    }

    /// A song waiting taken out of the queue.
    pub fn download_queue_cancel(&self, track: i64) -> Result<()> {
        self.send("POST", "/downloads/cancel", Some(&serde_json::json!({ "track_id": track }))).map(|_| ())
    }

    /// A song waiting fetched first.
    pub fn download_queue_promote(&self, track: i64) -> Result<()> {
        self.send("POST", "/downloads/promote", Some(&serde_json::json!({ "track_ids": [track] }))).map(|_| ())
    }

    /// This person's playlist folders, in their order.
    pub fn folders(&self) -> Result<Vec<Folder>> {
        Ok(self.json::<Listing<Folder>>("/playlist-folders")?.items)
    }

    pub fn create_folder(&self, name: &str) -> Result<Folder> {
        serde_json::from_value(self.send("POST", "/playlist-folders", Some(&serde_json::json!({ "name": name })))?).map_err(|e| Error::Net(e.to_string()))
    }

    pub fn rename_folder(&self, id: i64, name: &str) -> Result<()> {
        self.send("PATCH", &format!("/playlist-folders/{id}"), Some(&serde_json::json!({ "name": name }))).map(|_| ())
    }

    /// A folder gone (its playlists back out in the open).
    pub fn delete_folder(&self, id: i64) -> Result<()> {
        self.send("DELETE", &format!("/playlist-folders/{id}"), None).map(|_| ())
    }

    /// Everybody on the house (you among them), what each has on and any jam they host.
    pub fn people(&self) -> Result<People> {
        self.json("/social/people")
    }

    /// One person: what they have, what they played last.
    pub fn person(&self, id: i64) -> Result<Person> {
        self.json(&format!("/social/people/{id}"))
    }

    /// Their lists (Favourites left out), each with whether you keep it.
    pub fn their_playlists(&self, id: i64) -> Result<Vec<TheirPlaylist>> {
        self.json(&format!("/social/people/{id}/playlists"))
    }

    /// What they keep, newest first.
    pub fn their_library(&self, id: i64, offset: i64, limit: i64) -> Result<Page> {
        let v: serde_json::Value = self.json(&format!("/social/people/{id}/library?offset={offset}&limit={limit}"))?;
        let total = v["total"].as_i64().unwrap_or(0);
        let items = serde_json::from_value(v["items"].clone()).map_err(|e| Error::Net(e.to_string()))?;
        Ok(Page { items, total, offset })
    }

    /// A song's tags put right by hand (PATCH /tracks/{id}): the fields given change, the
    /// rest stay. The song as it now is.
    pub fn edit_track(&self, id: i64, fields: &serde_json::Value) -> Result<Track> {
        let v = self.send("PATCH", &format!("/tracks/{id}"), Some(fields))?;
        serde_json::from_value(v).map_err(|e| Error::Net(e.to_string()))
    }

    /// The `items` of an answer.
    fn items<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        let v: serde_json::Value = self.get_said(path)?;
        serde_json::from_value(v["items"].clone()).map_err(|e| Error::Net(e.to_string()))
    }

    /// Every service, linked or not, and how each goes (/linked/all).
    pub fn linked_services(&self) -> Result<Vec<LinkedService>> {
        self.items("/linked/all")
    }

    /// The house asked to look at the linked services now (at most every few minutes; it
    /// says `services_checked` on the live stream when it has).
    pub fn check_services(&self) -> Result<()> {
        self.post_said("/linked/all/check", &serde_json::json!({})).map(|_| ())
    }

    /// The playlists on the linked services that are not playlists here yet.
    pub fn lists_there(&self) -> Result<Vec<ListThere>> {
        self.items("/linked/all/lists")
    }

    /// One of them made a playlist here: which.
    pub fn open_list_there(&self, provider: &str, remote_id: &str) -> Result<i64> {
        let v = self.post_said("/linked/all/open", &serde_json::json!({ "provider": provider, "remote_id": remote_id }))?;
        v["playlist_id"].as_i64().ok_or_else(|| Error::Net("no playlist in the answer".into()))
    }

    /// Everybody this person follows, here or on a service, each once.
    pub fn follows(&self) -> Result<Vec<Follow>> {
        self.items("/linked/all/follows")
    }

    /// An artist followed on the house, by name.
    /// Follow an artist, or stop; the services they are still followed on, which may not be
    /// changed from here.
    pub fn follow(&self, name: &str, on: bool) -> Result<Vec<String>> {
        let v = self.post_said("/linked/all/follow", &serde_json::json!({ "name": name, "following": on }))?;
        let on: Vec<String> = v.get("still_on").and_then(|l| serde_json::from_value(l.clone()).ok()).unwrap_or_default();
        // (a house from before the other services were kept in step says only that it is)
        Ok(match v.get("still_there").and_then(|b| b.as_bool()) {
            Some(true) if on.is_empty() => vec!["Spotify".into()],
            _ => on,
        })
    }

    /// What letting this house change things on Spotify would mean.
    pub fn writing_preview(&self) -> Result<Writing> {
        self.json("/linked/all/writing/preview")
    }

    pub fn set_writing(&self, on: bool) -> Result<()> {
        self.post_said("/linked/all/writing", &serde_json::json!({ "on": on })).map(|_| ())
    }

    /// The many changes held back: sent, or put back here.
    pub fn held_changes(&self, send: bool) -> Result<()> {
        self.post_said("/linked/all/writing/held", &serde_json::json!({ "send": send })).map(|_| ())
    }

    /// The older hearts liked there too.
    pub fn send_hearts(&self) -> Result<()> {
        self.post_said("/linked/all/writing/hearts", &serde_json::json!({})).map(|_| ())
    }

    pub fn sent_changes(&self) -> Result<Vec<Sent>> {
        self.items("/linked/all/writing/log")
    }

    pub fn undo_sent(&self, id: i64) -> Result<()> {
        self.post_said(&format!("/linked/all/writing/log/{id}/undo"), &serde_json::json!({})).map(|_| ())
    }

    pub fn keep_plan(&self, id: i64) -> Result<KeepPlan> {
        self.json(&format!("/linked/all/keep/{id}"))
    }

    /// Playlist `id` kept on Spotify as well, or each its own again.
    pub fn keep_there(&self, id: i64, on: bool) -> Result<()> {
        self.send(if on { "POST" } else { "DELETE" }, &format!("/linked/all/keep/{id}"), on.then(|| serde_json::json!({})).as_ref()).map(|_| ())
    }

    /// What the song missing at `pos` of playlist `id` could be.
    pub fn guesses(&self, id: i64, pos: i64) -> Result<Vec<Guess>> {
        self.items(&format!("/spotify/playlists/{id}/suggestions?pos={pos}"))
    }

    /// The missing song at `pos` is this one: said once, kept for good.
    pub fn resolve_missing(&self, id: i64, pos: i64, video_id: &str) -> Result<()> {
        self.post_said(&format!("/spotify/playlists/{id}/unmatched/{pos}/resolve"), &serde_json::json!({ "video_id": video_id })).map(|_| ())
    }

    /// Spotify unlinked; `keep` leaves its playlists here, as they are.
    pub fn unlink_spotify(&self, keep: bool) -> Result<()> {
        self.send("DELETE", &format!("/spotify/account?lists={}", if keep { "keep" } else { "remove" }), None).map(|_| ())
    }

    /// A service linked by the name on its profile (or the profile's link).
    pub fn link_service(&self, provider: &str, handle: &str) -> Result<()> {
        self.post_said(&format!("/linked/{provider}"), &serde_json::json!({ "handle": handle })).map(|_| ())
    }

    /// Any other service unlinked; `keep` as for Spotify.
    pub fn unlink_service(&self, provider: &str, keep: bool) -> Result<()> {
        self.send("DELETE", &format!("/linked/{provider}?lists={}", if keep { "keep" } else { "remove" }), None).map(|_| ())
    }

    /// A linked service's playlists (Spotify's: provider "spotify"), each with its mirror
    /// here if there is one.
    pub fn remote_lists(&self, provider: &str) -> Result<Vec<RemoteList>> {
        let path = if provider == "spotify" { "/spotify/playlists".to_string() } else { format!("/linked/{provider}/playlists") };
        let v: serde_json::Value = self.get_said(&path)?;
        serde_json::from_value(v["items"].clone()).map_err(|e| Error::Net(e.to_string()))
    }

    /// A remote playlist mirrored here (or brought up to date): queued on the house.
    pub fn mirror_list(&self, provider: &str, remote_id: &str, name: &str) -> Result<()> {
        let path = if provider == "spotify" { "/spotify/sync".to_string() } else { format!("/linked/{provider}/sync") };
        self.post_said(&path, &serde_json::json!({ "remote_id": remote_id, "name": name })).map(|_| ())
    }

    /// Songs from your own library that would sit well in playlist `id`.
    pub fn suggested(&self, id: i64, limit: u32) -> Result<Vec<Track>> {
        let v: serde_json::Value = self.json(&format!("/playlists/{id}/suggested?limit={limit}"))?;
        serde_json::from_value(v["items"].clone()).map_err(|e| Error::Net(e.to_string()))
    }

    /// The order a playlist of yours is shown in (one of the house's sorts: added_desc,
    /// added_asc, manual, title, artist, album, year, duration, bpm).
    pub fn sort_playlist(&self, id: i64, sort: &str) -> Result<()> {
        self.send("PATCH", &format!("/playlists/{id}"), Some(&serde_json::json!({ "sort": sort }))).map(|_| ())
    }

    /// A picture of your own for a playlist (its bytes; the house checks it is one).
    pub fn set_playlist_cover(&self, id: i64, bytes: &[u8]) -> Result<()> {
        let mut r = self
            .agent
            .post(format!("{}/playlists/{id}/cover", self.session.server))
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .header("Content-Type", "application/octet-stream")
            .send(bytes)?;
        let status = r.status().as_u16();
        if status >= 300 {
            let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
            let why = v.get("detail").and_then(|d| d.as_str()).map(str::to_owned).unwrap_or_else(|| format!("the house said {status}"));
            return Err(Error::Said(status, why));
        }
        Ok(())
    }

    /// The drawn cover back.
    pub fn clear_playlist_cover(&self, id: i64) -> Result<()> {
        self.send("DELETE", &format!("/playlists/{id}/cover"), None).map(|_| ())
    }

    /// Somebody's list kept in your sidebar (a save, not a copy), or let go.
    pub fn save_playlist(&self, id: i64, keep: bool) -> Result<()> {
        if keep {
            self.post_said(&format!("/playlists/{id}/save"), &serde_json::json!({})).map(|_| ())
        } else {
            self.send("DELETE", &format!("/playlists/{id}/save"), None).map(|_| ())
        }
    }

    /// A playlist filed in a folder, or out of any (None).
    pub fn place_playlist(&self, id: i64, folder: Option<i64>) -> Result<()> {
        self.send("POST", &format!("/playlists/{id}/place"), Some(&serde_json::json!({ "folder_id": folder }))).map(|_| ())
    }

    /// A playlist pinned to the top, or not.
    pub fn pin_playlist(&self, id: i64, pinned: bool) -> Result<()> {
        self.send("POST", &format!("/playlists/{id}/pin"), Some(&serde_json::json!({ "pinned": pinned }))).map(|_| ())
    }

    /// The lists that fill themselves in (never played, loved and lost, the decades…) and
    /// how many songs each has now.
    pub fn smart_lists(&self) -> Result<Vec<SmartList>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            lists: Vec<SmartList>,
            #[serde(default)]
            decades: Vec<SmartList>,
        }
        let a: All = self.json("/library/smart")?;
        Ok(a.lists.into_iter().chain(a.decades).collect())
    }

    /// One of them, answered now.
    pub fn smart_list(&self, id: &str) -> Result<Vec<Track>> {
        Ok(self.json::<Listing<Track>>(&format!("/library/smart/{}?limit=500", enc(id)))?.items)
    }

    /// Every play forgotten.
    pub fn clear_history(&self) -> Result<()> {
        self.send("DELETE", "/library/history", None).map(|_| ())
    }

    /// How much of what over `since` (week, month, year, all…).
    pub fn stats(&self, since: &str, limit: u32) -> Result<Stats> {
        self.json(&format!("/library/stats?since={since}&limit={limit}"))
    }

    /// Discover's cards: one song after another from the made lists, each with why.
    pub fn discover_cards(&self, offset: u32, limit: u32) -> Result<(Vec<Card>, i64)> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            items: Vec<Card>,
            #[serde(default)]
            total: i64,
        }
        let p: Page = self.json(&format!("/discover/cards?offset={offset}&limit={limit}"))?;
        Ok((p.items, p.total))
    }

    /// A record's words.
    pub fn lyrics(&self, id: i64) -> Result<Lyrics> {
        self.json(&format!("/tracks/{id}/lyrics"))
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist> {
        Ok(serde_json::from_value(self.send("POST", "/playlists", Some(&serde_json::json!({ "name": name })))?).map_err(|e| Error::Net(e.to_string()))?)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.send("PATCH", &format!("/playlists/{id}"), Some(&serde_json::json!({ "name": name }))).map(|_| ())
    }

    /// `there`: deleted on the service it is kept on as well.
    pub fn delete_playlist(&self, id: i64, there: bool) -> Result<()> {
        self.send("DELETE", &format!("/playlists/{id}{}", if there { "?there=1" } else { "" }), None).map(|_| ())
    }

    pub fn remove_from_playlist(&self, id: i64, tracks: &[i64]) -> Result<()> {
        self.send("POST", &format!("/playlists/{id}/items/remove"), Some(&serde_json::json!({ "track_ids": tracks }))).map(|_| ())
    }

    /// A playlist's record at `from` moved to `to`.
    pub fn move_in_playlist(&self, id: i64, from: usize, to: usize) -> Result<()> {
        self.send("POST", &format!("/playlists/{id}/move"), Some(&serde_json::json!({ "from": from, "to": to }))).map(|_| ())
    }

    /// A station (an endless playlist the house keeps filling) from a record, an album or an
    /// artist: `kind` track/album/artist.
    pub fn station(&self, kind: &str, track: Option<i64>, album: Option<&str>, artist: Option<&str>) -> Result<Playlist> {
        let mut b = serde_json::json!({ "kind": kind });
        if let Some(t) = track {
            b["track_id"] = t.into();
        }
        if let Some(a) = album {
            b["album"] = a.into();
        }
        if let Some(a) = artist {
            b["artist"] = a.into();
        }
        Ok(serde_json::from_value(self.send("POST", "/stations", Some(&b))?).map_err(|e| Error::Net(e.to_string()))?)
    }

    pub fn add_to_playlist(&self, id: i64, tracks: &[i64]) -> Result<()> {
        self.post_said(&format!("/playlists/{id}/items"), &serde_json::json!({ "track_ids": tracks })).map(|_| ())
    }

    /// A set built by the house from a pool to a shape (POST /booth/set): the raw
    /// answer (`slots`, `stats`, `curve`).
    pub fn build_set(&self, body: &serde_json::Value) -> Result<serde_json::Value> {
        self.post_json("/booth/set", body)
    }

    /// The records that would sit best in one slot after `body.prev` (POST /booth/slot:
    /// the set builder's answer, steered by the shape's offset and anchor), best first.
    pub fn slot_choices(&self, body: &serde_json::Value) -> Result<Vec<SlotChoice>> {
        let v = self.post_json("/booth/slot", body)?;
        let rows = v.get("choices").and_then(|c| c.as_array()).cloned().unwrap_or_default();
        Ok(rows.into_iter().filter_map(|c| serde_json::from_value(c).ok()).collect())
    }

    /// Where the voice is in a record, a bar at a time, and its hook (the house's vocal
    /// map; v1's VocalMap).
    pub fn vocals(&self, id: i64) -> Result<wo_booth::planner::VocalMap> {
        #[derive(Deserialize)]
        struct Hook {
            #[serde(default)]
            text: String,
            #[serde(default)]
            at: Vec<i64>,
        }
        #[derive(Deserialize)]
        struct Row {
            #[serde(default)]
            bars: Option<Vec<i64>>,
            #[serde(default)]
            hook: Option<Hook>,
        }
        let r: Row = self.json(&format!("/tracks/{id}/vocals"))?;
        Ok(wo_booth::planner::VocalMap {
            bars: r.bars.map(|b| b.into_iter().map(|v| v.clamp(0, 255) as u8).collect()),
            hook: r.hook.map(|h| (h.text, h.at.into_iter().map(|ms| ms as f64 / 1000.0).collect())),
        })
    }

    pub fn hand_pads(&self, id: i64) -> Result<HandPads> {
        let row: CuesRow = self.json(&format!("/tracks/{id}/cues"))?;
        Ok(parse_pads(row))
    }

    /// The record's audio on this computer already: kept, the WetOwl app's own fetched
    /// copy, or the Desk's cache.
    pub fn audio_here(id: i64) -> Option<PathBuf> {
        let app = || app_folder().map(|a| a.join("fetched").join(format!("{id}.m4a")));
        offline::file(id).filter(|p| p.exists()).or_else(|| app().filter(|p| p.exists())).or_else(|| cache_file(id).filter(|p| p.exists()))
    }

    /// The record's audio to play now: here, or on its way from the house into the cache.
    pub fn sound(&self, id: i64) -> Result<growing::Sound> {
        if let Some(p) = House::audio_here(id) {
            return Ok(growing::Sound::File(p));
        }
        let to = cache_file(id).ok_or_else(|| Error::Net("no cache folder".into()))?;
        let house = self.clone();
        let ask = move || -> growing::Ask {
            Box::new(move |from, to| {
                let r = house
                    .get(&format!("/tracks/{id}/stream"))
                    .config()
                    .http_status_as_error(false)
                    .build()
                    .header("Range", &format!("bytes={from}-{to}"))
                    .call()
                    .map_err(|e| growing::Refused { why: e.to_string(), again: true })?;
                match r.status().as_u16() {
                    200 | 206 => Ok(growing::piece(r)),
                    s => Err(growing::Refused { why: format!("the house said {s}"), again: s >= 500 }),
                }
            })
        };
        Ok(growing::Growing::start(&to, ask)?)
    }

    /// The record's audio whole, waited for: here already, else downloaded into the cache.
    pub fn audio(&self, id: i64) -> Result<PathBuf> {
        match self.sound(id)? {
            growing::Sound::File(p) => Ok(p),
            growing::Sound::Coming(g) => {
                loop {
                    match g.ended() {
                        Some(Ok(())) => break,
                        Some(Err(e)) => return Err(Error::Net(e)),
                        None => std::thread::sleep(Duration::from_millis(30)),
                    }
                }
                House::audio_here(id).ok_or_else(|| Error::Net("it is gone again".into()))
            }
        }
    }
}

/// A board sample's sound already on this computer (the WetOwl app's, or the Desk's cache).
pub fn sample_here(id: i64) -> Option<PathBuf> {
    let app = app_folder().map(|a| a.join("samples").join(format!("{id}.audio")));
    let desk = folders::cache().map(|c| c.join("wetowl-desk").join("samples").join(format!("{id}.audio")));
    [app, desk].into_iter().flatten().find(|p| p.exists())
}

/// A sound the board can play, as the house lists it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SampleRow {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// The house shelf's heading.
    #[serde(default)]
    pub group: Option<String>,
    /// On the house shelf (everyone's), not this account's own.
    #[serde(default)]
    pub house: bool,
}

/// Where the Desk keeps a house record's audio (fetched from the house, or here).
pub fn cache_file(id: i64) -> Option<PathBuf> {
    folders::cache().map(|c| c.join("wetowl-desk").join("records").join(format!("{id}.m4a")))
}

/// One record the set builder would put in a slot, and its words.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SlotChoice {
    pub track: Track,
    #[serde(default)]
    pub fit_in: Option<f64>,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub energy: Option<f64>,
}

/// Whether a record's stems are here to play.
#[derive(Clone, Debug, PartialEq)]
pub enum Stems {
    /// On this computer (the WetOwl app's, or the Desk's cache, or fetched just now).
    Ready(PathBuf),
    /// Being made by a computer in the pool (asking queued it): ask again in a while.
    Making,
    /// Not for this record (too long to take apart, or no such record).
    Never,
}

/// The stems' file name, as the WetOwl app and the house name them (separator v2).
pub fn stems_file(id: i64) -> String {
    format!("{id}-stems-v2.opus")
}

impl House {
    /// A record's stems: drums, bass and the rest, voice, as one six-channel Opus file
    /// (see wo_decode::opus). From the WetOwl app's own copy on this computer, else the
    /// Desk's cache, else the house — which answers 202 while the pool makes them (the
    /// asking queues them; `soon`: asked ahead, queued behind records wanted now).
    pub fn stems(&self, id: i64, soon: bool) -> Result<Stems> {
        let name = stems_file(id);
        if let Some(local) = app_folder().map(|a| a.join("stems").join(&name)).filter(|p| p.exists()) {
            return Ok(Stems::Ready(local));
        }
        let cache = folders::cache().ok_or_else(|| Error::Net("no cache folder".into()))?.join("wetowl-desk").join("stems");
        let file = cache.join(&name);
        if file.exists() {
            return Ok(Stems::Ready(file));
        }
        let path = if soon { format!("/tracks/{id}/stem/stems?soon=true") } else { format!("/tracks/{id}/stem/stems") };
        let resp = match self.get(&path).call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => return Ok(Stems::Never),
            Err(e) => return Err(e.into()),
        };
        if resp.status().as_u16() == 202 {
            return Ok(Stems::Making);
        }
        std::fs::create_dir_all(&cache)?;
        download(resp, &file)?;
        Ok(Stems::Ready(file))
    }
}

/// The body into `to`, whole or not at all (a partial file never sits in the cache).
fn download(mut resp: ureq::http::Response<ureq::Body>, to: &Path) -> Result<()> {
    let part = to.with_extension("part");
    {
        let mut out = std::fs::File::create(&part)?;
        std::io::copy(&mut resp.body_mut().as_reader(), &mut out)?;
        out.flush()?;
    }
    std::fs::rename(&part, to)?;
    Ok(())
}

fn parse_pads(row: CuesRow) -> HandPads {
    row.pads
        .into_iter()
        .filter_map(|(k, v)| {
            let n: usize = k.parse().ok()?;
            (1..=8).contains(&n).then(|| (n - 1, v.map(|ms| ms as f64 / 1000.0)))
        })
        .collect()
}

#[cfg(test)]
mod tests {

    /// A song sent as the house's FastAPI reads an upload: one multipart part `audio` with
    /// the file's name and its bytes whole; the house's answer read as its record.
    #[test]
    fn a_song_sent_as_a_multipart_upload() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("wo-upload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Kalap.mp3");
        let bytes: Vec<u8> = (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&song, &bytes).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut buf = vec![];
            let mut chunk = [0u8; 65536];
            loop {
                let n = c.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf);
                if let Some(h) = text.find("\r\n\r\n") {
                    let len: usize = text[..h].lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                    if buf.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            let body = r#"{"id":4242,"title":"Kalap","artists":["Ambrukt"],"state":"ready","duplicate":false}"#;
            write!(c, "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            buf
        });
        let house = House::new(Session { server: format!("http://127.0.0.1:{port}"), token: "t".into(), user: None });
        let t = house.upload(&song).unwrap();
        assert_eq!(t.id, 4242);
        let req = got.join().unwrap();
        std::fs::write(dir.join("request.bin"), &req).unwrap();
        let head = String::from_utf8_lossy(&req[..req.windows(4).position(|w| w == b"\r\n\r\n").unwrap()]).to_string();
        assert!(head.starts_with("POST /uploads "), "{head}");
        assert!(head.contains("Bearer t"));
        let at = |needle: &[u8]| req.windows(needle.len()).position(|w| w == needle);
        assert!(at(b"name=\"audio\"; filename=\"Kalap.mp3\"").is_some());
        let start = at(&bytes[..64]).expect("the song's bytes");
        assert_eq!(&req[start..start + bytes.len()], &bytes[..], "whole");
    }

    use super::*;

    #[test]
    fn the_show_hears_every_drop_either_pass_found() {
        // MA JET: the structure found the second drop only, the loudness both
        assert_eq!(all_drops(&[85_509], &[36_008, 87_009], 6.0), vec![36.008, 85.509]);
        assert_eq!(all_drops(&[], &[9_100], 6.0), vec![9.1]);
        assert!(all_drops(&[], &[], 6.0).is_empty());
    }

    #[test]
    fn the_voice_over_the_drums_where_the_stems_were_measured() {
        let row = |label: &str, a: i64, b: i64, vocals: bool, drums: bool| SectionRow { label: label.into(), start_ms: a, end_ms: b, vocals: Some(vocals), drums: Some(drums) };
        // a techno record with a sung intro and break: little voice where the drums play
        let techno = [row("intro", 0, 36_000, true, false), row("inst", 36_000, 60_000, false, true), row("verse", 60_000, 72_000, true, true), row("drop", 85_500, 124_500, false, true)];
        let v = voice_over_drums(&techno).unwrap();
        assert!((v - 12.0 / 75.0).abs() < 0.01, "{v}");
        assert!(voice_over_drums(&[row("verse", 0, 10_000, true, true), row("chorus", 10_000, 20_000, true, true)]).unwrap() > 0.99);
        assert_eq!(voice_over_drums(&[SectionRow { label: "inst".into(), start_ms: 0, end_ms: 9, vocals: None, drums: None }]), None);
        // no stems measured: the sections' "no voice" is only a default
        let mut a: Analysis = serde_json::from_str(r#"{"bpm": 120.0, "beats": [0, 500], "structure": {"sections": [{"label": "inst", "start_ms": 0, "end_ms": 9000, "vocals": false, "drums": true}], "vocals_db": null}}"#).unwrap();
        assert_eq!(a.timing().voice, None);
        a.structure.as_mut().unwrap().vocals_db = Some(vec![Some(-30.0)]);
        assert_eq!(a.timing().voice, Some(0.0));
    }

    /// 120 bpm from 0.1 s, the bar's one on beat 2: bars at 1.1, 3.1, 5.1 …
    fn analysis() -> Analysis {
        serde_json::from_str(
            r#"{
              "bpm": 120.0, "camelot": "10B", "bar_starts_on": 2,
              "beats": [100, 600, 1100, 1600, 2100, 2600, 3100, 3600, 4100, 4600, 5100, 5600, 6100, 6600, 7100, 7600, 8100,
                        8600, 9100, 9600, 10100, 10600, 11100, 11600, 12100, 12600, 13100, 13600, 14100, 14600, 15100, 15600,
                        16100, 16600, 17100, 17600, 18100, 18600, 19100, 19600, 20100, 20600, 21100, 21600, 22100, 22600,
                        23100, 23600, 24100, 24600, 25100, 25600, 26100, 26600, 27100, 27600, 28100, 28600, 29100, 29600,
                        30100, 30600, 31100, 31600, 32100, 32600, 33100, 33600, 34100, 34600, 35100, 35600, 36100, 36600],
              "drops": [9100],
              "cues": {"first_downbeat_ms": 1100, "mix_in_ms": 5000, "mix_out_ms": 33100},
              "structure": {"drops_ms": [9100, 25100], "breakdowns_ms": [12100, 27100]},
              "anything_else": [1, 2, 3]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn the_grid_counts_bars_from_bar_starts_on() {
        let g = analysis().grid();
        assert!((g.spb().unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(g.next_beat(1.0, 4), Some(1.1));
        assert_eq!(g.next_beat(1.2, 4), Some(3.1));
    }

    #[test]
    fn auto_pads_the_v1_way() {
        let pads = analysis().auto_pads();
        let at = |n: usize| pads.iter().find(|p| p.0 == n).map(|p| p.1);
        assert_eq!(at(0), Some(5.1), "IN: mix in, on its bar");
        assert_eq!(at(1), Some(9.1), "DROP: the first drop after mixing in");
        assert_eq!(at(2), Some(27.1), "BREAK: the first breakdown 8 bars (16 s) past the drop; 12.1 is too near");
        assert_eq!(at(3), Some(33.1), "OUT: mix out");
    }

    #[test]
    fn hand_pads_set_and_cleared() {
        let row: CuesRow = serde_json::from_str(r#"{"pads": {"2": 41000, "5": null, "9": 1, "x": 3}}"#).unwrap();
        assert_eq!(parse_pads(row), vec![(1, Some(41.0)), (4, None)]);
    }

    #[test]
    fn a_track_reads_what_it_needs_and_skips_the_rest() {
        let t: Track = serde_json::from_str(
            r#"{"id": 7, "title": "Watch This", "artists": ["SHVDZ", "Ctrl"], "bpm": 155.01, "duration_ms": 152000,
                "state": "ready", "cover_url": "/x", "gain_db": -3.1}"#,
        )
        .unwrap();
        assert!(t.ready());
        assert_eq!(t.artist(), "SHVDZ, Ctrl");
        assert_eq!(t.cover_url.as_deref(), Some("/x"));
        assert_eq!(t.cover_rgb(), None);
        let t: Track = serde_json::from_str(r##"{"id": 8, "title": "x", "cover_color": "#3060C0"}"##).unwrap();
        assert_eq!(t.cover_rgb(), Some(0x3060c0));
    }
}

// ---- devices, the live events, queues, jams ------------------------------------------------

/// One of this account's devices, as it last said (GET /devices).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Device {
    pub id: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    /// The one asking.
    #[serde(default, rename = "this")]
    pub is_this: bool,
    /// It said something lately (a minute).
    #[serde(default)]
    pub live: bool,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub position_ms: Option<i64>,
    /// How old that position is, ms (the house's clock).
    #[serde(default)]
    pub age_ms: i64,
    #[serde(default)]
    pub queue: Option<String>,
    #[serde(default)]
    pub queue_id: Option<i64>,
    #[serde(default)]
    pub track: Option<Track>,
}

impl Device {
    pub fn label(&self) -> String {
        self.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| self.platform.clone().unwrap_or_else(|| format!("Device {}", self.id)))
    }
}

/// What the house said on its live stream (GET /events): the event's name and its data.
#[derive(Clone, Debug)]
pub struct Event {
    pub name: String,
    pub data: serde_json::Value,
}

/// A jam: a queue several people listen to, the host's player keeping the time.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Jam {
    pub id: i64,
    pub code: String,
    pub queue_id: i64,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub is_host: bool,
    #[serde(default)]
    pub members: Vec<JamMember>,
    #[serde(default, deserialize_with = "null_default")]
    pub listening: i64,
    #[serde(default, deserialize_with = "null_default")]
    pub ended: bool,
    #[serde(default)]
    pub now_playing: Option<Track>,
    #[serde(default)]
    pub playback: Option<JamPlayback>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct JamMember {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default, deserialize_with = "null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub host: bool,
    #[serde(default, deserialize_with = "null_default")]
    pub online: bool,
}

/// Somebody on the house, as the jam's Invite lists them.
#[derive(Clone, Debug, Deserialize)]
pub struct JamPerson {
    pub id: i64,
    #[serde(default, deserialize_with = "null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub online: bool,
}

/// Where the host's music is: as of `age_ms` ago where the house says so.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct JamPlayback {
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default, deserialize_with = "null_default")]
    pub position_ms: i64,
    #[serde(default, deserialize_with = "null_default")]
    pub playing: bool,
    #[serde(default)]
    pub age_ms: Option<i64>,
    #[serde(default)]
    pub seq: Option<i64>,
}

/// A jam with its lights on, someone else's (GET /jams).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct RunningJam {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub listening: Option<i64>,
    #[serde(default)]
    pub queue: Option<String>,
    #[serde(default)]
    pub playing: Option<String>,
}

/// A queue on the house (what a phone plays from): its songs, the one playing.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Queue {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub cursor_index: i64,
    #[serde(default)]
    pub position_ms: Option<i64>,
    #[serde(default, deserialize_with = "null_default")]
    pub rev: i64,
    /// How many songs, and where the slice in `items` starts (a long queue comes in part).
    #[serde(default)]
    pub total: Option<i64>,
    #[serde(default)]
    pub window_from: Option<i64>,
    #[serde(default)]
    pub items: Vec<QueueItem>,
    /// The station the queue plays, when it plays one (its top-ups come from there).
    #[serde(default)]
    pub station: Option<StationRef>,
}

/// A queue in the list (GET /queues): its songs counted, not given.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct QueueRow {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub items: i64,
    /// Someone else's (the jam a guest is in): whose.
    #[serde(default)]
    pub shared_from: Option<String>,
}

/// A field the house may send as null, read as its default.
fn null_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A queue's song: the record itself, its place, who put it there.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct QueueItem {
    #[serde(default)]
    pub pos: i64,
    #[serde(flatten)]
    pub track: Track,
    #[serde(default)]
    pub added_by: Option<String>,
    /// The row's own name (it keeps it through moves and inserts above it).
    #[serde(default)]
    pub item_id: Option<i64>,
    /// What put it there: `user` (a list, the end), `next` (Play Next), `radio` (a
    /// station's top-up), ...
    #[serde(default)]
    pub origin: Option<String>,
}

impl House {
    /// This account's devices, and which is this one (GET /devices).
    pub fn devices(&self) -> Result<(i64, Vec<Device>)> {
        #[derive(Deserialize)]
        struct All {
            #[serde(rename = "this")]
            me: i64,
            #[serde(default)]
            devices: Vec<Device>,
        }
        let a: All = self.json("/devices")?;
        Ok((a.me, a.devices))
    }

    /// One of this account's devices forgotten: gone from the list, signed out there.
    pub fn forget_device(&self, id: i64) -> Result<()> {
        self.send("DELETE", &format!("/devices/{id}"), None).map(|_| ())
    }

    /// This device saying what it is doing (POST /devices/state).
    pub fn report_state(&self, playing: bool, track_id: Option<i64>, queue_id: Option<i64>, position_ms: i64) -> Result<()> {
        self.send("POST", "/devices/state", Some(&serde_json::json!({ "playing": playing, "track_id": track_id, "queue_id": queue_id, "position_ms": position_ms, "kind": "desktop" }))).map(|_| ())
    }

    /// One of this account's devices asked to do something: play, pause, next, previous,
    /// seek, take (play this, from there), stop.
    pub fn device_command(&self, device: i64, action: &str, queue_id: Option<i64>, track_id: Option<i64>, position_ms: i64) -> Result<()> {
        self.send("POST", &format!("/devices/{device}/command"), Some(&serde_json::json!({ "action": action, "queue_id": queue_id, "track_id": track_id, "position_ms": position_ms }))).map(|_| ())
    }

    /// The house's live stream (GET /events), read until `on` says stop or the line drops:
    /// each event handed to `on` as it comes. Blocks; a thread of its own.
    pub fn events(&self, mut on: impl FnMut(Event) -> bool) -> Result<()> {
        use std::io::BufRead;
        let r = self
            .agent
            .get(format!("{}/events", self.session.server))
            .config()
            // a quiet stream says ": keepalive" every 20 s: a minute of nothing is a dead line
            .timeout_global(None)
            .timeout_recv_body(Some(Duration::from_secs(60)))
            .build()
            .header("Authorization", &format!("Bearer {}", self.session.token))
            .header("Accept", "text/event-stream")
            .call()?;
        let reader = std::io::BufReader::new(r.into_body().into_reader());
        let (mut name, mut data) = (String::new(), String::new());
        for line in reader.lines() {
            let line = line.map_err(|e| Error::Net(e.to_string()))?;
            if line.is_empty() {
                if !name.is_empty() || !data.is_empty() {
                    let ev = Event { name: std::mem::take(&mut name), data: serde_json::from_str(&data).unwrap_or(serde_json::Value::Null) };
                    data.clear();
                    if !on(ev) {
                        return Ok(());
                    }
                }
            } else if let Some(v) = line.strip_prefix("event:") {
                name = v.trim().to_owned();
            } else if let Some(v) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(v.trim_start());
            }
        }
        Err(Error::Net("the live stream ended".into()))
    }

    /// This account's queues (and the one of a jam it is in).
    /// This person's queues as the list gives them (no songs: `items` there is a count).
    pub fn queues(&self) -> Result<Vec<QueueRow>> {
        self.json("/queues")
    }

    pub fn queue(&self, id: i64) -> Result<Queue> {
        self.json(&format!("/queues/{id}"))
    }

    /// A queue of this person's by its name: the one there is, or a new one.
    pub fn queue_named(&self, name: &str) -> Result<Queue> {
        // a guest's list carries the host's jam queue too (shared_from): never that one
        if let Some(q) = self.queues()?.into_iter().find(|q| q.name == name && q.shared_from.is_none()) {
            return self.queue(q.id);
        }
        Ok(serde_json::from_value(self.send("POST", "/queues", Some(&serde_json::json!({ "name": name })))?).map_err(|e| Error::Net(e.to_string()))?)
    }

    /// A queue's songs replaced, `cursor` the one playing.
    pub fn queue_replace(&self, id: i64, tracks: &[i64], cursor: usize) -> Result<Queue> {
        Ok(serde_json::from_value(self.send("PUT", &format!("/queues/{id}"), Some(&serde_json::json!({ "items": tracks, "cursor_index": cursor })))?).map_err(|e| Error::Net(e.to_string()))?)
    }

    /// Where a queue is: the song playing (and how far in).
    pub fn queue_cursor(&self, id: i64, cursor: usize, position_ms: i64) -> Result<()> {
        self.send("PATCH", &format!("/queues/{id}/cursor"), Some(&serde_json::json!({ "cursor_index": cursor, "position_ms": position_ms }))).map(|_| ())
    }

    /// Songs put on a queue: at its end, or `next`.
    pub fn queue_add(&self, id: i64, tracks: &[i64], next: bool) -> Result<()> {
        self.send("POST", &format!("/queues/{id}/items"), Some(&serde_json::json!({ "track_ids": tracks, "mode": if next { "next" } else { "end" } }))).map(|_| ())
    }

    fn queue_answer(&self, method: &str, path: &str, body: Option<&serde_json::Value>) -> Result<Queue> {
        serde_json::from_value(self.send(method, path, body)?).map_err(|e| Error::Net(e.to_string()))
    }

    /// As [`queue_add`](Self::queue_add), the queue as it is after.
    pub fn queue_add_q(&self, id: i64, tracks: &[i64], next: bool) -> Result<Queue> {
        self.queue_answer("POST", &format!("/queues/{id}/items"), Some(&serde_json::json!({ "track_ids": tracks, "mode": if next { "next" } else { "end" } })))
    }

    /// The slice of a long queue around row `around` (the house sends 600 at most).
    pub fn queue_around(&self, id: i64, around: usize) -> Result<Queue> {
        self.json(&format!("/queues/{id}?around={around}"))
    }

    /// A new, empty queue.
    pub fn queue_create(&self, name: &str) -> Result<Queue> {
        self.queue_answer("POST", "/queues", Some(&serde_json::json!({ "name": name })))
    }

    /// The row at `pos` (in the whole queue) taken out.
    pub fn queue_remove(&self, id: i64, pos: usize) -> Result<Queue> {
        self.queue_answer("DELETE", &format!("/queues/{id}/items/{pos}"), None)
    }

    /// The rows at `from` (in the whole queue) moved to land at `to` (counted with them
    /// taken out, as a drag reports it).
    pub fn queue_move(&self, id: i64, from: &[usize], to: usize) -> Result<Queue> {
        self.queue_answer("POST", &format!("/queues/{id}/move"), Some(&serde_json::json!({ "from": from, "to": to })))
    }

    /// What comes after the cursor shuffled once; `order` the track ids as dealt here
    /// (honoured when it is what follows the cursor), else the house deals.
    pub fn queue_shuffle(&self, id: i64, order: Option<&[i64]>) -> Result<Queue> {
        let body = match order {
            Some(o) => serde_json::json!({ "order": o }),
            None => serde_json::json!({}),
        };
        self.queue_answer("POST", &format!("/queues/{id}/shuffle"), Some(&body))
    }

    /// Every row out, or only those of one `origin` (`radio`: a station's top-ups).
    pub fn queue_clear(&self, id: i64, origin: Option<&str>) -> Result<Queue> {
        let body = match origin {
            Some(o) => serde_json::json!({ "origin": o }),
            None => serde_json::json!({}),
        };
        self.queue_answer("POST", &format!("/queues/{id}/clear"), Some(&body))
    }

    pub fn queue_rename(&self, id: i64, name: &str) -> Result<Queue> {
        self.queue_answer("PATCH", &format!("/queues/{id}"), Some(&serde_json::json!({ "name": name })))
    }

    pub fn queue_delete(&self, id: i64) -> Result<()> {
        self.send("DELETE", &format!("/queues/{id}"), None).map(|_| ())
    }

    /// A queue kept as a playlist of `name`.
    pub fn queue_save_as_playlist(&self, id: i64, name: &str) -> Result<Playlist> {
        serde_json::from_value(self.send("POST", &format!("/queues/{id}/save-as-playlist"), Some(&serde_json::json!({ "name": name })))?).map_err(|e| Error::Net(e.to_string()))
    }

    /// The queue's songs fetched to the house before anything else waiting.
    pub fn queue_prioritise(&self, id: i64) -> Result<()> {
        self.send("POST", &format!("/queues/{id}/prioritise"), None).map(|_| ())
    }

    /// More of a station, put on the end of `queue` too (as `radio`): the queue after.
    pub fn station_extend(&self, station: i64, queue: i64) -> Result<Option<Queue>> {
        #[derive(Deserialize)]
        struct Ext {
            #[serde(default)]
            queue: Option<Queue>,
        }
        let e: Ext = serde_json::from_value(self.send("POST", &format!("/stations/{station}/extend"), Some(&serde_json::json!({ "queue_id": queue })))?).map_err(|e| Error::Net(e.to_string()))?;
        Ok(e.queue)
    }

    /// How far a station reaches past the library from here on: 0 only what is here, 1 only new.
    pub fn station_tune(&self, station: i64, fresh: f64) -> Result<()> {
        self.send("PATCH", &format!("/stations/{station}"), Some(&serde_json::json!({ "fresh": fresh }))).map(|_| ())
    }

    /// The jam this person is in (a heartbeat too), with where its music is.
    pub fn jam_current(&self) -> Result<Option<Jam>> {
        #[derive(Deserialize)]
        struct Cur {
            #[serde(default)]
            jam: Option<Jam>,
        }
        Ok(self.json::<Cur>("/jams/current")?.jam)
    }

    pub fn jams_running(&self) -> Result<Vec<RunningJam>> {
        #[derive(Deserialize)]
        struct All {
            #[serde(default)]
            items: Vec<RunningJam>,
        }
        Ok(self.json::<All>("/jams")?.items)
    }

    /// A jam opened on queue `queue_id` (the same one again if it runs already).
    pub fn jam_start(&self, queue_id: i64) -> Result<Jam> {
        serde_json::from_value(self.post_said("/jams", &serde_json::json!({ "queue_id": queue_id }))?).map_err(|e| Error::Net(e.to_string()))
    }

    pub fn jam_join(&self, code: &str) -> Result<Jam> {
        serde_json::from_value(self.post_said("/jams/join", &serde_json::json!({ "code": code.trim().to_uppercase() }))?).map_err(|e| Error::Net(e.to_string()))
    }

    /// Everyone else on the house, the ones around (a device seen lately) first: for the
    /// host's Invite.
    pub fn jam_people(&self) -> Result<Vec<JamPerson>> {
        let v: serde_json::Value = self.json("/jams/people")?;
        serde_json::from_value(v["items"].clone()).map_err(|e| Error::Net(e.to_string()))
    }

    /// Somebody put in the jam by the host.
    pub fn jam_invite(&self, id: i64, user_id: i64) -> Result<()> {
        self.post_said(&format!("/jams/{id}/invite"), &serde_json::json!({ "user_id": user_id })).map(|_| ())
    }

    /// Somebody taken out of the jam by the host.
    pub fn jam_remove(&self, id: i64, user_id: i64) -> Result<()> {
        self.post_said(&format!("/jams/{id}/remove"), &serde_json::json!({ "user_id": user_id })).map(|_| ())
    }

    /// Out of the jam (the host's leaving ends it).
    pub fn jam_leave(&self, id: i64) -> Result<()> {
        self.send("POST", &format!("/jams/{id}/leave"), None).map(|_| ())
    }

    /// The host's player saying where the music is; `seq` counts what it said.
    pub fn jam_playback(&self, id: i64, track_id: Option<i64>, position_ms: i64, playing: bool, seq: i64) -> Result<()> {
        self.send("POST", &format!("/jams/{id}/playback"), Some(&serde_json::json!({ "track_id": track_id, "position_ms": position_ms, "playing": playing, "seq": seq }))).map(|_| ())
    }

    /// Anybody in the jam reaching for the transport (the host's player does it).
    pub fn jam_control(&self, id: i64, action: &str, position_ms: i64) -> Result<()> {
        self.send("POST", &format!("/jams/{id}/control"), Some(&serde_json::json!({ "action": action, "position_ms": position_ms }))).map(|_| ())
    }
}

/// Songs kept on this computer to play without the house (the music player's Downloads):
/// their audio in the data folder (a cache cleared does not take them), and the records
/// themselves in an index beside them, so the list shows with no connection.
pub mod offline {
    use super::{House, Result, Track, cache_file, download, folders};
    use std::path::PathBuf;
    use std::sync::Mutex;

    static INDEX: Mutex<()> = Mutex::new(());

    pub fn dir() -> Option<PathBuf> {
        folders::data().map(|d| d.join("wetowl-desk").join("offline"))
    }

    pub fn file(id: i64) -> Option<PathBuf> {
        dir().map(|d| d.join(format!("{id}.m4a")))
    }

    /// The songs kept, newest first.
    pub fn index() -> Vec<Track> {
        let _g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        read()
    }

    fn read() -> Vec<Track> {
        dir().and_then(|d| std::fs::read(d.join("index.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write(list: &[Track]) -> Result<()> {
        let d = dir().ok_or_else(|| super::Error::Net("no data folder".into()))?;
        std::fs::create_dir_all(&d)?;
        let part = d.join("index.json.part");
        std::fs::write(&part, serde_json::to_vec(list).map_err(|e| super::Error::Net(e.to_string()))?)?;
        std::fs::rename(part, d.join("index.json"))?;
        Ok(())
    }

    /// Bytes the kept songs take.
    pub fn size() -> u64 {
        dir().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
    }

    /// The oldest kept taken out until the songs take at most `cap` bytes (`keep`, the
    /// one just kept, never): the ids taken out.
    pub fn trim_to(cap: u64, keep: i64) -> Vec<i64> {
        let _g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = read();
        let mut size = size();
        let mut gone = vec![];
        while size > cap {
            let Some(pos) = list.iter().rposition(|t| t.id != keep) else { break };
            let t = list.remove(pos);
            if let Some(f) = file(t.id) {
                size = size.saturating_sub(std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0));
                let _ = std::fs::remove_file(f);
            }
            gone.push(t.id);
        }
        if !gone.is_empty() {
            let _ = write(&list);
        }
        gone
    }

    /// A song taken out (its audio and its line).
    pub fn remove(id: i64) {
        let _g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = file(id) {
            let _ = std::fs::remove_file(f);
        }
        let mut list = read();
        list.retain(|t| t.id != id);
        let _ = write(&list);
    }

    #[cfg(test)]
    mod tests {
        /// Over the limit, the oldest kept go first, the one just kept never.
        #[test]
        fn trim_takes_the_oldest_first() {
            let tmp = std::env::temp_dir().join(format!("wo-offline-trim-{}", std::process::id()));
            // SAFETY: this test alone reads XDG_DATA_HOME in this process's test run
            unsafe { std::env::set_var("XDG_DATA_HOME", &tmp) };
            let d = super::dir().unwrap();
            std::fs::create_dir_all(&d).unwrap();
            let mut list = vec![];
            // newest first: 4, 3, 2, 1 — each 1000 bytes
            for id in (1..=4).rev() {
                std::fs::write(super::file(id).unwrap(), vec![0u8; 1000]).unwrap();
                list.push(serde_json::from_value::<super::Track>(serde_json::json!({ "id": id, "title": format!("t{id}") })).unwrap());
            }
            super::write(&list).unwrap();
            let index_bytes = std::fs::metadata(d.join("index.json")).unwrap().len();
            // room for two songs (and the index): 1 goes, then 2; 4 (just kept) stays
            let gone = super::trim_to(2000 + index_bytes, 4);
            assert_eq!(gone, vec![1, 2]);
            let left: Vec<i64> = super::read().iter().map(|t| t.id).collect();
            assert_eq!(left, vec![4, 3]);
            assert!(!super::file(1).unwrap().exists());
            let _ = std::fs::remove_dir_all(&tmp);
        }
    }

    impl House {
        /// Record `t` kept to play without the house: from the cache when it played
        /// lately, else downloaded.
        pub fn keep_offline(&self, t: &Track) -> Result<()> {
            let to = file(t.id).ok_or_else(|| super::Error::Net("no data folder".into()))?;
            if !to.exists() {
                std::fs::create_dir_all(to.parent().unwrap())?;
                match cache_file(t.id).filter(|c| c.exists()) {
                    Some(c) => {
                        let part = to.with_extension("part");
                        std::fs::copy(c, &part)?;
                        std::fs::rename(part, &to)?;
                    }
                    None => download(self.get(&format!("/tracks/{}/stream", t.id)).call()?, &to)?,
                }
            }
            let _g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
            let mut list = read();
            list.retain(|x| x.id != t.id);
            list.insert(0, t.clone());
            write(&list)
        }
    }
}
