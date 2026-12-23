//! PLAY IN ORDER: a playlist (or any shelf) played as a plain player would — each record
//! whole, one after the other in the list's order, a short crossfade at the end of each
//! and nothing else (no planner, no beatmatch, no bands, loops or the booth's sounds).
//! The decks, the waveforms and the show go on as ever: it is the Auto DJ with its
//! hands off.
//!
//! The Auto DJ IN ORDER is the same with the queue for its list: the queue played top to
//! bottom as it stands (records queued later join its end), each record whole, faded
//! out as the next fades in over the fade a hand set, no beat sync; the queue done, it
//! plays nothing new.
use wo_booth::Transition;
use wo_engine::DeckId;

use crate::autodj::LogKind;
use crate::library::Shelf;
use crate::records::Record;
use crate::listen_queue::{Bound, Op, Origin, Row};
use crate::Desk;

/// The crossfade between two records, seconds, until a hand sets it.
pub const FADE: f64 = 6.0;
/// The crossfade's reach, seconds.
pub const FADE_RANGE: (f64, f64) = (1.0, 30.0);
/// Into a record that stops dead (a cold end): next to nothing.
const COLD: f64 = 0.4;
/// Back within the first seconds of a record goes to the one before; later, to its start.
const BACK_RESTARTS: f64 = 4.0;

/// Repeat, as a music player's: off, the whole list, the record playing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// The list being played.
#[derive(Clone, Debug)]
pub(crate) struct Player {
    pub name: String,
    pub list: Vec<Record>,
    /// The record on the master's place in the list.
    pub at: usize,
    /// The crossfade between records, seconds (0: straight on, gapless).
    pub fade: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The list as given, while shuffled (to go back to).
    pub orig: Vec<Record>,
    /// What put it on (a playlist, an album, a station), for the house's listens.
    pub source: Option<crate::listens::Source>,
    /// Each record's row facts (the house's name for it, what put it there), beside `list`.
    pub rows: Vec<Row>,
    /// `rows` as given, while shuffled.
    pub orig_rows: Vec<Row>,
    /// The list's turn (an answer from the house for an older list is not this one's).
    pub turn: u64,
    /// To be kept on the house as a queue once it has a number for every song on it.
    pub to_bind: bool,
    /// The house's queue it is kept on (none: here only).
    pub bound: Option<Bound>,
}

impl Player {
    pub(crate) fn new(name: String, list: Vec<Record>, rows: Vec<Row>, at: usize, fade: f64, turn: u64, bound: Option<Bound>) -> Player {
        let mut p = Player { name, list, at, fade, shuffle: false, repeat: Repeat::Off, orig: Vec::new(), source: None, rows, orig_rows: Vec::new(), turn, to_bind: false, bound };
        p.rows.resize(p.list.len(), Row::default());
        p
    }

    /// Where a Play Next goes: after the record playing and the Play Nexts already there.
    fn next_slot(&self) -> usize {
        let mut i = self.at + 1;
        while i < self.list.len() && self.rows.get(i).is_some_and(|r| r.origin == Origin::Next) {
            i += 1;
        }
        i.min(self.list.len())
    }

    /// The whole list's record ids, where the house has them all and the list is the
    /// whole queue (else none: the house is told by row instead).
    fn whole_ids(&self) -> Option<Vec<i64>> {
        let b = self.bound.as_ref()?;
        if !b.whole(self.list.len()) {
            return None;
        }
        crate::listen_queue::house_ids(&self.list)
    }
}

/// A stable shuffle (xorshift, seeded by the clock): no dependency for a coin.
fn shuffled<T>(mut v: Vec<T>) -> Vec<T> {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
    v
}

/// The record the room hears and where, at a wall-clock moment ([Desk::timeline]).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Timeline {
    pub facts: wo_show::deck::RecordFacts,
    pub playing: bool,
    /// Source ms heard at `at_ms` (ms since the Unix epoch), and source seconds a second.
    pub heard_ms: f64,
    pub rate: f64,
    pub at_ms: f64,
    /// Counts the deck's jumps (seek, loop wrap, cue): a change means re-anchor.
    pub moves: i64,
}

