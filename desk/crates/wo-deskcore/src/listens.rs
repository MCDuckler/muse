//! What the room heard, told to the house (POST /listens): the house's recommendations learn
//! what somebody likes from what they play through and what they skip, and until this the
//! desktop played hours a day without a word of it reaching them — only the phones said.
//!
//! A deck's house record is counted while the room hears it (playing, its fader up through
//! the crossfader), from when it went on the deck until it comes off or another goes on.
//! Then one listen: how long it was heard, whether it was heard through (to near its end),
//! when it began, and what put it on — the list playing in order and where in it, or the
//! booth (the Auto DJ's own choice, or a hand's), whose short plays the house does not hold
//! against a record. A record heard for less than [LEAST] is not a listen at all (a deck
//! loaded and changed, a preview).
//!
//! Sent off the frame's thread; what could not be sent (no network, signed out) waits in a
//! file beside the Desk's other files and goes with the next one.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wo_engine::DeckId;
use wo_house::Listen;

use crate::Desk;
use crate::records::{Audio, Record};

/// Heard for less than this, it was not a listen.
pub const LEAST: f64 = 2.0;
/// Heard to within this of its end (or this share of it), it was heard through.
const NEAR_END: f64 = 20.0;
const THROUGH: f64 = 0.9;
/// The room hears a deck from this level up (its fader squared through the crossfader).
const HEARD_FROM: f32 = 0.05;
/// What waits to be sent is kept to this many (the oldest go).
const WAITING_MOST: usize = 500;

/// What put a list on, as the house names it: `playlist` and its id, `album` and its name, a
/// `station` and its id, `home` and the section, ...
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub kind: String,
    pub id: Option<String>,
}

impl Source {
    pub fn new(kind: &str, id: Option<impl ToString>) -> Source {
        Source { kind: kind.to_owned(), id: id.map(|i| i.to_string()) }
    }
}

/// One deck's record being heard.
#[derive(Clone, Debug)]
struct Play {
    record: Record,
    load: u64,
    began: f64,
    heard: f64,
    furthest: f64,
    length: f64,
    source: Option<Source>,
    position: Option<usize>,
}

#[derive(Default)]
pub struct Listens {
    plays: [Option<Play>; 2],
    last: Option<Instant>,
    /// Sent and not yet answered, or not sent: shared with the sending thread.
    waiting: Arc<Mutex<Vec<Listen>>>,
    sending: Arc<Mutex<bool>>,
    loaded: bool,
    /// Where what waits is kept (tests: their own; else beside the Desk's other files).
    path: Option<PathBuf>,
    /// When what waits was last tried without a new listen to carry it.
    tried: Option<Instant>,
}

/// What waits (kept from a session without network, say) is tried again this often.
const RETRY_S: u64 = 60;

fn file() -> Option<PathBuf> {
    wo_house::folders::config().map(|d| d.join("wetowl-desk").join("listens-waiting.json"))
}

fn keep(f: Option<&PathBuf>, waiting: &[Listen]) {
    let Some(f) = f else { return };
    if waiting.is_empty() {
        let _ = std::fs::remove_file(f);
        return;
    }
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(b) = serde_json::to_vec(waiting) {
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, f);
        }
    }
}

/// A house record's id (the house's are positive; a stick's and the synth's are not).
fn house_id(r: &Record) -> Option<i64> {
    (r.id > 0 && matches!(r.audio, Audio::House { .. } | Audio::File { .. } | Audio::Away { .. })).then_some(r.id)
}

/// Whether hearing `r` counts: a house record, or one that will be by the time it ends.
fn counts(r: &Record) -> bool {
    house_id(r).is_some() || r.away()
}

fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

