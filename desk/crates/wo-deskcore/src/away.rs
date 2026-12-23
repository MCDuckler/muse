//! Songs not on the house yet, played as any other. A song found on YouTube (or one of the
//! library's still to be fetched, whose video is known) is streamed from there on this
//! computer's own connection and sounds within a second; one from a place that is not
//! streamed is fetched by the house first and streamed from it.
//!
//! Where YouTube's audio is, is asked of YouTube itself (wo_house::tube); where it will not
//! say, of yt-dlp where that is installed; where that does not know either, the house's pool
//! fetches the song and it is played from there.
//!
//! A song playing for a few seconds is told to the house (so it is in this person's library,
//! and has a number: hearts, playlists, the queue on the house, its listen); heard for half
//! a minute, its file is handed in, so every other device has it and it gets its beats.
//! What waits on the deck next, or is skipped over, is neither.
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use wo_engine::DeckId;
use wo_house::growing::Sound;
use wo_house::{Found, House, Track, tube};

use crate::library::{self, Done};
use crate::records::{Audio, Record, Tags};
use crate::{Desk, fetch};

/// Heard this long, a song is told to the house.
const KNOWN_AFTER: f64 = 3.0;
/// Heard this long, it is kept there.
const KEPT_AFTER: f64 = 30.0;
/// The streamed songs kept on this computer: two gigabytes, some four hundred.
pub(crate) const CAP: u64 = 2 << 30;
/// So many records in a row that would not play, and a list stops trying.
const GIVE_UP: u32 = 3;

/// A found song's own number until the house gives it one: negative, between the synth's
/// (−1, −2) and the sticks' (below −2³²), the same each time it is found.
fn own_id(key: &str) -> i64 {
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    -(1000 + (h % ((1 << 32) - 2000)) as i64)
}

/// The YouTube video a found song is.
fn video_of(f: &Found) -> Option<String> {
    (matches!(f.place.as_str(), "ytmusic" | "youtube") && tube::is_video_id(&f.id)).then(|| f.id.clone())
}

/// The YouTube video one of the house's songs is.
fn video_of_track(t: &Track) -> Option<String> {
    t.provider_id.clone().filter(|v| t.source.as_deref() == Some("youtube") && tube::is_video_id(v))
}

impl Record {
    /// A song found anywhere, as a record: the house's own where it has it.
    pub fn from_found(f: &Found) -> Record {
        if let Some(t) = &f.track {
            let mut r = Record::from_house(t);
            r.tags.outside = f.place != "library" && f.mine == Some(false);
            r.tags.place = f.place.clone();
            return r;
        }
        let artist = f.subtitle.split(" · ").next().unwrap_or("").to_owned();
        Record {
            id: own_id(&f.key()),
            title: f.title.clone(),
            artist,
            bpm: 0.0,
            key: String::new(),
            seconds: (f.duration_ms.unwrap_or(0).max(0) / 1000) as u32,
            audio: if f.plays() && f.unavailable.is_none() { Audio::Away { video: video_of(f), found: Some(Box::new(f.clone())) } } else { Audio::None },
            cover: f.cover_url.is_some(),
            cover_rgb: None,
            loudness: Default::default(),
            tags: Tags { album: f.album.clone().unwrap_or_default(), cover_url: f.cover_url.clone(), place: f.place.clone(), outside: true, ..Default::default() },
        }
    }

    /// How one of the house's songs is had: from it, or (not fetched yet) from where it is.
    pub(crate) fn audio_of(t: &Track) -> Audio {
        match t.state.as_str() {
            "ready" => Audio::House { id: t.id },
            // it will not come: what the house says of it stands
            "failed" => Audio::None,
            _ => Audio::Away { video: video_of_track(t), found: None },
        }
    }

    /// Not on the house yet.
    pub fn away(&self) -> bool {
        matches!(self.audio, Audio::Away { .. })
    }
}