/// The list playing, for the window.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub name: String,
    /// The one playing, 0-based, and how many.
    pub at: usize,
    pub len: usize,
    /// The record after this one (none: this is the last).
    pub next: Option<Record>,
    /// The record playing, whether it plays (not paused), where in it and how long it is.
    pub record: Record,
    pub playing: bool,
    /// It plays, but its sound is still on its way (held until it is in).
    pub waiting: bool,
    pub position: f64,
    pub length: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub fade: f64,
    /// Up next: (index in the list, record), in the order they will play.
    pub upcoming: Vec<(usize, Record)>,
    /// The ones before it in the list, nearest first (eight at most).
    pub previous: Vec<(usize, Record)>,
    /// Not a list: the booth mixing on its own ([Desk::booth_view]). `upcoming` is then the
    /// record waiting on the other deck (index [ON_DECK]) and the hand queue (its indices).
    pub booth: bool,
    /// What put each of `upcoming` there (Play Next, a station, the list).
    pub origins: Vec<Origin>,
    /// The house's queue it is kept on (none: here only), whether it tops up from a
    /// station, and how long the whole queue is (a long one comes in slices).
    pub queue: Option<i64>,
    pub station: bool,
    pub total: usize,
}

/// [PlayerView::upcoming]'s index for the record already waiting on the other deck.
pub const ON_DECK: usize = usize::MAX;

impl Player {
    /// The first playable record after `i` (with repeat: the same one, or round again).
    pub(crate) fn after(&self, i: usize) -> Option<usize> {
        if self.repeat == Repeat::One && self.list.get(i).is_some_and(|r| r.playable()) {
            return Some(i);
        }
        let later = (i + 1..self.list.len()).find(|&j| self.list[j].playable());
        if later.is_none() && self.repeat == Repeat::All {
            return (0..=i.min(self.list.len().saturating_sub(1))).find(|&j| self.list[j].playable());
        }
        later
    }

    fn before(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|&j| self.list[j].playable())
    }
}

impl Desk {
    /// The Auto DJ moves plainly: a list playing in order, or the queue in order.
    pub(crate) fn plain_mode(&self) -> bool {
        self.player.is_some() || self.in_order
    }

    /// The Auto DJ in order (the queue top to bottom, faded, no sync), or choosing and
    /// mixing for itself.
    pub fn in_order(&self) -> bool {
        self.in_order
    }

    pub fn set_in_order(&mut self, on: bool) {
        if on == self.in_order {
            return;
        }
        self.in_order = on;
        self.changes += 1;
        // a move not begun yet is planned again, the new way
        let to = 1 - self.master;
        let parked = self.mix.as_ref().is_none_or(|m| !m.started) && !self.engine.deck(DeckId::new(to).unwrap()).read().playing;
        if parked {
            self.mix = None;
        }
        if on {
            self.note(LogKind::Plan, format!("In order: the queue top to bottom, a {:.0} s fade between, no sync", self.fade_secs));
            self.set.playing = false;
            // the record waiting was the Auto DJ's own choice: the queue's first instead
            if self.player.is_none() && parked && !self.mind.by_hand[to] && !self.hand_queue.is_empty() {
                if let Some(r) = self.queued_next() {
                    self.load(to, r);
                }
            }
        } else {
            self.note(LogKind::Plan, "Mixing again: in step, the Auto DJ's own moves");
        }
    }

    /// The fade between records in order, seconds.
    pub fn fade_secs(&self) -> f64 {
        self.fade_secs
    }

    pub fn set_fade_secs(&mut self, s: f64) {
        self.fade_secs = s.clamp(FADE_RANGE.0, FADE_RANGE.1);
        self.changes += 1;
    }

    /// The shelf open played in order from the record `from` (none: its first), on now.
    pub fn play_shelf(&mut self, from: Option<i64>) {
        let name = match &self.library.shelf {
            Shelf::Playlist { name, .. } | Shelf::Usb { playlist: Some((_, name)), .. } => name.clone(),
            Shelf::Usb { stick, .. } => stick.clone(),
            Shelf::Search(q) => format!("“{q}”"),
            Shelf::All => "the library".to_owned(),
            _ => "the shelf".to_owned(),
        };
        let list: Vec<Record> = self.shelf_rows().to_vec();
        let start = from.and_then(|id| list.iter().position(|r| r.id == id)).unwrap_or(0);
        self.play_list(name, list, start);
    }

    /// `list` played in order from `start`: its record on the master deck from its start,
    /// the next waiting on the other, the Auto DJ on and plain.
    pub fn play_list(&mut self, name: String, list: Vec<Record>, start: usize) {
        let fade = self.player.as_ref().map(|p| p.fade).unwrap_or(self.listen_fade);
        let list = list.iter().map(|r| self.as_known(r)).collect();
        let mut p = Player::new(name, list, vec![], start, fade, 0, None);
        let Some(first) = (start..p.list.len()).find(|&j| p.list[j].playable()) else { return };
        p.at = first;
        let n = p.list.len();
        self.note(LogKind::Plan, format!("Playing {} in order, from {} ({}/{n})", p.name, p.list[first].title, first + 1));
        self.player = Some(p);
        self.set.playing = false;
        self.auto = true;
        self.play_at(first);
        self.bind_list();
    }