impl Play {
    fn listen(&self) -> Option<Listen> {
        let id = house_id(&self.record)?;
        if self.heard < LEAST {
            return None;
        }
        // to near its end, and heard for a good part of it: a jump to the last seconds is not
        // a record heard through
        let enough = self.heard >= (self.length * 0.5).min(60.0);
        let through = self.length > 0.0 && enough && (self.furthest >= self.length * THROUGH || self.furthest >= self.length - NEAR_END);
        Some(Listen {
            track_id: id,
            ms_played: (self.heard * 1000.0).round() as i64,
            completed: through,
            started_at: self.began,
            source: self.source.as_ref().map(|s| s.kind.clone()),
            source_id: self.source.as_ref().and_then(|s| s.id.clone()),
            position: self.position,
        })
    }
}

/// What one deck is this frame, as the counting needs it.
pub(crate) struct DeckNow<'a> {
    pub record: &'a Record,
    pub load: u64,
    pub heard: bool,
    pub position: f64,
    pub length: f64,
    pub source: Option<Source>,
    pub list_at: Option<usize>,
}

impl Listens {
    /// The records being counted (one gets its house's number while it plays).
    pub(crate) fn records(&mut self) -> impl Iterator<Item = &mut Record> {
        self.plays.iter_mut().flatten().map(|p| &mut p.record)
    }

    fn path(&mut self) -> Option<PathBuf> {
        if self.path.is_none() {
            self.path = file();
        }
        self.path.clone()
    }

    /// What waited from before, read once.
    fn load_waiting(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let kept: Vec<Listen> = self.path().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if !kept.is_empty() {
            self.waiting.lock().unwrap().extend(kept);
        }
    }

    /// Each frame: `decks` counted for `dt` seconds; a play that ended is put to be sent.
    /// Returns the listens that ended now (for tests; the Desk sends what waits).
    pub(crate) fn tick_by(&mut self, dt: f64, decks: [DeckNow<'_>; 2]) -> Vec<Listen> {
        let mut ended = vec![];
        for (d, now) in decks.into_iter().enumerate() {
            let same = self.plays[d].as_ref().is_some_and(|p| p.load == now.load && p.record.id == now.record.id);
            if !same {
                if let Some(l) = self.plays[d].take().and_then(|p| p.listen()) {
                    ended.push(l);
                }
                if counts(now.record) {
                    self.plays[d] = Some(Play {
                        record: now.record.clone(),
                        load: now.load,
                        began: 0.0,
                        heard: 0.0,
                        furthest: 0.0,
                        length: now.length,
                        source: now.source.clone(),
                        position: now.list_at,
                    });
                }
            }
            let Some(p) = self.plays[d].as_mut() else { continue };
            if now.length > 0.0 {
                p.length = now.length;
            }
            if now.heard {
                if p.heard == 0.0 {
                    // began when the room first heard it, and what was playing then put it on
                    p.began = now_secs() - dt;
                    p.source = now.source.clone();
                    p.position = now.list_at;
                }
                p.heard += dt;
                p.furthest = p.furthest.max(now.position);
            }
        }
        ended
    }

    /// Whatever is being heard, ended now (the Desk closing): each a listen to send.
    pub(crate) fn finish(&mut self) -> Vec<Listen> {
        self.plays.iter_mut().filter_map(|p| p.take().and_then(|p| p.listen())).collect()
    }

    /// `ended` waits with the rest; all of it goes to the house on a thread of its own, if
    /// signed in and none is on its way. What it would not take for a reason of its own
    /// (a record it no longer has) is let go; what did not get there waits.
    pub(crate) fn send(&mut self, ended: Vec<Listen>, house: Option<&wo_house::House>) {
        // WETOWL_NO_REPORT: a test on a copy of a real account reads, never writes
        if std::env::var_os("WETOWL_NO_REPORT").is_some() {
            return;
        }
        self.load_waiting();
        let path = self.path();
        let pending = {
            let mut w = self.waiting.lock().unwrap();
            w.extend(ended.iter().cloned());
            let over = w.len().saturating_sub(WAITING_MOST);
            w.drain(..over);
            if !ended.is_empty() {
                keep(path.as_ref(), &w);
            }
            !w.is_empty()
        };
        let Some(house) = house.cloned() else { return };
        if !pending || std::mem::replace(&mut *self.sending.lock().unwrap(), true) {
            return;
        }
        let (waiting, sending) = (self.waiting.clone(), self.sending.clone());
        std::thread::spawn(move || {
            loop {
                let Some(next) = waiting.lock().unwrap().first().cloned() else { break };
                match house.listen(&next) {
                    Ok(()) | Err(wo_house::Error::Said(..)) => {
                        let mut w = waiting.lock().unwrap();
                        if w.first() == Some(&next) {
                            w.remove(0);
                        }
                        keep(path.as_ref(), &w);
                    }
                    Err(_) => break,
                }
            }
            *sending.lock().unwrap() = false;
        });
    }
}

impl Desk {
    /// The list playing in order is named by what put it on (a playlist, an album, a
    /// station, the cover's picks): its listens say so. Set after [Desk::play_list].
    pub fn set_list_source(&mut self, source: Source) {
        if let Some(p) = self.player.as_mut() {
            p.source = Some(source);
        }
    }

