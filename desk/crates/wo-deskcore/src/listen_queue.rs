//! The list playing in order, kept on the house as a queue, as the phone apps keep theirs
//! (Android's Playback.kt): it outlives the window, other devices see it and take it up
//! (Play Here), and a change made there comes back here.
//!
//! What plays is this Desk's own list ([crate::player]): a change is made to it at once,
//! so the record heard is never held up, and then told to the house, one change at a
//! time on a thread of its own. The house's answer is its whole state; while more
//! changes are on their way it is only noted (its rev), the last answer is laid over the
//! list where it differs. A change made elsewhere (the live stream's `queue_changed`
//! with a newer rev) is read and laid over the same way. Laying over keeps the record
//! playing where it is ([Desk::adopt_queue]).
//!
//! A long queue comes from the house in slices ([wo_house] says 600): the list is then
//! the slice, `from` its place in the whole, and the next slice is read as the end of
//! this one nears. A list made here is whole (`from` 0, all of it).
//!
//! A list with a record the house does not have (a file, a stick's) stays here only.
//! Runs out (repeat off) with Autoplay on: a station from its last record goes on
//! the end (the house's `radio` rows), and tops itself up from then on.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::library::Done;
use crate::records::{Audio, Record};
use crate::Desk;

/// What put a row of the list there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// The list as it was put on, or added at its end.
    #[default]
    List,
    /// Play Next: straight after the record playing, after the others put there so.
    Next,
    /// A station's top-up (Autoplay, or a station played).
    Radio,
}

impl Origin {
    pub fn from_house(s: Option<&str>) -> Origin {
        match s {
            Some("next") => Origin::Next,
            Some("radio") | Some("station") => Origin::Radio,
            _ => Origin::List,
        }
    }
}

/// A row's facts beside its record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The house's name for the row (none until the house has answered).
    pub item: Option<i64>,
    pub origin: Origin,
}

/// The house's side of the list playing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bound {
    /// The queue (0: being made).
    pub id: i64,
    pub rev: i64,
    /// Where the list starts in the whole queue, and how long the whole is.
    pub from: usize,
    pub total: usize,
    /// The station it tops up from.
    pub station: Option<i64>,
    /// Changes sent and not answered yet.
    pub pending: usize,
    /// The cursor last told (row in the whole queue), and when.
    pub told: Option<(usize, Instant)>,
    /// A read of the next slice (or a station's top-up, Autoplay) asked for and not in.
    pub reading: bool,
    /// Autoplay asked for this list once (it is not asked again until it is topped up).
    pub autoplayed: bool,
    /// Someone else's queue (a jam's, joined as a guest): changes go to it, but where it
    /// is and what tops it up are the host's to say.
    pub shared: bool,
}

impl Bound {
    /// The list is the whole queue (not a slice of a longer one).
    pub fn whole(&self, len: usize) -> bool {
        self.from == 0 && len >= self.total
    }
}