    /// The list playing in order handed to the Auto DJ: what was still to come of it at the
    /// head of the queue (before what was queued), mixed from now (beatmatched, its own
    /// moves) instead of plainly faded. Nothing heard changes.
    pub fn mix_list(&mut self) {
        let Some(p) = self.player.take() else { return };
        let on: Vec<i64> = self.slots.iter().map(|s| s.record.id).collect();
        let mut q: Vec<Record> = vec![];
        let mut i = p.at;
        while let Some(j) = p.after(i) {
            if j == p.at || q.len() >= p.list.len() {
                break;
            }
            let r = &p.list[j];
            if r.playable() && !on.contains(&r.id) && !q.iter().any(|x| x.id == r.id) {
                q.push(r.clone());
            }
            i = j;
        }
        let n = q.len();
        for r in std::mem::take(&mut self.hand_queue) {
            if !q.iter().any(|x| x.id == r.id) {
                q.push(r);
            }
        }
        self.hand_queue = q;
        // the plain fade planned for the list, not begun: planned again, mixed this time
        let to = 1 - self.master;
        if self.mix.as_ref().is_none_or(|m| !m.started) && !self.engine.deck(DeckId::new(to).unwrap()).read().playing {
            self.mix = None;
        }
        self.note(LogKind::Hand, format!("Mixing {}: {n} records queued", p.name));
        self.set_auto(true);
        self.queue_shown();
    }

    /// Back to the Auto DJ choosing (and mixing) for itself.
    pub fn stop_list(&mut self) {
        if let Some(p) = self.player.take() {
            self.note(LogKind::Plan, format!("{} let go of: the Auto DJ mixes again", p.name));
            // the record waiting was the list's; a choice of its own goes there
            let to = 1 - self.master;
            if self.mix.as_ref().is_none_or(|m| !m.started) && !self.engine.deck(DeckId::new(to).unwrap()).read().playing {
                self.mix = None;
                let next = self.take_next();
                self.load(to, next);
            }
        }
    }

    /// The next record now: a quick crossfade into it where it is ready, else straight.
    pub fn list_next(&mut self) {
        let Some(p) = self.player.as_ref() else { return };
        let Some(i) = p.after(p.at) else { return };
        if let Some(m) = self.mix.as_ref().filter(|m| !m.started) {
            let heard = self.engine.deck(DeckId::new(m.from).unwrap()).position();
            if let Some(m) = self.mix.as_mut() {
                m.out = heard + 2.0 * crate::LEAD;
            }
            return;
        }
        if self.mix.is_none() {
            self.play_at(i);
        }
    }

    /// Back: to the start of the record playing, or (within its first seconds) the one before.
    pub fn list_back(&mut self) {
        self.settle_list_mix();
        let Some(p) = self.player.as_ref() else { return };
        let heard = self.engine.deck(DeckId::new(self.master).unwrap()).position();
        let to = if heard > BACK_RESTARTS { Some(p.at) } else { p.before(p.at) };
        if let Some(i) = to {
            self.play_at(i);
        }
    }

    /// The list's record `i` played now from its start on the master deck, the one after
    /// it waiting on the other; whatever was mixing stopped.
    pub fn play_at(&mut self, i: usize) {
        let Some(p) = self.player.as_mut() else { return };
        let Some(rec) = p.list.get(i).cloned() else { return };
        p.at = i;
        let next = p.after(i).map(|j| p.list[j].clone());
        self.mix = None;
        self.full_law = false;
        let (m, o) = (self.master, 1 - self.master);
        self.engine.deck(DeckId::new(o).unwrap()).play(false);
        self.plain(m);
        self.plain(o);
        self.set_crossfader(if m == 0 { 0.0 } else { 1.0 });
        self.load(m, rec);
        self.engine.deck(DeckId::new(m).unwrap()).play(true);
        if let Some(next) = next {
            self.load(o, next);
        }
        self.apply_levels();
        self.changes += 1;
    }