/// One deck's record, away: how long it was heard and what was done about it.
#[derive(Default)]
struct OnDeck {
    /// Set when another record comes on: whatever still waits for this one's sound lets go.
    stop: Arc<AtomicBool>,
    heard: f64,
    known: bool,
    kept: bool,
    /// Its sound broke off (how often the deck had run off an end then).
    cut: Option<i32>,
}

#[derive(Default)]
pub(crate) struct State {
    decks: [OnDeck; 2],
    last: Option<Instant>,
    /// What the house called those told to it, by their own numbers.
    known: HashMap<i64, Track>,
    asking: std::collections::HashSet<i64>,
    /// Added to a list that is a queue on the house before the house had a number for them:
    /// (their own number, to play next).
    pub late: Vec<(i64, bool)>,
    failed_in_a_row: u32,
    /// The song after the one waiting, fetched ahead: which, and the word to let it go.
    ahead: Option<(i64, Arc<AtomicBool>)>,
    /// Addresses being asked for ahead of a click.
    looking: Arc<std::sync::atomic::AtomicUsize>,
}

/// Where a video's audio is: YouTube's word; yt-dlp's where YouTube gives none, or gave one
/// its own servers then refused.
fn address(video: &str, refused: u32) -> Result<String, tube::NoAddress> {
    if refused == 1
        && let Some(u) = fetch::address(video)
    {
        return Ok(u);
    }
    match tube::address(video) {
        Err(tube::NoAddress::Refused(why)) => fetch::address(video).ok_or(tube::NoAddress::Refused(why)),
        r => r,
    }
}

/// An away song played into `sink` as it comes: streamed from where it is, else (nothing of
/// it came) from the house once that has it.
pub(crate) fn play(house: Option<&House>, id: i64, video: Option<&str>, found: Option<&Found>, stop: &Arc<AtomicBool>, sink: &mut impl wo_decode::Sink) -> Result<(), String> {
    let mut sink = Counted { sink, any: false };
    let first = sound(house, id, video, found, None, stop).and_then(|s| decode(&s, stop, &mut sink));
    match first {
        Err(why) if !sink.any && video.is_some() && house.is_some() && !stop.load(Ordering::Relaxed) => {
            eprintln!("away: {}: {why}; the house's instead", video.unwrap_or(""));
            sound(house, id, None, found, video, stop).and_then(|s| decode(&s, stop, &mut sink)).map_err(|e| if e == why { e } else { format!("{why}; {e}") })
        }
        r => r,
    }
}

/// Whether anything came.
struct Counted<'a, S> {
    sink: &'a mut S,
    any: bool,
}

impl<S: wo_decode::Sink> wo_decode::Sink for Counted<'_, S> {
    fn take(&mut self, pcm: &[i16]) -> Result<(), wo_decode::Error> {
        self.any |= !pcm.is_empty();
        self.sink.take(pcm)
    }
}

/// An away song's audio, to play now. Waits (until `stop`) where the house has to fetch it.
/// `not`: a video that would not play.
fn sound(house: Option<&House>, id: i64, video: Option<&str>, found: Option<&Found>, not: Option<&str>, stop: &AtomicBool) -> Result<Sound, String> {
    let mut why = None;
    let mut stream = |v: &str| tube::sound(v, address).map_err(|e| why = Some(e.to_string())).ok();
    if let Some(s) = video.and_then(&mut stream) {
        return Ok(s);
    }
    let Some(house) = house else { return Err(why.unwrap_or_else(|| "not signed in to the house".into())) };
    // the house: what it has, else its pool's fetching, waited for
    let mut t = match (id > 0, found) {
        (true, _) => house.track(id),
        (_, Some(f)) => house.add_found(f),
        _ => return Err(why.unwrap_or_else(|| "nobody knows where it is".into())),
    }
    .map_err(|e| e.to_string())?;
    // (a song of Spotify's is matched to its video there)
    if !t.ready()
        && let Some(v) = video_of_track(&t).filter(|v| Some(v.as_str()) != video && Some(v.as_str()) != not)
        && let Some(s) = stream(&v)
    {
        return Ok(s);
    }
    if !t.ready() {
        let _ = house.promote(&[t.id]);
    }
    let from = Instant::now();
    while !t.ready() {
        if stop.load(Ordering::Relaxed) {
            return Err("let go of".into());
        }
        if t.state == "failed" {
            return Err(t.fail_reason.or(why).unwrap_or_else(|| "it could not be fetched".into()));
        }
        if from.elapsed() > Duration::from_secs(300) {
            return Err(why.unwrap_or_else(|| "nobody fetched it".into()));
        }
        thread::sleep(Duration::from_millis(1000));
        t = house.track(t.id).unwrap_or(t);
    }
    house.sound(t.id).map_err(|e| e.to_string())
}