    /// How loud the room hears deck `d`, 0..1 (its fader through the crossfader's law).
    fn heard_level(&self, d: usize) -> f32 {
        let (ga, gb) = self.crossfader_gains();
        let f = self.slots[d].fader;
        (f * f * if d == 0 { ga } else { gb }).clamp(0.0, 1.0)
    }

    /// Counts what the room hears and sends what ended. Following rekordbox the decks are
    /// rekordbox's, and so is the diary.
    pub(crate) fn listens_tick(&mut self) {
        let now = Instant::now();
        let dt = self.listens.last.map_or(0.0, |l| now.duration_since(l).as_secs_f64()).min(1.0);
        self.listens.last = Some(now);
        if self.follow.is_some() {
            return;
        }
        // (the counting is taken out while the decks are read: they borrow the Desk)
        let mut counting = std::mem::take(&mut self.listens);
        // what put each deck's record on: the list playing in order (and where in it), else
        // the booth — the Auto DJ's choice, or a hand's
        let list = self.player.as_ref().map(|p| {
            let src = p.source.clone().unwrap_or_else(|| Source::new("player", None::<String>));
            (src, p.list.iter().map(|r| r.id).collect::<Vec<_>>())
        });
        let booth = Source::new(if self.auto { "autodj" } else { "booth" }, None::<String>);
        let deck = |d: usize| {
            let st = self.engine.deck(DeckId::new(d).unwrap());
            let (playing, position) = (st.read().playing, st.position());
            let record = &self.slots[d].record;
            let (source, list_at) = match &list {
                Some((src, ids)) => match ids.iter().position(|&i| i == record.id) {
                    Some(i) => (Some(src.clone()), Some(i)),
                    None => (Some(booth.clone()), None),
                },
                None => (Some(booth.clone()), None),
            };
            DeckNow {
                record,
                load: self.load_gen[d],
                heard: playing && record.playable() && self.heard_level(d) >= HEARD_FROM,
                position,
                length: self.slots[d].timing.duration.max(record.seconds as f64),
                source,
                list_at,
            }
        };
        let ended = counting.tick_by(dt, [deck(0), deck(1)]);
        self.listens = counting;
        let retry = self.listens.tried.is_none_or(|t| t.elapsed().as_secs() >= RETRY_S);
        if !ended.is_empty() || (retry && self.house.is_some()) {
            self.listens.tried = Some(now);
            self.listens.send(ended, self.house.as_ref());
        }
    }

    /// The Desk closing: what is being heard ends here, and goes (or waits in the file).
    pub fn listens_close(&mut self) {
        let ended = self.listens.finish();
        self.listens.send(ended, self.house.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(id: i64, seconds: u32) -> Record {
        let mut r = crate::records::synth_rows()[0].clone();
        r.id = id;
        r.seconds = seconds;
        r.audio = Audio::House { id };
        r
    }

    fn now<'a>(r: &'a Record, load: u64, heard: bool, position: f64) -> DeckNow<'a> {
        DeckNow { record: r, load, heard, position, length: r.seconds as f64, source: Some(Source::new("playlist", Some(7))), list_at: Some(2) }
    }