    /// The list's next record, for the deck just freed (none: the list is done).
    /// In order without a list: the queue's next, taken off it (none: the queue is done).
    pub(crate) fn list_next_record(&mut self) -> Option<Option<Record>> {
        if self.player.is_none() && self.in_order {
            return Some(self.queued_next());
        }
        let p = self.player.as_mut()?;
        let on = self.slots[self.master].record.id;
        // where the record now playing is in the list (a hand may have put another on)
        if let Some(j) = p.list.iter().enumerate().skip(p.at).chain(p.list.iter().enumerate().take(p.at)).find(|(_, r)| r.id == on).map(|(j, _)| j) {
            p.at = j;
        }
        Some(p.after(p.at).map(|j| p.list[j].clone()))
    }

    /// The plain move planned: the master out at its sound's end less the crossfade, the
    /// incoming from its start, not in step. None where there is nothing to play into.
    pub(crate) fn plan_plain(&mut self) -> bool {
        if !self.plain_mode() {
            return false;
        }
        let (from, to) = (self.master, 1 - self.master);
        // the list's next (or one a hand put there; in order, whatever waits: the queue's),
        // and enough of it in to start
        let want = self.player.as_ref().map(|p| p.after(p.at).map(|j| p.list[j].id));
        // in order, the incoming empty (the queue ran out) and a record queued since: on
        let empty = !self.slots[to].record.playable() || self.spent[to];
        if want.is_none()
            && empty
            && !self.engine.deck(DeckId::new(to).unwrap()).read().playing
            && let Some(r) = self.queued_next()
        {
            self.load(to, r);
            return true;
        }
        let rec = &self.slots[to].record;
        if empty || want.is_some_and(|w| w != Some(rec.id) && !self.mind.by_hand[to]) {
            return true;
        }
        let decoded = self.slots[to].wave.lock().unwrap().seconds();
        if decoded < (rec.seconds as f64 - 1.0).clamp(1.0, 8.0) {
            return true;
        }
        let fd = self.engine.deck(DeckId::new(from).unwrap());
        if !fd.read().playing {
            return true;
        }
        let heard = fd.position();
        let (out, length) = self.plain_out(from);
        let bar = self.slots[from].timing.bar().unwrap_or(2.0).max(0.1);
        let bars = ((length / bar).round() as u32).max(1);
        let kind = if length <= COLD { Transition::Cut } else { Transition::Fade };
        let td = self.engine.deck(DeckId::new(to).unwrap());
        td.play(false);
        td.unsync();
        td.seek(0.0);
        let run = crate::transition::Running::new(kind, bars);
        self.mix = Some(crate::Plan {
            from,
            to,
            kind,
            bars,
            out: out.max(heard),
            length,
            in_step: false,
            turn: self.load_gen[to],
            started: false,
            begun: None,
            progress: 0.0,
            run,
            options: vec![],
            why: "in order".into(),
            park: 0.0,
        });
        true
    }

    /// Where the master goes out in order (its sound's end less the crossfade), and the
    /// crossfade's length: the analysis may come after the plan, so asked again each tick.
    pub(crate) fn plain_out(&self, from: usize) -> (f64, f64) {
        let t = &self.slots[from].timing;
        let end = t.sound_end.filter(|&e| e > 1.0).unwrap_or(t.duration.max(self.slots[from].record.seconds as f64));
        // a plain list (Listen) fades by its own length; the Auto DJ in order by its setting
        let fade = self.player.as_ref().map(|p| p.fade).unwrap_or(self.fade_secs);
        let length = if t.ends == "cold" || fade <= COLD { COLD.min(fade.max(0.0)) } else { fade.min(end / 4.0) };
        ((end - length).max(0.0), length)
    }