/// `sound` decoded into `sink` as it comes.
pub(crate) fn decode(sound: &Sound, stop: &Arc<AtomicBool>, sink: &mut impl wo_decode::Sink) -> Result<(), String> {
    match sound {
        Sound::File(p) => wo_decode::decode(p, crate::RATE, sink),
        Sound::Coming(g) => wo_decode::decode_coming(|| g.reader(stop.clone()), crate::RATE, sink),
    }
    .map(|_| ())
    .map_err(|e| e.to_string())
}

impl Desk {
    /// A record as it is known by now (the house has a number for it, or has it).
    pub fn as_known(&self, r: &Record) -> Record {
        self.away.known.get(&r.id).map_or_else(|| r.clone(), |t| known_as(r, t))
    }

    /// Another record is going on deck `slot`: the last one's sound is not waited for any
    /// more. The new one's own word to stop.
    pub(crate) fn away_fresh(&mut self, slot: usize) -> Arc<AtomicBool> {
        self.away.decks[slot].stop.store(true, Ordering::Relaxed);
        self.away.decks[slot] = OnDeck::default();
        self.away.decks[slot].stop.clone()
    }

    /// A song told to the house (it is this person's from then on); its number comes back.
    pub fn away_know(&mut self, r: &Record) {
        let (Audio::Away { found: Some(f), .. }, Some(house)) = (&r.audio, self.house.clone()) else { return };
        // WETOWL_NO_REPORT: a test on a copy of a real account reads, never writes
        if r.id > 0 || std::env::var_os("WETOWL_NO_REPORT").is_some() || !self.away.asking.insert(r.id) {
            return;
        }
        let (tx, f, was) = (self.done_tx.clone(), f.clone(), r.id);
        thread::spawn(move || {
            let _ = tx.send(Done::Known { was, got: house.add_found(&f).map_err(|e| e.to_string()) });
        });
    }

    /// The house's word about a song told to it: known by its number everywhere from now.
    pub fn away_known(&mut self, was: i64, got: Result<Track, String>) {
        self.away.asking.remove(&was);
        let t = match got {
            Ok(t) => t,
            Err(e) => {
                self.note(crate::autodj::LogKind::Plan, format!("The house did not take a song: {e}"));
                return;
            }
        };
        self.away.known.insert(was, t.clone());
        self.renamed(was, &t);
        let late: Vec<bool> = self.away.late.extract_if(.., |l| l.0 == was).map(|l| l.1).collect();
        for next in late {
            self.tell(crate::listen_queue::Op::Add { ids: vec![t.id], next });
        }
        // a list the house could not keep for want of its songs' numbers: now it can
        if self.player.as_ref().is_some_and(|p| p.to_bind && crate::listen_queue::house_ids(&p.list).is_some()) {
            self.bind_list();
        }
    }