    fn run(l: &mut Listens, secs: f64, a: (&Record, u64, bool), b: (&Record, u64, bool), from: f64) -> Vec<Listen> {
        let mut out = vec![];
        let mut t = from;
        for _ in 0..(secs * 2.0) as usize {
            t += 0.5;
            out.extend(l.tick_by(0.5, [now(a.0, a.1, a.2, t), now(b.0, b.1, b.2, 0.0)]));
        }
        out
    }

    #[test]
    fn a_record_heard_through_is_one_listen_when_it_comes_off() {
        let (a, b, none) = (house(10, 200), house(11, 200), crate::records::synth_rows()[1].clone());
        let mut l = Listens::default();
        assert!(run(&mut l, 190.0, (&a, 1, true), (&none, 1, false), 0.0).is_empty(), "still on: nothing yet");
        let ended = run(&mut l, 1.0, (&b, 2, true), (&none, 1, false), 0.0);
        assert_eq!(ended.len(), 1);
        let x = &ended[0];
        assert_eq!((x.track_id, x.completed), (10, true));
        assert!((x.ms_played - 190_000).abs() <= 500, "{}", x.ms_played);
        assert_eq!((x.source.as_deref(), x.source_id.as_deref(), x.position), (Some("playlist"), Some("7"), Some(2)));
        assert!(x.started_at > 1.0e9);
    }

    #[test]
    fn a_skip_is_a_short_listen_and_a_glance_is_none() {
        let (a, b, c, none) = (house(10, 200), house(11, 200), house(12, 200), crate::records::synth_rows()[1].clone());
        let mut l = Listens::default();
        run(&mut l, 8.0, (&a, 1, true), (&none, 1, false), 0.0);
        let skip = run(&mut l, 1.0, (&b, 2, true), (&none, 1, false), 0.0);
        assert_eq!(skip.len(), 1);
        assert!(!skip[0].completed && skip[0].ms_played < 30_000);
        let glance = run(&mut l, 1.0, (&c, 3, true), (&none, 1, false), 0.0);
        assert!(glance.is_empty(), "heard a second and a half: not a listen");
    }

    #[test]
    fn a_jump_to_the_end_is_not_heard_through() {
        let (a, b, none) = (house(10, 200), house(11, 200), crate::records::synth_rows()[1].clone());
        let mut l = Listens::default();
        run(&mut l, 10.0, (&a, 1, true), (&none, 1, false), 185.0);
        let ended = run(&mut l, 1.0, (&b, 2, true), (&none, 1, false), 0.0);
        assert!(!ended[0].completed, "ten seconds from 185 s on: not heard through");
    }

    #[test]
    fn only_what_the_room_hears_counts_and_only_house_records() {
        let (a, b) = (house(10, 200), house(11, 200));
        let synth = crate::records::synth_rows()[0].clone();
        let mut l = Listens::default();
        // a deck in the headphones only (not heard) for a minute: nothing
        run(&mut l, 60.0, (&synth, 1, true), (&a, 1, false), 0.0);
        assert!(l.finish().is_empty());
        run(&mut l, 30.0, (&synth, 1, true), (&b, 1, false), 0.0);
        assert!(l.finish().is_empty(), "the synth's records are not the house's");
    }

    #[test]
    fn what_could_not_be_sent_waits_in_the_file() {
        let dir = std::env::temp_dir().join(format!("wo-listens-{}", std::process::id()));
        let path = dir.join("waiting.json");
        let mut l = Listens { path: Some(path.clone()), ..Default::default() };
        let one = Listen { track_id: 5, ms_played: 100_000, completed: true, started_at: 1.7e9, source: None, source_id: None, position: None };
        l.send(vec![one.clone()], None);
        let kept: Vec<Listen> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept, vec![one.clone()]);
        let mut again = Listens { path: Some(path), ..Default::default() };
        again.send(vec![], None);
        assert_eq!(*again.waiting.lock().unwrap(), vec![one], "read back after a restart");
        let _ = std::fs::remove_dir_all(dir);
    }
}