    /// The list playing, for the window.
    pub fn player(&self) -> Option<PlayerView> {
        let p = self.player.as_ref()?;
        // a crossfade under way shows the incoming: the next in the list, on the other deck
        let into = self.mix.as_ref().filter(|m| m.started).map(|m| m.to);
        let shown = into.unwrap_or(self.master);
        let at = match into {
            Some(_) => p.after(p.at).unwrap_or(p.at),
            None => p.at,
        };
        let d = self.engine.deck(DeckId::new(shown).unwrap());
        let record = self.slots[shown].record.clone();
        let length = self.slots[shown].timing.duration.max(record.seconds as f64);
        Some(PlayerView {
            name: p.name.clone(),
            at,
            len: p.list.len(),
            next: p.after(at).map(|j| p.list[j].clone()),
            record,
            playing: d.read().playing,
            waiting: d.waiting(),
            position: d.position(),
            length,
            shuffle: p.shuffle,
            repeat: p.repeat,
            fade: p.fade,
            upcoming: {
                let mut v = Vec::new();
                let mut i = at;
                while v.len() < 60 {
                    match p.after(i) {
                        Some(j) if j != at && !v.iter().any(|(k, _)| *k == j) => {
                            v.push((j, p.list[j].clone()));
                            i = j;
                        }
                        _ => break,
                    }
                }
                v
            },
            previous: {
                let mut v = Vec::new();
                let mut i = at;
                while v.len() < 8 {
                    match p.before(i) {
                        Some(j) => {
                            v.push((j, p.list[j].clone()));
                            i = j;
                        }
                        None => break,
                    }
                }
                v
            },
            booth: false,
            origins: vec![],
            queue: p.bound.as_ref().map(|b| b.id).filter(|&i| i > 0),
            station: p.bound.as_ref().is_some_and(|b| b.station.is_some()),
            total: p.bound.as_ref().map_or(p.list.len(), |b| b.total.max(p.list.len())),
        })
        .map(|mut v| {
            v.origins = v.upcoming.iter().map(|(i, _)| p.rows.get(*i).map(|r| r.origin).unwrap_or_default()).collect();
            v
        })
    }

    /// The booth mixing by itself (no list in order): what the room hears, the record
    /// waiting on the other deck and the hand queue after it, as a [PlayerView] so the
    /// music player's Now Playing shows it too.
    pub fn booth_view(&self) -> Option<PlayerView> {
        if self.player.is_some() {
            return None;
        }
        let playing = |d: usize| self.slots[d].record.playable() && self.engine.deck(DeckId::new(d).unwrap()).read().playing;
        let other = 1 - self.master.min(1);
        let heard = if playing(self.master) {
            self.master
        } else if playing(other) {
            other
        } else if self.slots[self.master].record.playable() {
            self.master
        } else {
            return None;
        };
        let d = self.engine.deck(DeckId::new(heard).unwrap());
        let record = self.slots[heard].record.clone();
        let length = self.slots[heard].timing.duration.max(record.seconds as f64);
        let mut upcoming = Vec::new();
        let waiting = &self.slots[1 - heard].record;
        if waiting.playable() && waiting.id != record.id && !playing(1 - heard) {
            upcoming.push((ON_DECK, waiting.clone()));
        }
        upcoming.extend(self.hand_queue.iter().cloned().enumerate().filter(|(_, r)| r.id != record.id));
        let name = if self.set.playing { "the set".to_owned() } else if self.auto { "the Auto DJ".to_owned() } else { "the booth".to_owned() };
        Some(PlayerView {
            name,
            at: 0,
            len: upcoming.len() + 1,
            next: upcoming.first().map(|x| x.1.clone()),
            record,
            playing: d.read().playing,
            waiting: d.waiting(),
            position: d.position(),
            length,
            shuffle: false,
            repeat: Repeat::Off,
            fade: self.fade_secs,
            upcoming,
            previous: vec![],
            booth: true,
            origins: vec![],
            queue: None,
            station: false,
            total: 0,
        })
    }

    /// What the room hears, for a desktop that moves with it (Lumen's live wallpaper): the
    /// master's record facts (beats, bars, sections, drops, energy) and where it is heard at a
    /// wall-clock moment, so the other side works the beat out on its own clock.
    pub fn timeline(&self) -> Option<Timeline> {
        // The deck the room hears: the master while it plays (a list in order, the Auto DJ,
        // a set, following rekordbox's lead), else the other deck playing on its own, else a
        // preview out loud; nothing playing, the master standing still.
        let playing = |d: usize| self.slots[d].record.playable() && self.engine.deck(DeckId::new(d).unwrap()).read().playing;
        let other = 1 - self.master.min(1);
        let deck = if playing(self.master) {
            Some(self.master)
        } else if playing(other) {
            Some(other)
        } else {
            None
        };
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
        let at = |d: usize, facts: wo_show::deck::RecordFacts| {
            let s = self.engine.deck(DeckId::new(d).unwrap()).read();
            // `heard` is the source time heard at engine time `at`: carry it to the wall clock
            let at_ms = now_ms - (self.engine.now() - s.at) * 1000.0;
            Timeline { facts, playing: s.playing, heard_ms: s.heard * 1000.0, rate: s.rate, at_ms, moves: s.moves }
        };
        if let Some(d) = deck {
            return Some(at(d, crate::show::facts_of(&self.slots[d].record, &self.slots[d].timing)));
        }
        if let Some(r) = &self.preview.room
            && self.engine.deck(DeckId::new(crate::preview::PREVIEW).unwrap()).read().playing
        {
            // (no grid known for a preview: the desktop breathes without beats)
            return Some(at(crate::preview::PREVIEW, crate::show::facts_of(r, &Default::default())));
        }
        let record = &self.slots[self.master].record;
        if !record.playable() {
            return None;
        }
        Some(at(self.master, crate::show::facts_of(record, &self.slots[self.master].timing)))
    }