    /// Every copy of record `was` in hand made what the house now says it is.
    fn renamed(&mut self, was: i64, t: &Track) {
        let all = self
            .slots
            .iter_mut()
            .map(|s| &mut s.record)
            .chain(self.player.iter_mut().flat_map(|p| p.list.iter_mut().chain(p.orig.iter_mut())))
            .chain(self.hand_queue.iter_mut())
            .chain(self.library.rows.iter_mut())
            .chain(self.listens.records());
        for r in all.filter(|r| r.id == was) {
            *r = known_as(r, t);
        }
        self.changes += 1;
    }

    /// Each tick: how long the away songs on the decks were heard; and a record whose sound
    /// broke off, in a list, given up for the next once what there was of it is played.
    pub(crate) fn away_tick(&mut self) {
        let now = Instant::now();
        let dt = self.away.last.map_or(0.0, |l| now.duration_since(l).as_secs_f64()).min(1.0);
        self.away.last = Some(now);
        self.away_ahead();
        for d in 0..2 {
            let deck = self.engine.deck(DeckId::new(d).unwrap());
            let (st, waiting) = (deck.read(), deck.waiting());
            if st.playing && !waiting {
                self.away.decks[d].heard += dt;
                if self.away.decks[d].heard > 10.0 {
                    self.away.failed_in_a_row = 0;
                }
            }
            if let Some(ended) = self.away.decks[d].cut
                && d == self.master
                && st.ended != ended
                && self.player.is_some()
                && self.mix.as_ref().is_none_or(|m| !m.started)
            {
                self.away.decks[d].cut = None;
                self.away.failed_in_a_row += 1;
                if self.away.failed_in_a_row < GIVE_UP
                    && let Some(i) = self.player.as_ref().and_then(|p| p.after(p.at).filter(|&i| i != p.at))
                {
                    self.play_at(i);
                }
                continue;
            }
            if !self.slots[d].record.away() {
                continue;
            }
            let (heard, on) = (self.away.decks[d].heard, &mut self.away.decks[d]);
            if heard >= KNOWN_AFTER && !std::mem::replace(&mut on.known, true) {
                let r = self.slots[d].record.clone();
                self.away_know(&r);
                self.away_beats(d);
            }
            if heard >= KEPT_AFTER && self.slots[d].record.id > 0 && !self.away.decks[d].kept {
                self.away.decks[d].kept = true;
                self.away_keep(d);
            }
        }
    }