/// A change for the house, for the list of turn `turn`.
#[derive(Debug)]
pub(crate) enum Op {
    /// The list made a queue: the one of this name (or a new one), its records these.
    Bind { name: String, ids: Vec<i64>, cursor: usize },
    /// The queue of this id taken up as the list (a resumed session, a queue chosen).
    Take { id: i64, around: Option<usize> },
    /// The list is already the queue of this id (read elsewhere): changes go to it.
    Use { id: i64 },
    Add { ids: Vec<i64>, next: bool },
    Remove { pos: usize },
    Move { from: usize, to: usize },
    Shuffle { order: Option<Vec<i64>> },
    Replace { ids: Vec<i64>, cursor: usize },
    Clear { origin: Option<&'static str> },
    Cursor { row: usize, ms: i64 },
    /// The slice around a row read again (the next one, or another device's change).
    Read { around: usize },
    Extend { station: i64 },
    /// A station from this record put on the end (Autoplay).
    Autoplay { seed: i64 },
    Rename(String),
    SaveAs(String),
}

pub(crate) struct Job {
    pub turn: u64,
    pub op: Op,
}

/// What came back.
pub(crate) enum Answer {
    /// The queue as the house has it after a change (`answers`: one of ours; else read).
    Queue { q: wo_house::Queue, answers: bool, external: bool, station: Option<i64> },
    /// A change refused: the list is read again from the house.
    Failed { what: &'static str, why: String, answers: bool },
    /// A queue kept as a playlist.
    Saved(Result<String, String>),
}

/// The thread that tells the house, one change at a time.
pub(crate) fn spawn(house: wo_house::House, done: mpsc::Sender<Done>) -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("listen-queue".into())
        .spawn(move || {
            // the queue each turn of the list made, as the house named it
            let mut ids: std::collections::HashMap<u64, i64> = Default::default();
            while let Ok(job) = rx.recv() {
                let turn = job.turn;
                let send = |a: Answer| {
                    let _ = done.send(Done::Queue { turn, answer: a });
                };
                let id = ids.get(&turn).copied();
                let answered = run(&house, id, job.op, &mut ids, turn);
                match answered {
                    Ok(Some(a)) => send(a),
                    Ok(None) => {}
                    Err((what, why, answers)) => send(Answer::Failed { what, why, answers }),
                }
            }
        })
        .ok();
    tx
}

type Ran = Result<Option<Answer>, (&'static str, String, bool)>;

fn run(h: &wo_house::House, id: Option<i64>, op: Op, ids: &mut std::collections::HashMap<u64, i64>, turn: u64) -> Ran {
    let ours = |q: wo_house::Queue| Ok(Some(Answer::Queue { q, answers: true, external: false, station: None }));
    let err = |what: &'static str, answers: bool| move |e: wo_house::Error| (what, e.to_string(), answers);
    match op {
        Op::Bind { name, ids: tracks, cursor } => {
            let q = h.queue_named(&name).map_err(err("Keeping the list", true))?;
            let q = h.queue_replace(q.id, &tracks, cursor).map_err(err("Keeping the list", true))?;
            ids.insert(turn, q.id);
            let _ = h.queue_prioritise(q.id);
            ours(q)
        }
        Op::Take { id: qid, around } => {
            let q = match around {
                Some(a) => h.queue_around(qid, a),
                None => h.queue(qid),
            }
            .map_err(err("Reading the queue", false))?;
            ids.insert(turn, q.id);
            Ok(Some(Answer::Queue { station: q.station.as_ref().map(|s| s.id), q, answers: false, external: true }))
        }
        Op::Use { id: qid } => {
            ids.insert(turn, qid);
            Ok(None)
        }
        op => {
            // a change for a list the house never took (its making failed): nothing to tell
            let Some(id) = id else { return Ok(None) };
            match op {
                Op::Add { ids: tracks, next } => ours(h.queue_add_q(id, &tracks, next).map_err(err("Adding", true))?),
                Op::Remove { pos } => ours(h.queue_remove(id, pos).map_err(err("Taking off", true))?),
                Op::Move { from, to } => ours(h.queue_move(id, &[from], to).map_err(err("Moving", true))?),
                Op::Shuffle { order } => ours(h.queue_shuffle(id, order.as_deref()).map_err(err("Shuffling", true))?),
                Op::Replace { ids: tracks, cursor } => ours(h.queue_replace(id, &tracks, cursor).map_err(err("Keeping the order", true))?),
                Op::Clear { origin } => ours(h.queue_clear(id, origin).map_err(err("Clearing", true))?),
                Op::Rename(name) => ours(h.queue_rename(id, &name).map_err(err("Renaming", true))?),
                Op::Cursor { row, ms } => {
                    let _ = h.queue_cursor(id, row, ms);
                    Ok(None)
                }
                Op::Read { around } => {
                    let q = h.queue_around(id, around).map_err(err("Reading the queue", false))?;
                    Ok(Some(Answer::Queue { q, answers: false, external: true, station: None }))
                }
                Op::Extend { station } => match h.station_extend(station, id).map_err(err("Topping up", false))? {
                    Some(q) => Ok(Some(Answer::Queue { q, answers: false, external: true, station: Some(station) })),
                    None => Ok(None),
                },
                Op::Autoplay { seed } => {
                    let p = h.station("track", Some(seed), None, None).map_err(err("Autoplay", false))?;
                    let Some(st) = p.station else { return Err(("Autoplay", "the house made no station".into(), false)) };
                    match h.station_extend(st.id, id).map_err(err("Autoplay", false))? {
                        Some(q) => Ok(Some(Answer::Queue { q, answers: false, external: true, station: Some(st.id) })),
                        None => Ok(None),
                    }
                }
                Op::SaveAs(name) => Ok(Some(Answer::Saved(h.queue_save_as_playlist(id, &name).map(|p| p.name).map_err(|e| e.to_string())))),
                Op::Bind { .. } | Op::Take { .. } | Op::Use { .. } => unreachable!(),
            }
        }
    }
}

/// How often the place in the record is told while it plays.
const TELL_EVERY: Duration = Duration::from_secs(15);
/// The next slice (or a station's top-up) read when this few are left.
const NEAR_END: usize = 4;

/// A list's records the house has (all of them, or the list stays here).
pub(crate) fn house_ids(list: &[Record]) -> Option<Vec<i64>> {
    list.iter().map(|r| (r.id > 0 && !matches!(r.audio, Audio::Usb { .. } | Audio::Synth { .. })).then_some(r.id)).collect()
}

/// The answer's records and rows.
pub(crate) fn rows_of(q: &wo_house::Queue) -> (Vec<Record>, Vec<Row>) {
    q.items.iter().map(|i| (Record::from_house(&i.track), Row { item: i.item_id, origin: Origin::from_house(i.origin.as_deref()) })).unzip()
}

/// Where the record playing is in a new list: by its row's name, else the nearest
/// copy of it to the house's cursor (or to where it was), else the cursor.
pub(crate) fn place(list: &[Record], rows: &[Row], item: Option<i64>, rec: i64, near: usize) -> Option<usize> {
    if let Some(it) = item
        && let Some(i) = rows.iter().position(|r| r.item == Some(it))
    {
        return Some(i);
    }
    list.iter().enumerate().filter(|(_, r)| r.id == rec).min_by_key(|(i, _)| i.abs_diff(near)).map(|(i, _)| i)
}

impl Desk {
    /// A change for the house about the list playing (none bound: nothing to tell).
    pub(crate) fn tell(&mut self, op: Op) {
        let Some(p) = self.player.as_mut() else { return };
        let Some(b) = p.bound.as_mut() else { return };
        let Some(tx) = self.queue_tx.as_ref() else { return };
        let answers = !matches!(op, Op::Cursor { .. } | Op::Read { .. } | Op::Extend { .. } | Op::Autoplay { .. } | Op::SaveAs(_) | Op::Take { .. } | Op::Use { .. });
        if answers {
            b.pending += 1;
        }
        if matches!(op, Op::Read { .. } | Op::Extend { .. } | Op::Autoplay { .. } | Op::Take { .. }) {
            b.reading = true;
        }
        let _ = tx.send(Job { turn: p.turn, op });
    }

    /// The thread to the house, once there is one.
    pub(crate) fn queue_signed_in(&mut self) {
        // WO_QUEUE=off (or WETOWL_NO_REPORT, a test on a copy of a real account): the list
        // is never written to the house
        if std::env::var("WO_QUEUE").as_deref() == Ok("off") || std::env::var_os("WETOWL_NO_REPORT").is_some() {
            return;
        }
        if let Some(h) = self.house.clone() {
            self.queue_tx = Some(spawn(h, self.done_tx.clone()));
        }
    }

    /// A new list made: kept on the house as a queue of its name (where the house has all
    /// its records).
    pub(crate) fn bind_list(&mut self) {
        let Some(p) = self.player.as_mut() else { return };
        self.queue_gen += 1;
        p.turn = self.queue_gen;
        p.bound = None;
        if self.queue_tx.is_none() {
            return;
        }
        let ids = house_ids(&p.list);
        p.to_bind = ids.is_none() && p.list.iter().all(|r| r.id > 0 || r.away());
        let Some(ids) = ids else { return };
        if ids.is_empty() {
            return;
        }
        let (name, cursor, total) = (p.name.clone(), p.at, ids.len());
        p.bound = Some(Bound { total, ..Default::default() });
        self.tell(Op::Bind { name, ids, cursor });
    }

    /// A jam joined as a guest: its queue `q` as the list, record `track` playing (the
    /// copy nearest the queue's place). Changes made to the list here (added, taken off,
    /// moved) go to the jam's queue, so the room sees them; where it is stays the host's.
    /// Already the list: only the record. False when `track` is not in it.
    pub fn follow_queue(&mut self, q: wo_house::Queue, track: i64) -> bool {
        let (recs, rows) = rows_of(&q);
        let from = q.window_from.unwrap_or(0) as usize;
        let near = (q.cursor_index as usize).saturating_sub(from);
        let Some(at) = place(&recs, &rows, None, track, near) else { return false };
        if self.player.as_ref().and_then(|p| p.bound.as_ref()).is_some_and(|b| b.shared && b.id == q.id) {
            self.adopt_queue(q);
            return self.follow_record(track);
        }
        self.queue_gen += 1;
        let turn = self.queue_gen;
        let total = q.total.map(|t| t as usize).unwrap_or(recs.len());
        let bound = Bound { id: q.id, rev: q.rev, from, total, shared: true, ..Default::default() };
        let fade = self.player.as_ref().map(|p| p.fade).unwrap_or(self.listen_fade);
        self.player = Some(crate::player::Player::new(q.name.clone(), recs, rows, at, fade, turn, Some(bound)));
        self.set.playing = false;
        self.auto = true;
        self.play_at(at);
        if let Some(tx) = self.queue_tx.as_ref() {
            let _ = tx.send(Job { turn, op: Op::Use { id: q.id } });
        }
        true
    }

    /// The jam's list (a guest's): record `track` played, the copy nearest the one playing.
    /// False when it is not on the list.
    pub fn follow_record(&mut self, track: i64) -> bool {
        let Some(p) = self.player.as_ref() else { return false };
        if p.bound.as_ref().is_none_or(|b| !b.shared) {
            return false;
        }
        if p.list.get(p.at).is_some_and(|r| r.id == track) && self.slots[self.master].record.id == track {
            return true;
        }
        let Some(i) = p.list.iter().enumerate().filter(|(_, r)| r.id == track).min_by_key(|(i, _)| i.abs_diff(p.at)).map(|(i, _)| i) else { return false };
        self.play_at(i);
        true
    }

    /// The jam's queue a guest's list was, of id `id`: the list stays, here only.
    pub fn unfollow_queue(&mut self, id: i64) {
        if let Some(p) = self.player.as_mut()
            && p.bound.as_ref().is_some_and(|b| b.shared && b.id == id)
        {
            p.bound = None;
        }
    }

    /// The jam's queue a guest's list is (none: not following one).
    pub fn followed_queue(&self) -> Option<i64> {
        self.player.as_ref()?.bound.as_ref().filter(|b| b.shared).map(|b| b.id)
    }

    /// The house's queue `id` taken up as the list playing, played from its place. Where
    /// `keep` the decks are left as they are (a session taken up): only the list comes.
    pub fn take_queue(&mut self, id: i64) {
        if self.queue_tx.is_none() {
            return;
        }
        self.queue_gen += 1;
        let turn = self.queue_gen;
        if let Some(tx) = self.queue_tx.as_ref() {
            let _ = tx.send(Job { turn, op: Op::Take { id, around: None } });
        }
        self.taking = Some(turn);
    }

    /// The live stream: queue `id` changed (rev `rev`). Read again if it is the list's and
    /// newer than what is known, and nothing of ours is on its way.
    pub fn queue_changed(&mut self, id: i64, rev: Option<i64>) {
        let Some(p) = self.player.as_ref() else { return };
        let Some(b) = p.bound.as_ref() else { return };
        if b.id != id || b.pending > 0 || rev.is_some_and(|r| r <= b.rev) {
            return;
        }
        let around = b.from + p.at;
        self.tell(Op::Read { around });
    }

    /// The queue the list is on the house (none: it plays here only).
    pub fn listen_queue_id(&self) -> Option<i64> {
        self.player.as_ref()?.bound.as_ref().map(|b| b.id).filter(|&i| i > 0)
    }

    /// A row of the list in the whole queue.
    pub(crate) fn whole_row(&self, i: usize) -> Option<usize> {
        let b = self.player.as_ref()?.bound.as_ref()?;
        Some(b.from + i)
    }

    /// An answer from the thread.
    pub(crate) fn queue_answer(&mut self, turn: u64, a: Answer) {
        if self.taking == Some(turn) {
            self.taking = None;
            if let Answer::Queue { q, station, .. } = a {
                self.open_taken(turn, q, station);
            } else if let Answer::Failed { why, .. } = a {
                self.note(crate::autodj::LogKind::Plan, format!("The queue could not be read: {why}"));
            }
            return;
        }
        let Some(p) = self.player.as_mut() else { return };
        if p.turn != turn {
            return;
        }
        match a {
            Answer::Queue { q, answers, external, station } => {
                let Some(b) = p.bound.as_mut() else { return };
                if answers {
                    b.pending = b.pending.saturating_sub(1);
                } else {
                    b.reading = false;
                }
                b.id = q.id;
                b.rev = q.rev;
                if let Some(s) = station.or(q.station.as_ref().map(|s| s.id)) {
                    b.station = Some(s);
                }
                let total = q.total.map(|t| t as usize).unwrap_or(q.items.len());
                let whole_here = b.whole(p.list.len());
                b.total = total;
                if b.pending > 0 {
                    return;
                }
                // ours, and the list holds the whole queue: the slice the house sends is the
                // same rows (where it is not, the house is right)
                let from = q.window_from.unwrap_or(0) as usize;
                let (recs, rows) = rows_of(&q);
                let same = from + recs.len() <= p.list.len() && p.list[from..from + recs.len()].iter().zip(&recs).all(|(a, b)| a.id == b.id);
                if same && !external && whole_here && total == p.list.len() {
                    for (k, r) in rows.into_iter().enumerate() {
                        if let Some(x) = p.rows.get_mut(from + k) {
                            *x = r;
                        }
                    }
                    if station.is_some() {
                        b.autoplayed = false;
                    }
                    return;
                }
                if same && from == 0 && recs.len() == p.list.len() {
                    p.rows = rows;
                    return;
                }
                self.adopt_queue(q);
            }
            Answer::Failed { what, why, answers } => {
                if let Some(b) = p.bound.as_mut() {
                    if answers {
                        b.pending = b.pending.saturating_sub(1);
                    } else {
                        b.reading = false;
                    }
                }
                self.note(crate::autodj::LogKind::Plan, format!("{what}: the house said {why}"));
                self.queue_note = Some(format!("{what}: {why}"));
                // what the house has, laid over again
                if answers && let Some(p) = self.player.as_ref() && let Some(b) = p.bound.as_ref() && b.id > 0 && b.pending == 0 {
                    let around = b.from + p.at;
                    self.tell(Op::Read { around });
                }
            }
            Answer::Saved(r) => {
                self.queue_note = Some(match r {
                    Ok(name) => format!("Saved as the playlist “{name}”"),
                    Err(e) => format!("Not saved: {e}"),
                });
            }
        }
    }

    /// The house's queue laid over the list: the record playing goes on where it is.
    pub(crate) fn adopt_queue(&mut self, q: wo_house::Queue) {
        let on = self.slots[self.master].record.id;
        let Some(p) = self.player.as_mut() else { return };
        let (recs, rows) = rows_of(&q);
        let from = q.window_from.unwrap_or(0) as usize;
        let item = p.rows.get(p.at).and_then(|r| r.item);
        let near = (q.cursor_index as usize).saturating_sub(from).min(recs.len().saturating_sub(1));
        let old_near = (p.bound.as_ref().map_or(0, |b| b.from) + p.at).saturating_sub(from);
        let at = place(&recs, &rows, item, on, old_near).unwrap_or(near);
        if recs.is_empty() {
            p.list.clear();
            p.rows.clear();
            p.at = 0;
        } else {
            p.list = recs;
            p.rows = rows;
            p.at = at.min(p.list.len() - 1);
        }
        p.orig.clear();
        p.shuffle = false;
        if let Some(b) = p.bound.as_mut() {
            b.from = from;
            b.total = q.total.map(|t| t as usize).unwrap_or(p.list.len());
            b.rev = q.rev;
        }
        self.list_changed();
    }

    /// A queue read to take up: the list made of it, its record played from the house's
    /// place (or, a session taken up with the decks as they were, only the list around them).
    fn open_taken(&mut self, turn: u64, q: wo_house::Queue, station: Option<i64>) {
        let (recs, rows) = rows_of(&q);
        if recs.is_empty() {
            return;
        }
        let from = q.window_from.unwrap_or(0) as usize;
        let cursor = (q.cursor_index as usize).saturating_sub(from).min(recs.len() - 1);
        let on = self.slots[self.master].record.id;
        let deck_on = self.slots[self.master].record.playable() && recs.iter().any(|r| r.id == on);
        let total = q.total.map(|t| t as usize).unwrap_or(recs.len());
        let bound = Bound { id: q.id, rev: q.rev, from, total, station, ..Default::default() };
        let name = q.name.clone();
        if deck_on && self.resuming_list {
            // the decks were put back as they were: the list comes around them
            let at = place(&recs, &rows, None, on, cursor).unwrap_or(cursor);
            let fade = self.listen_fade;
            self.player = Some(crate::player::Player::new(name, recs, rows, at, fade, turn, Some(bound)));
            self.auto = true;
            self.set.playing = false;
            self.resuming_list = false;
            self.list_changed();
            return;
        }
        self.resuming_list = false;
        let ms = q.position_ms.unwrap_or(0);
        let fade = self.player.as_ref().map(|p| p.fade).unwrap_or(self.listen_fade);
        self.player = Some(crate::player::Player::new(name, recs, rows, cursor, fade, turn, Some(bound)));
        self.set.playing = false;
        self.auto = true;
        self.play_at(cursor);
        if ms > 0 {
            self.resume[self.master] = Some((ms as f64 / 1000.0, true));
        }
    }

    /// Each tick: where the list is told to the house (a new record at once, the place
    /// every few seconds), the next slice read or a station topped up as the end nears.
    pub(crate) fn listen_queue_tick(&mut self) {
        let Some(p) = self.player.as_ref() else { return };
        let Some(b) = p.bound.as_ref() else { return };
        if b.id <= 0 {
            return;
        }
        let row = b.from + p.at;
        let shared = b.shared;
        let playing = self.engine.deck(wo_engine::DeckId::new(self.master).unwrap()).read().playing;
        let due = match b.told {
            None => true,
            Some((r, _)) if r != row => true,
            Some((_, t)) => playing && t.elapsed() >= TELL_EVERY,
        };
        if due && b.pending == 0 && !shared {
            let ms = (self.engine.deck(wo_engine::DeckId::new(self.master).unwrap()).position() * 1000.0) as i64;
            if let Some(b) = self.player.as_mut().and_then(|p| p.bound.as_mut()) {
                b.told = Some((row, Instant::now()));
            }
            self.tell(Op::Cursor { row, ms });
        }
        let Some(p) = self.player.as_ref() else { return };
        let Some(b) = p.bound.as_ref() else { return };
        let left = p.list.len().saturating_sub(p.at + 1);
        if b.reading || b.pending > 0 || left > NEAR_END || p.repeat != crate::player::Repeat::Off {
            return;
        }
        if b.from + p.list.len() < b.total {
            let around = b.from + p.at;
            self.tell(Op::Read { around });
        } else if shared {
        } else if let Some(station) = b.station {
            if left <= 2 && !b.autoplayed {
                if let Some(b) = self.player.as_mut().and_then(|p| p.bound.as_mut()) {
                    b.autoplayed = true;
                }
                self.tell(Op::Extend { station });
            }
        } else if self.autoplay && left <= 2 && !b.autoplayed {
            let seed = p.list.iter().rev().find(|r| r.id > 0).map(|r| r.id);
            if let Some(seed) = seed {
                if let Some(b) = self.player.as_mut().and_then(|p| p.bound.as_mut()) {
                    b.autoplayed = true;
                }
                self.tell(Op::Autoplay { seed });
            }
        }
    }

    /// Autoplay: a list run out goes on with a station from its last record.
    pub fn autoplay(&self) -> bool {
        self.autoplay
    }

    pub fn set_autoplay(&mut self, on: bool) {
        self.autoplay = on;
        self.changes += 1;
    }

    /// What the house last said about a change it refused (or a list kept), once.
    pub fn take_queue_note(&mut self) -> Option<String> {
        self.queue_note.take()
    }

    /// The list kept as a playlist on the house.
    pub fn list_save_as(&mut self, name: String) {
        self.tell(Op::SaveAs(name));
    }

    /// The list's queue renamed.
    pub fn list_rename(&mut self, name: String) {
        if let Some(p) = self.player.as_mut() {
            p.name = name.clone();
        }
        self.tell(Op::Rename(name));
        self.changes += 1;
    }

    /// Whether the list has rows a station put there.
    pub fn list_has_radio(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.rows.iter().any(|r| r.origin == Origin::Radio))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: i64) -> Record {
        let t: wo_house::Track = serde_json::from_value(serde_json::json!({ "id": id, "title": "t" })).unwrap();
        Record::from_house(&t)
    }

    #[test]
    fn the_playing_row_is_found_by_its_name_then_by_the_nearest_copy() {
        let list: Vec<Record> = [1, 2, 3, 2, 5].into_iter().map(rec).collect();
        let rows: Vec<Row> = (0..5).map(|i| Row { item: Some(100 + i), origin: Origin::List }).collect();
        assert_eq!(place(&list, &rows, Some(103), 2, 0), Some(3));
        assert_eq!(place(&list, &rows, None, 2, 4), Some(3));
        assert_eq!(place(&list, &rows, None, 2, 0), Some(1));
        assert_eq!(place(&list, &rows, None, 9, 0), None);
    }

    #[test]
    fn origins_read_from_the_house() {
        assert_eq!(Origin::from_house(Some("next")), Origin::Next);
        assert_eq!(Origin::from_house(Some("radio")), Origin::Radio);
        assert_eq!(Origin::from_house(Some("user")), Origin::List);
        assert_eq!(Origin::from_house(None), Origin::List);
    }

    #[test]
    fn a_list_with_a_file_stays_here() {
        let a = rec(1);
        let mut b = rec(-3);
        b.audio = Audio::Synth { seed: 3 };
        assert_eq!(house_ids(&[a.clone()]), Some(vec![1]));
        assert_eq!(house_ids(&[a, b]), None);
    }
}