    /// What the room hears (the master deck): its record, whether it plays, where, how long —
    /// for the system's Now Playing whether or not a list plays.
    pub fn now_playing(&self) -> Option<(Record, bool, f64, f64)> {
        let record = self.slots[self.master].record.clone();
        if !record.playable() {
            return None;
        }
        let d = self.engine.deck(DeckId::new(self.master).unwrap());
        let length = self.slots[self.master].timing.duration.max(record.seconds as f64);
        Some((record, d.read().playing, d.position(), length))
    }

    /// Play / pause the list (the master deck; a planned crossfade waits with it).
    /// A crossfade under way in the list ended now: the incoming has the room (the window
    /// already shows it), so pausing or seeking acts on the record shown.
    fn settle_list_mix(&mut self) {
        if self.player.is_some()
            && let Some((from, to)) = self.mix.as_ref().filter(|m| m.started).map(|m| (m.from, m.to))
        {
            self.finish_mix(from, to);
        }
    }

    /// The booth mixing by itself (no list playing, a deck on): the media keys must not stop
    /// the room or start a list over the decks.
    pub fn booth_mixing(&self) -> bool {
        self.player.is_none() && (0..2).any(|i| self.engine.deck(DeckId::new(i).unwrap()).read().playing)
    }

    pub fn list_toggle_play(&mut self) {
        if self.player.is_none() {
            return;
        }
        self.settle_list_mix();
        let d = self.engine.deck(DeckId::new(self.master).unwrap());
        let on = !d.read().playing;
        d.play(on);
        self.changes += 1;
    }

    pub fn list_set_playing(&mut self, on: bool) {
        if self.player.is_none() {
            return;
        }
        self.settle_list_mix();
        let d = self.engine.deck(DeckId::new(self.master).unwrap());
        if d.read().playing != on {
            d.play(on);
            self.changes += 1;
        }
    }

    /// To `at` seconds into the record playing; a crossfade planned before that point is
    /// planned again from there.
    pub fn list_seek(&mut self, at: f64) {
        if self.player.is_none() {
            return;
        }
        self.settle_list_mix();
        let m = self.master;
        self.engine.deck(DeckId::new(m).unwrap()).seek(at.max(0.0));
        if self.mix.as_ref().is_some_and(|x| !x.started) {
            self.mix = None;
        }
        self.changes += 1;
    }

    /// Shuffle on: the rest of the list in a random order (the one playing stays); off: the
    /// list as it was, from the one playing.
    pub fn list_set_shuffle(&mut self, on: bool) {
        let Some(p) = self.player.as_mut() else { return };
        if p.shuffle == on {
            return;
        }
        let cur = p.list.get(p.at).cloned();
        let op = if on {
            // what has played stays where it is; what comes is dealt (as the house does it)
            p.orig = p.list.clone();
            p.orig_rows = p.rows.clone();
            let cut = (p.at + 1).min(p.list.len());
            let rest: Vec<(Record, Row)> = p.list[cut..].iter().cloned().zip(p.rows[cut..].iter().cloned()).collect();
            let (recs, rows): (Vec<Record>, Vec<Row>) = shuffled(rest).into_iter().unzip();
            p.list.truncate(cut);
            p.rows.truncate(cut);
            let order: Vec<i64> = recs.iter().map(|r| r.id).collect();
            p.list.extend(recs);
            p.rows.extend(rows);
            let whole = p.bound.as_ref().is_some_and(|b| b.whole(p.list.len()));
            Some(Op::Shuffle { order: whole.then_some(order) })
        } else {
            let id = cur.map(|r| r.id);
            p.list = std::mem::take(&mut p.orig);
            p.rows = std::mem::take(&mut p.orig_rows);
            p.rows.resize(p.list.len(), Row::default());
            p.at = id.and_then(|id| p.list.iter().position(|r| r.id == id)).unwrap_or(0);
            p.whole_ids().map(|ids| Op::Replace { ids, cursor: p.at })
        };
        p.shuffle = on;
        self.requeue_next();
        if let Some(op) = op {
            self.tell(op);
        }
    }