    /// The song after the one waiting on the other deck fetched whole, once both decks' are
    /// in: a skip or two on finds its sound here.
    fn away_ahead(&mut self) {
        let next = self.player.as_ref().and_then(|p| p.after(p.at).and_then(|i| p.after(i).filter(|&j| j != p.at && j != i))).map(|j| &self.player.as_ref().unwrap().list[j]);
        let Some(r) = next else {
            if let Some((_, stop)) = self.away.ahead.take() {
                stop.store(true, Ordering::Relaxed);
            }
            return;
        };
        if self.away.ahead.as_ref().is_some_and(|a| a.0 == r.id) || self.slots.iter().any(|s| s.loader.as_ref().is_some_and(|l| !l.is_finished())) {
            return;
        }
        let (id, audio, house) = (r.id, r.audio.clone(), self.house.clone());
        let stop: Arc<AtomicBool> = Arc::default();
        if let Some((_, was)) = self.away.ahead.replace((id, stop.clone())) {
            was.store(true, Ordering::Relaxed);
        }
        thread::spawn(move || {
            let sound = match (audio, house) {
                (Audio::House { id }, Some(h)) => h.sound(id).ok(),
                (Audio::Away { video: Some(v), .. }, _) => tube::sound(&v, address).ok(),
                _ => None,
            };
            // (held while it comes: let go of, it stops)
            if let Some(Sound::Coming(g)) = sound {
                while g.ended().is_none() && !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        });
    }

    /// A song the pointer rests on, or picked: where its sound is, asked now, so a click
    /// finds it known. Nothing is fetched.
    pub fn away_look(&self, r: &Record) {
        let Audio::Away { video: Some(v), .. } = &r.audio else { return };
        if self.away.looking.load(Ordering::Relaxed) >= 2 || tube::file(v).is_some_and(|f| f.exists()) {
            return;
        }
        let (v, looking) = (v.clone(), self.away.looking.clone());
        looking.fetch_add(1, Ordering::Relaxed);
        thread::spawn(move || {
            let _ = tube::address(&v);
            looking.fetch_sub(1, Ordering::Relaxed);
        });
    }

    /// The song on deck `d` handed in to the house: the file streamed, once whole.
    fn away_keep(&mut self, d: usize) {
        let r = &self.slots[d].record;
        let (Audio::Away { video, .. }, Some(house)) = (&r.audio, self.house.clone()) else { return };
        if std::env::var_os("WETOWL_NO_REPORT").is_some() {
            return;
        }
        let (id, video) = (r.id, video.clone());
        let lufs = crate::autogain::key(r).and_then(|k| self.auto_gain.measured(&k));
        thread::spawn(move || {
            let handed = video.as_deref().and_then(|v| {
                let file = tube::file(v)?;
                let from = Instant::now();
                while !file.exists() && from.elapsed() < Duration::from_secs(120) {
                    thread::sleep(Duration::from_secs(1));
                }
                fetch::hand_in(&house, id, v, &file, lufs).map_err(|e| eprintln!("handing in {id}: {e}")).ok()
            });
            // not from here: the house's own pool fetches it, next in line
            if handed != Some(true) {
                let _ = house.promote(&[id]);
            }
            tube::trim(CAP);
        });
    }

    /// The analysis of the away song on deck `d`, asked for until the house has made it (it
    /// has the song a while after this computer): its beats come on the deck as it plays.
    fn away_beats(&mut self, d: usize) {
        let Some(house) = self.house.clone() else { return };
        let (tx, turn, stop) = (self.done_tx.clone(), self.load_gen[d], self.away.decks[d].stop.clone());
        let r = self.slots[d].record.clone();
        let Audio::Away { found, .. } = r.audio else { return };
        thread::spawn(move || {
            // (its number: told a moment ago, so this only reads it back)
            let mut id = r.id;
            let from = Instant::now();
            while from.elapsed() < Duration::from_secs(300) && !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(5));
                if id <= 0 {
                    if std::env::var_os("WETOWL_NO_REPORT").is_some() {
                        return;
                    }
                    match found.as_ref().map(|f| house.add_found(f)) {
                        Some(Ok(t)) => id = t.id,
                        _ => continue,
                    }
                }
                let Ok(t) = house.track(id) else { continue };
                if t.state == "failed" {
                    return;
                }
                if t.ready()
                    && let Ok(a) = library::analyse(&house, id)
                {
                    let _ = tx.send(Done::Arrived { slot: d, turn, track: Box::new(t), analysed: Box::new(a) });
                    return;
                }
            }
        });
    }

    /// The song on deck `slot` is on the house now, with its analysis: a record like any
    /// other from here (its stems too).
    pub(crate) fn away_arrived(&mut self, slot: usize, t: &Track) {
        // the file streamed is the one the house has: not downloaded again
        if let Audio::Away { video: Some(v), .. } = &self.slots[slot].record.audio {
            tube::keep_as(v, t.id);
        }
        self.renamed(t.id, t);
        self.ask_stems(slot, true);
    }

    /// The sound of the record on `slot` broke off, or never came.
    pub(crate) fn away_cut(&mut self, slot: usize, why: &str) {
        if slot == self.master && self.player.is_some() {
            self.queue_note = Some(format!("“{}” would not play: {why}", self.slots[slot].record.title));
        }
        let deck = self.engine.deck(DeckId::new(slot).unwrap());
        let sounded = self.slots[slot].wave.lock().unwrap().seconds() > 1.0;
        let ended = deck.read().ended;
        if slot == self.master {
            // (nothing of it at all: the deck stands, and the list goes on at once)
            if !sounded {
                deck.play(false);
            }
            self.away.decks[slot].cut = Some(if sounded { ended } else { ended - 1 });
        } else if !sounded
            && self.player.is_some()
            && self.away.failed_in_a_row < GIVE_UP
        {
            // the one waiting: the list goes on without it
            self.away.failed_in_a_row += 1;
            let id = self.slots[slot].record.id;
            if let Some(p) = self.player.as_mut() {
                for r in p.list.iter_mut().filter(|r| r.id == id) {
                    r.audio = Audio::None;
                }
            }
            self.list_changed();
        }
    }

    /// Whether deck `d`'s record is waited for: told to play, its sound not in that far.
    pub fn waits_for_sound(&self, d: usize) -> bool {
        self.engine.deck(DeckId::new(d).unwrap()).waiting()
    }
}