    pub fn list_set_repeat(&mut self, repeat: Repeat) {
        let Some(p) = self.player.as_mut() else { return };
        p.repeat = repeat;
        self.requeue_next();
    }

    /// The music player's crossfade, seconds (0: gapless).
    pub fn listen_fade(&self) -> f64 {
        self.listen_fade
    }

    /// The crossfade between records (0: gapless); kept for the next list too.
    pub fn list_set_fade(&mut self, secs: f64) {
        self.listen_fade = secs.clamp(0.0, 12.0);
        if let Some(p) = self.player.as_mut() {
            p.fade = self.listen_fade;
        }
        if self.mix.as_ref().is_some_and(|x| !x.started) {
            self.mix = None;
        }
        self.changes += 1;
    }

    /// The record waiting on the other deck put right after the order changed.
    /// `rec` right after the record playing ("Play Next"); without a list playing, a list of
    /// just it, now.
    pub fn list_play_next(&mut self, rec: Record) {
        let rec = self.as_known(&rec);
        let Some(p) = self.player.as_mut() else {
            return self.play_list(rec.title.clone(), vec![rec], 0);
        };
        let at = p.next_slot();
        p.list.insert(at, rec.clone());
        p.rows.insert(at, Row { item: None, origin: Origin::Next });
        if p.shuffle {
            p.orig.push(rec.clone());
            p.orig_rows.push(Row { item: None, origin: Origin::Next });
        }
        self.requeue_next();
        self.tell_add(&rec, true);
    }

    /// The house told of a record added (one it has; else the list stays here from now).
    fn tell_add(&mut self, rec: &Record, next: bool) {
        if crate::listen_queue::house_ids(std::slice::from_ref(rec)).is_some() {
            self.tell(Op::Add { ids: vec![rec.id], next });
        } else if rec.away() {
            // put on a queue by hand it is this person's: the queue takes it once the house
            // has a number for it
            if self.player.as_ref().is_some_and(|p| p.bound.is_some()) {
                self.away.late.push((rec.id, next));
            }
            self.away_know(rec);
        } else if let Some(p) = self.player.as_mut() {
            p.bound = None;
        }
    }

    /// The list replaced by `list` (a jam's queue as the house has it now), `at` the one
    /// playing: the record playing goes on undisturbed when it is the same one, else `at`
    /// plays from its start.
    pub fn list_replace(&mut self, name: String, list: Vec<Record>, at: usize) {
        let same = self.player.as_ref().is_some_and(|p| list.get(at).is_some_and(|r| p.list.get(p.at).is_some_and(|q| q.id == r.id)));
        if !same || at >= list.len() {
            let at = at.min(list.len().saturating_sub(1));
            self.play_list(name, list, at);
            // (a jam's: the house keeps it as the jam's queue, not as this list's)
            if let Some(p) = self.player.as_mut() {
                p.bound = None;
            }
            return;
        }
        self.queue_gen += 1;
        let turn = self.queue_gen;
        if let Some(p) = self.player.as_mut() {
            p.name = name;
            p.rows = vec![Row::default(); list.len()];
            p.list = list;
            p.at = at;
            p.shuffle = false;
            p.orig.clear();
            p.orig_rows.clear();
            p.turn = turn;
            p.bound = None;
        }
        self.requeue_next();
    }

    /// `rec` at the end of the list ("Add to Up Next").
    pub fn list_add(&mut self, rec: Record) {
        let rec = self.as_known(&rec);
        let Some(p) = self.player.as_mut() else {
            return self.play_list(rec.title.clone(), vec![rec], 0);
        };
        // before a station's top-up, as the house puts it (its `end` is the very end: the
        // rows the house's answer brings put it right)
        p.list.push(rec.clone());
        p.rows.push(Row::default());
        if p.shuffle {
            p.orig.push(rec.clone());
            p.orig_rows.push(Row::default());
        }
        self.requeue_next();
        self.tell_add(&rec, false);
    }

    /// Takes the record at `i` out of the list (not the one playing).
    pub fn list_remove(&mut self, i: usize) {
        let Some(p) = self.player.as_mut() else { return };
        if i == p.at || i >= p.list.len() {
            return;
        }
        let id = p.list.remove(i).id;
        if i < p.rows.len() {
            p.rows.remove(i);
        }
        if i < p.at {
            p.at -= 1;
        }
        if p.shuffle {
            if let Some(k) = p.orig.iter().position(|r| r.id == id) {
                p.orig.remove(k);
                if k < p.orig_rows.len() {
                    p.orig_rows.remove(k);
                }
            }
        }
        let pos = p.bound.as_ref().map(|b| b.from + i);
        if let Some(b) = p.bound.as_mut() {
            b.total = b.total.saturating_sub(1);
        }
        self.requeue_next();
        if let Some(pos) = pos {
            self.tell(Op::Remove { pos });
        }
    }

    /// The record at `from` moved to land at `to` (counted with it taken out, as a drag
    /// says it). The record playing goes on; it may be moved too.
    pub fn list_move(&mut self, from: usize, to: usize) {
        let Some(p) = self.player.as_mut() else { return };
        if from >= p.list.len() || from == to {
            return;
        }
        let playing = p.at;
        let r = p.list.remove(from);
        let row = if from < p.rows.len() { p.rows.remove(from) } else { Row::default() };
        let to = to.min(p.list.len());
        p.list.insert(to, r);
        p.rows.insert(to.min(p.rows.len()), row);
        p.at = if playing == from {
            to
        } else {
            let mut a = playing;
            if from < a {
                a -= 1;
            }
            if to <= a {
                a += 1;
            }
            a
        };
        // a shuffle's "as given" order is let go of: what the list says is what plays
        p.shuffle = false;
        p.orig.clear();
        p.orig_rows.clear();
        let off = p.bound.as_ref().map(|b| b.from);
        self.requeue_next();
        if let Some(off) = off {
            self.tell(Op::Move { from: off + from, to: off + to });
        }
    }

    /// The record at `i` moved up to play next (after the Play Nexts already there).
    pub fn list_move_next(&mut self, i: usize) {
        let Some(p) = self.player.as_ref() else { return };
        if i <= p.at {
            return;
        }
        let slot = p.next_slot();
        // (counted with the row taken out, as list_move takes it)
        let to = if i < slot { slot - 1 } else { slot };
        if to != i {
            self.list_move(i, to);
        }
    }

    /// The rest of the list after the record playing taken off; with `radio`, only the
    /// rows a station put there.
    pub fn list_clear(&mut self, radio: bool) {
        let Some(p) = self.player.as_mut() else { return };
        let was_whole = p.bound.as_ref().is_some_and(|b| b.whole(p.list.len()));
        let keep: Vec<bool> = (0..p.list.len()).map(|i| i <= p.at || (radio && p.rows.get(i).is_none_or(|r| r.origin != Origin::Radio))).collect();
        let mut k = 0;
        p.list.retain(|_| {
            k += 1;
            keep[k - 1]
        });
        let mut k = 0;
        p.rows.retain(|_| {
            k += 1;
            keep.get(k - 1).copied().unwrap_or(true)
        });
        p.shuffle = false;
        p.orig.clear();
        p.orig_rows.clear();
        let ids = if was_whole { crate::listen_queue::house_ids(&p.list) } else { None };
        let cursor = p.at;
        let len = p.list.len();
        if let Some(b) = p.bound.as_mut() {
            b.autoplayed = true;
            if was_whole {
                b.total = len;
            }
        }
        self.requeue_next();
        if radio {
            self.tell(Op::Clear { origin: Some("radio") });
        } else if let Some(ids) = ids {
            self.tell(Op::Replace { ids, cursor });
        } else {
            // a slice of a long queue: the house's rows after the slice stay; read it again
            let around = self.whole_row(cursor).unwrap_or(0);
            self.tell(Op::Read { around });
        }
    }

    /// The list's order changed by the house: the record waiting put right.
    pub(crate) fn list_changed(&mut self) {
        self.requeue_next();
    }

    fn requeue_next(&mut self) {
        let Some(p) = self.player.as_ref() else { return };
        let next = p.after(p.at).map(|j| p.list[j].clone());
        if self.mix.as_ref().is_some_and(|x| x.started) {
            self.changes += 1;
            return;
        }
        self.mix = None;
        let o = 1 - self.master;
        if let Some(next) = next {
            if self.slots[o].record.id != next.id {
                self.load(o, next);
            }
        }
        self.changes += 1;
    }

    /// The whole list playing and the index of the one playing (a jam's queue is made of it).
    pub fn list_records(&self) -> Option<(Vec<Record>, usize)> {
        self.player.as_ref().map(|p| (p.list.clone(), p.at))
    }

    /// The list's records still to come, in order (Up next while one plays).
    pub(crate) fn list_up_next(&self) -> Option<Vec<Record>> {
        let p = self.player.as_ref()?;
        Some(p.list.iter().skip(p.at + 1).filter(|r| r.playable()).take(8).cloned().collect())
    }
}