/// `r` as the house knows it. What only this computer knows of it is kept.
fn known_as(r: &Record, t: &Track) -> Record {
    let mut n = Record::from_house(t);
    if let (Audio::Away { video, .. }, Audio::Away { video: was, .. }) = (&mut n.audio, &r.audio)
        && video.is_none()
    {
        *video = was.clone();
    }
    if n.seconds == 0 {
        n.seconds = r.seconds;
    }
    if !n.cover && r.cover {
        n.cover = true;
    }
    n.cover_rgb = n.cover_rgb.or(r.cover_rgb);
    n.tags = Tags { outside: false, cover_url: r.tags.cover_url.clone(), album: if n.tags.album.is_empty() { r.tags.album.clone() } else { n.tags.album }, ..r.tags.clone() };
    if !r.key.is_empty() {
        n.key = r.key.clone();
    }
    if n.bpm <= 0.0 {
        n.bpm = r.bpm;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(place: &str, id: &str) -> Found {
        serde_json::from_value(serde_json::json!({ "kind": "song", "place": place, "id": id, "title": "Song", "subtitle": "Someone · Album", "duration_ms": 200_000, "cover_url": "https://x/y.jpg" })).unwrap()
    }

    #[test]
    fn a_found_song_is_a_record_that_plays() {
        let r = Record::from_found(&found("ytmusic", "dQw4w9WgXcQ"));
        assert!(r.playable() && r.away() && r.tags.outside && r.cover);
        assert_eq!((r.artist.as_str(), r.seconds), ("Someone", 200));
        assert!(r.id < -999 && r.id > -(1 << 32), "clear of the synth's and the sticks': {}", r.id);
        assert_eq!(r.id, Record::from_found(&found("ytmusic", "dQw4w9WgXcQ")).id);
        assert_ne!(r.id, Record::from_found(&found("ytmusic", "dQw4w9WgXcR")).id);
        assert!(matches!(&r.audio, Audio::Away { video: Some(v), .. } if v == "dQw4w9WgXcQ"));
        // one of another place's: no video, the house's to fetch
        assert!(matches!(Record::from_found(&found("soundcloud", "12345678901")).audio, Audio::Away { video: None, .. }));
        let mut gone = found("bandcamp", "x");
        gone.unavailable = Some("only once bought".into());
        assert!(!Record::from_found(&gone).playable());
    }

    #[test]
    fn known_by_the_house_it_keeps_its_video() {
        let r = Record::from_found(&found("ytmusic", "dQw4w9WgXcQ"));
        let t: Track = serde_json::from_value(serde_json::json!({ "id": 77, "title": "Song", "state": "pending" })).unwrap();
        let k = known_as(&r, &t);
        assert_eq!((k.id, k.seconds, k.tags.outside), (77, 200, false));
        assert!(matches!(&k.audio, Audio::Away { video: Some(v), .. } if v == "dQw4w9WgXcQ") && k.cover);
        let t: Track = serde_json::from_value(serde_json::json!({ "id": 77, "title": "Song", "state": "ready" })).unwrap();
        assert_eq!(known_as(&k, &t).audio, Audio::House { id: 77 });
    }
}
