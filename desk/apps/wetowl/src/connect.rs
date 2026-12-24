//! This computer among the account's other devices, and listening together.
//!
//! Devices: it says what it plays (on each change, every ten seconds while it plays), lists
//! the others with what each plays, works them as a remote (play, pause, skip), takes the
//! music from one ("Play here") or hands it to one ("Play there"); a command addressed to it
//! comes down the house's live stream and plays here.
//!
//! Jams: a host's list goes to a queue on the house and the room is opened on it; the host's
//! player keeps the time (said on each change, every five seconds while it plays) and does
//! what anyone in the room reaches for. A guest plays along: the host's song, at the host's
//! place, put right when it drifts more than a second and a half.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Entity, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::controls::symbol;
use lumen_ui::input::TextInput;
use lumen_ui::theme::*;
use wo_deskcore::{Record, Snapshot};
use wo_house::{Device, Event, Jam, JamPerson, Queue, RunningJam};

use crate::library::{Load, big_button, dim, h1, h2};
use crate::music::{cover, mmss};
use crate::{Page, WetOwl, lock};

/// The queue a host's list goes to on the house when it opens a jam.
const JAM_QUEUE: &str = "WetOwl Desk";

#[derive(Default)]
pub struct Link {
    rx: Option<mpsc::Receiver<Event>>,
    /// This device's id on the house.
    pub me: Option<i64>,
    pub devices: Load<Vec<Device>>,
    devices_asked: Option<Instant>,
    /// The device list open over the player bar.
    pub devices_open: bool,
    /// What was last said about this device: when, playing, the record, where (ms).
    reported: Option<(Instant, bool, Option<i64>, i64)>,
    pub jam: Option<Jam>,
    pub jam_queue: Option<Queue>,
    jam_seq: i64,
    jam_pushed: Option<(Instant, bool, Option<i64>)>,
    jam_beat: Option<Instant>,
    jam_asked: bool,
    pub jam_busy: bool,
    /// A guest: where the host's music is (the record, ms, playing, as of when).
    target: Option<(i64, i64, bool, Instant)>,
    /// A record being fetched to play here (not asked again meanwhile).
    loading: Option<i64>,
    /// Once the record is in: there, ms as of when (a take, a guest's start).
    seek_to: Option<(i64, i64, Instant)>,
    corrected: Option<Instant>,
    pub running: Load<Vec<RunningJam>>,
    pub code: Option<Entity<TextInput>>,
    /// The host's Invite list (open, and who is on the house).
    pub invite: Option<Load<Vec<JamPerson>>>,
}

impl Link {
    /// In a jam, not its host: the host's player keeps the time.
    pub fn guest(&self) -> bool {
        self.jam.as_ref().is_some_and(|j| !j.is_host)
    }
    pub fn host(&self) -> bool {
        self.jam.as_ref().is_some_and(|j| j.is_host)
    }
}

fn jid(v: &serde_json::Value, k: &str) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64())
}

impl WetOwl {
    /// Each frame: the live stream started and read, this device's state said, a jam kept.
    pub fn link_tick(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        if self.link.rx.is_none() {
            let Some(house) = lock(&self.desk).house_client() else { return };
            let (tx, rx) = mpsc::channel();
            self.link.rx = Some(rx);
            std::thread::Builder::new()
                .name("wetowl-events".into())
                .spawn(move || {
                    loop {
                        let r = house.events(|ev| {
                            let ok = tx.send(ev).is_ok();
                            crate::wake::Wake.repaint();
                            ok
                        });
                        // the window gone: the receiver with it
                        if r.is_ok() || tx.send(Event { name: "ping".into(), data: serde_json::Value::Null }).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(5));
                    }
                })
                .ok();
            self.want_devices(cx);
            // the app opened: what changed on the linked services is asked for (a house
            // that does not know how says so, to nobody)
            self.ask_house(cx, |h| h.check_services(), |_, _| ());
        }
        if !self.link.jam_asked {
            self.link.jam_asked = true;
            self.refresh_jam(cx);
        }
        let evs: Vec<Event> = self.link.rx.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for ev in evs {
            self.on_event(ev, cx);
        }
        self.report(snap, cx);
        if self.link.host() {
            self.jam_push(snap, cx);
        }
        if self.link.guest() {
            self.follow(snap, cx);
        }
        self.apply_seek(snap);
        // a heartbeat: the room sees who is still here (and this sees who is)
        if self.link.jam.is_some() && self.link.jam_beat.is_none_or(|t| t.elapsed() > Duration::from_secs(45)) {
            self.link.jam_beat = Some(Instant::now());
            self.refresh_jam(cx);
        }
    }

    pub fn want_devices(&mut self, cx: &mut Context<Self>) {
        if self.link.devices_asked.is_some_and(|t| t.elapsed() < Duration::from_millis(800)) {
            return;
        }
        self.link.devices_asked = Some(Instant::now());
        self.ask_house(cx, |h| h.devices(), |this, r| match r {
            Ok((me, list)) => {
                this.link.me = Some(me);
                this.link.devices = Load::Ok(list);
            }
            Err(e) => this.link.devices = Load::Err(e),
        });
    }

    fn on_event(&mut self, ev: Event, cx: &mut Context<Self>) {
        let d = &ev.data;
        match ev.name.as_str() {
            "device_command" => {
                let me = self.link.me;
                let to = jid(d, "to");
                let action = d.get("action").and_then(|a| a.as_str()).unwrap_or_default().to_owned();
                if to.is_some() && to == me {
                    self.act(&action, jid(d, "position_ms").unwrap_or(0), jid(d, "track_id"), jid(d, "queue_id"), cx);
                } else if to.is_none() && action == "yield" && jid(d, "except") != me && me.is_some() {
                    // another device took the music: it plays there now
                    lock(&self.desk).list_set_playing(false);
                }
                self.link.reported = None;
            }
            "devices" => {
                if self.link.devices_open {
                    self.want_devices(cx);
                }
            }
            "jam" => {
                let Some(j) = self.link.jam.clone() else {
                    // invited by name: the jam is ours to see now
                    if d.get("what").and_then(|w| w.as_str()) == Some("joined") {
                        self.refresh_jam(cx);
                    }
                    return;
                };
                if jid(d, "jam_id") != Some(j.id) {
                    return;
                }
                match d.get("what").and_then(|w| w.as_str()).unwrap_or_default() {
                    "playback" if !j.is_host => {
                        if let Some(t) = jid(d, "track_id") {
                            self.link.target = Some((t, jid(d, "position_ms").unwrap_or(0), d.get("playing").and_then(|p| p.as_bool()).unwrap_or(false), Instant::now()));
                        }
                    }
                    "control" if j.is_host => {
                        let action = d.get("action").and_then(|a| a.as_str()).unwrap_or_default().to_owned();
                        if let Some(by) = d.get("by").and_then(|b| b.as_str()) {
                            self.toast(format!("{by}: {action}"));
                        }
                        self.act(&action, jid(d, "position_ms").unwrap_or(0), None, None, cx);
                    }
                    "ended" => {
                        lock(&self.desk).unfollow_queue(j.queue_id);
                        self.link.jam = None;
                        self.link.jam_queue = None;
                        self.link.target = None;
                        self.toast("The jam ended".to_string());
                    }
                    _ => self.refresh_jam(cx),
                }
            }
            // the linked services were looked at, or one of their playlists read
            "services_checked" => self.services_changed(cx),
            "mirror_done" => {
                self.services_changed(cx);
                if matches!(self.page, crate::Page::Playlist { id, .. } if Some(id) == jid(d, "playlist_id")) {
                    self.reopen_list();
                }
            }
            "queue_changed" => {
                if let Some(id) = jid(d, "queue_id") {
                    lock(&self.desk).queue_changed(id, jid(d, "rev"));
                }
                if self.link.jam_queue.as_ref().is_some_and(|q| Some(q.id) == jid(d, "queue_id")) {
                    self.refresh_jam(cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// A command for this device (from another of the account's, or a jam's guest).
    fn act(&mut self, action: &str, ms: i64, track: Option<i64>, queue: Option<i64>, cx: &mut Context<Self>) {
        let mut d = lock(&self.desk);
        match action {
            "play" if d.player().is_some() => d.list_set_playing(true),
            "pause" | "stop" => d.list_set_playing(false),
            "next" => d.list_next(),
            "previous" => d.list_back(),
            "seek" => d.list_seek(ms as f64 / 1000.0),
            "take" | "play" => {
                drop(d);
                if let Some(t) = track {
                    self.play_house(t, queue, ms, cx);
                }
            }
            _ => {}
        }
    }

    /// Record `track` played here from `ms` in; with `queue`, the queue's songs around it
    /// as the list.
    fn play_house(&mut self, track: i64, queue: Option<i64>, ms: i64, cx: &mut Context<Self>) {
        if self.link.loading == Some(track) {
            return;
        }
        self.link.loading = Some(track);
        self.ask_house(
            cx,
            move |h| {
                let q = match queue {
                    Some(q) => h.queue(q).ok(),
                    None => None,
                };
                let t = h.track(track)?;
                Ok((q, t))
            },
            move |this, r| {
                this.link.loading = None;
                match r {
                    Ok((q, t)) => {
                        // a guest in a jam: the jam's queue is the list (what is added,
                        // taken off or moved here goes to the room's)
                        let room = this.link.jam.as_ref().filter(|j| !j.is_host).map(|j| j.queue_id);
                        if let Some(q) = q.as_ref().filter(|q| Some(q.id) == room && q.items.iter().any(|i| i.track.id == track)) {
                            let mut d = lock(&this.desk);
                            if d.follow_queue(q.clone(), track) {
                                let code = this.link.jam.as_ref().map(|j| j.code.clone());
                                d.set_list_source(wo_deskcore::listens::Source::new("jam", code.as_deref()));
                                drop(d);
                                this.link.seek_to = Some((track, ms, Instant::now()));
                                return;
                            }
                        }
                        let (name, recs, at) = match q {
                            Some(q) if q.items.iter().any(|i| i.track.id == track) => {
                                let at = q.items.iter().position(|i| i.track.id == track).unwrap_or(0);
                                (q.name.clone(), q.items.iter().map(|i| Record::from_house(&i.track)).collect::<Vec<_>>(), at)
                            }
                            _ => (t.title.clone(), vec![Record::from_house(&t)], 0),
                        };
                        this.play_now(name, recs, at, false);
                        this.link.seek_to = Some((track, ms, Instant::now()));
                    }
                    Err(e) => this.toast(format!("Could not play it here: {e}")),
                }
            },
        );
    }

    /// Once the record wanted is in: to where it should be by now.
    fn apply_seek(&mut self, snap: &Snapshot) {
        let Some((t, ms, when)) = self.link.seek_to else { return };
        let Some(p) = snap.player.as_ref() else { return };
        if p.record.id != t {
            if when.elapsed() > Duration::from_secs(30) {
                self.link.seek_to = None;
            }
            return;
        }
        if p.length <= 0.0 {
            return;
        }
        self.link.seek_to = None;
        let at = ms as f64 / 1000.0 + if p.playing { when.elapsed().as_secs_f64() } else { 0.0 };
        if at > 1.0 && at < p.length {
            lock(&self.desk).list_seek(at);
        }
    }

    /// This device's state said: on a change, every ten seconds while it plays.
    fn report(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let (playing, track, ms) = match snap.player.as_ref() {
            Some(p) => (p.playing, Some(p.record.id).filter(|&id| id > 0), (p.position * 1000.0) as i64),
            None => (false, None, 0),
        };
        let due = match self.link.reported {
            None => true,
            Some((t, pl, tr, _)) => (pl != playing || tr != track) && t.elapsed() > Duration::from_millis(400) || playing && t.elapsed() > Duration::from_secs(10),
        };
        // WETOWL_NO_REPORT: tests on a real account's copy read, never write
        if !due || self.link.me.is_none() || std::env::var_os("WETOWL_NO_REPORT").is_some() {
            return;
        }
        self.link.reported = Some((Instant::now(), playing, track, ms));
        // the jam's queue when hosting one, else the list's own queue (another device's
        // Play Here takes it up from there)
        let queue = self.link.jam_queue.as_ref().filter(|_| self.link.host()).map(|q| q.id).or(snap.player.as_ref().and_then(|p| p.queue));
        self.ask_house(cx, move |h| h.report_state(playing, track, queue, ms), |_, _| {});
    }

    // ---- jams ----------------------------------------------------------------------------

    pub fn refresh_jam(&mut self, cx: &mut Context<Self>) {
        self.ask_house(
            cx,
            |h| {
                let j = h.jam_current()?;
                let q = match &j {
                    Some(j) => h.queue(j.queue_id).ok(),
                    None => None,
                };
                Ok((j, q))
            },
            |this, r| {
                let Ok((j, q)) = r else { return };
                let was = this.link.jam.as_ref().map(|j| j.id);
                // a guest coming in (or back): the host's place, at once
                if let Some(j) = &j
                    && !j.is_host
                    && let Some(pb) = &j.playback
                    && let Some(t) = pb.track_id
                    && (was != Some(j.id) || this.link.target.is_none())
                {
                    let ms = pb.position_ms + if pb.playing { pb.age_ms.unwrap_or(0) } else { 0 };
                    this.link.target = Some((t, ms, pb.playing, Instant::now()));
                }
                // the host: songs the guests put on come into the list playing
                if let (Some(j), Some(q)) = (&j, &q)
                    && j.is_host
                    && this.link.jam_queue.as_ref().is_some_and(|old| old.rev != q.rev)
                {
                    let recs: Vec<Record> = q.items.iter().map(|i| Record::from_house(&i.track)).collect();
                    let at = (q.cursor_index - q.window_from.unwrap_or(0)).max(0) as usize;
                    if !recs.is_empty() {
                        let mut d = lock(&this.desk);
                        d.list_replace(format!("Jam {}", j.code), recs, at.min(q.items.len() - 1));
                        d.set_list_source(wo_deskcore::listens::Source::new("jam", Some(&j.code)));
                    }
                }
                if j.is_none() && was.is_some() {
                    this.link.target = None;
                }
                // out of the room (or it moved to another queue): the list stays here only
                let followed = lock(&this.desk).followed_queue();
                if let Some(f) = followed
                    && j.as_ref().is_none_or(|j| j.is_host || j.queue_id != f)
                {
                    lock(&this.desk).unfollow_queue(f);
                }
                this.link.jam = j;
                this.link.jam_queue = q;
            },
        );
    }

    /// A jam opened on what plays here: the list goes to the house's queue first.
    pub fn start_jam(&mut self, cx: &mut Context<Self>) {
        let (ids, cursor) = match lock(&self.desk).list_records() {
            Some((recs, at)) => (recs.iter().filter(|r| r.id > 0).map(|r| r.id).collect::<Vec<_>>(), recs.iter().take(at).filter(|r| r.id > 0).count()),
            None => (vec![], 0),
        };
        self.link.jam_busy = true;
        self.ask_house(
            cx,
            move |h| {
                let q = h.queue_named(JAM_QUEUE)?;
                let q = h.queue_replace(q.id, &ids, cursor)?;
                let j = h.jam_start(q.id)?;
                Ok((j, q))
            },
            |this, r| {
                this.link.jam_busy = false;
                match r {
                    Ok((j, q)) => {
                        this.toast(format!("Jam open: the code is {}", j.code));
                        this.link.jam = Some(j);
                        this.link.jam_queue = Some(q);
                        this.link.jam_pushed = None;
                        this.refresh_jam_soon();
                    }
                    Err(e) => this.toast(format!("No jam: {e}")),
                }
            },
        );
    }

    /// The jam read again at the next frame (after a change made here).
    pub fn refresh_jam_now(&mut self) {
        self.link.jam_asked = false;
    }

    fn toggle_invite(&mut self, cx: &mut Context<Self>) {
        if self.link.invite.take().is_some() {
            cx.notify();
            return;
        }
        self.link.invite = Some(Load::Busy);
        self.ask_house(cx, |h| h.jam_people(), |this, r| {
            if this.link.invite.is_some() {
                this.link.invite = Some(r.map_or_else(Load::Err, Load::Ok));
            }
        });
        cx.notify();
    }

    fn refresh_jam_soon(&mut self) {
        self.link.jam_beat = Some(Instant::now() - Duration::from_secs(40));
    }

    pub fn join_jam(&mut self, code: String, cx: &mut Context<Self>) {
        if code.trim().is_empty() {
            return;
        }
        self.link.jam_busy = true;
        self.ask_house_cx(cx, move |h| h.jam_join(&code), |this, r, cx| {
            this.link.jam_busy = false;
            match r {
                Ok(j) => {
                    this.toast(format!("In {}'s jam", j.host.clone().unwrap_or_default()));
                    this.link.jam = Some(j);
                    this.link.target = None;
                    this.refresh_jam(cx);
                }
                Err(e) => this.toast(format!("Not joined: {e}")),
            }
        });
    }

    pub fn leave_jam(&mut self, cx: &mut Context<Self>) {
        let Some(j) = self.link.jam.take() else { return };
        lock(&self.desk).unfollow_queue(j.queue_id);
        self.link.jam_queue = None;
        self.link.target = None;
        let host = j.is_host;
        self.ask_house(cx, move |h| h.jam_leave(j.id), move |this, r| {
            if let Err(e) = r {
                this.toast(format!("Leaving the jam: {e}"));
            } else {
                this.toast(if host { "The jam ended".to_string() } else { "Left the jam".to_string() });
            }
        });
        cx.notify();
    }

    /// The host's player saying where the music is: on a change, every five seconds.
    fn jam_push(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let Some(j) = self.link.jam.as_ref() else { return };
        let (playing, track, ms) = match snap.player.as_ref() {
            Some(p) => (p.playing, Some(p.record.id).filter(|&id| id > 0), (p.position * 1000.0) as i64),
            None => (false, None, 0),
        };
        let due = match self.link.jam_pushed {
            None => true,
            Some((t, pl, tr)) => (pl != playing || tr != track) && t.elapsed() > Duration::from_millis(250) || playing && t.elapsed() > Duration::from_secs(5),
        };
        if !due {
            return;
        }
        let changed_track = self.link.jam_pushed.is_none_or(|(_, _, tr)| tr != track);
        self.link.jam_pushed = Some((Instant::now(), playing, track));
        self.link.jam_seq += 1;
        let (id, seq, qid) = (j.id, self.link.jam_seq, j.queue_id);
        let list = lock(&self.desk).list_records().map(|(recs, at)| {
            let ids: Vec<i64> = recs.iter().filter(|r| r.id > 0).map(|r| r.id).collect();
            let at = recs.iter().take(at).filter(|r| r.id > 0).count();
            // the place of the record playing (the list's own can lag a jam's skip): the
            // one nearest where the list says, as a song can be on it twice
            let at = match track {
                Some(t) => ids.iter().enumerate().filter(|(_, id)| **id == t).map(|(i, _)| i).min_by_key(|&i| i.abs_diff(at)).unwrap_or(at),
                None => at,
            };
            (ids, at)
        });
        // the host's list not the room's (another playlist played, songs put on here,
        // autoplay's): the room's queue becomes it. Only against a queue read whole.
        let room: Option<Vec<i64>> = self
            .link
            .jam_queue
            .as_ref()
            .filter(|q| q.window_from.unwrap_or(0) == 0 && q.total.is_none_or(|t| t as usize == q.items.len()))
            .map(|q| q.items.iter().map(|i| i.track.id).collect());
        let replace = match (&list, &room) {
            (Some((ids, at)), Some(room)) if ids != room && !ids.is_empty() => Some((ids.clone(), *at)),
            _ => None,
        };
        // else the queue's place, when the record changed (the room's list follows it)
        let cursor = if changed_track && replace.is_none() { list.map(|(_, at)| at) } else { None };
        if let (Some(c), Some(q)) = (cursor, self.link.jam_queue.as_mut()) {
            q.cursor_index = c as i64;
        }
        self.ask_house(
            cx,
            move |h| {
                let q = match replace {
                    Some((ids, at)) => Some(h.queue_replace(qid, &ids, at)?),
                    None => None,
                };
                h.jam_playback(id, track, ms, playing, seq)?;
                if let Some(c) = cursor {
                    let _ = h.queue_cursor(qid, c, ms);
                }
                Ok(q)
            },
            |this, r| {
                if let Ok(Some(q)) = r {
                    this.link.jam_queue = Some(q);
                }
            },
        );
    }

    /// A guest: the host's record, at the host's place, playing when it plays.
    fn follow(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let Some((t, ms, playing, when)) = self.link.target else { return };
        let here = snap.player.as_ref();
        if here.is_none_or(|p| p.record.id != t) {
            // the room's list already here: its record played, the list kept as it is
            if self.link.loading != Some(t) && self.link.seek_to.is_none_or(|(s, _, _)| s != t) && lock(&self.desk).follow_record(t) {
                let at = ms + if playing { when.elapsed().as_millis() as i64 } else { 0 };
                self.link.seek_to = Some((t, at, Instant::now()));
                return;
            }
            if self.link.loading != Some(t) && self.link.seek_to.is_none_or(|(s, _, _)| s != t) {
                let q = self.link.jam.as_ref().map(|j| j.queue_id);
                let at = ms + if playing { when.elapsed().as_millis() as i64 } else { 0 };
                self.play_house(t, q, at, cx);
            }
            return;
        }
        let Some(p) = here else { return };
        if p.length <= 0.0 || self.link.seek_to.is_some() {
            return;
        }
        if p.playing != playing {
            lock(&self.desk).list_set_playing(playing);
        }
        let want = ms as f64 / 1000.0 + if playing { when.elapsed().as_secs_f64() } else { 0.0 };
        if (p.position - want).abs() > 1.5 && self.link.corrected.is_none_or(|c| c.elapsed() > Duration::from_secs(3)) && want < p.length {
            self.link.corrected = Some(Instant::now());
            lock(&self.desk).list_seek(want);
        }
    }

    /// The transport, as a guest reaches for it: asked of the host. False when not a guest
    /// (the caller does it here).
    pub fn jam_transport(&mut self, action: &str, ms: i64, cx: &mut Context<Self>) -> bool {
        let Some(j) = self.link.jam.as_ref().filter(|j| !j.is_host) else { return false };
        let (id, action) = (j.id, action.to_owned());
        self.ask_house(cx, move |h| h.jam_control(id, &action, ms), |this, r| {
            if let Err(e) = r {
                this.toast(format!("The host's player was not asked: {e}"));
            }
        });
        true
    }

    /// A record put on the jam's queue (anyone in the room may).
    pub fn add_to_jam(&mut self, rec: &Record, next: bool, cx: &mut Context<Self>) {
        let Some(q) = self.link.jam.as_ref().map(|j| j.queue_id) else { return };
        let (id, title) = (rec.id, rec.title.clone());
        self.ask_house(cx, move |h| h.queue_add(q, &[id], next), move |this, r| match r {
            Ok(()) => this.toast(format!("“{title}” is on the jam's queue")),
            Err(e) => this.toast(format!("Not added to the jam: {e}")),
        });
    }

    // ---- devices -------------------------------------------------------------------------

    /// Device `id` asked to do something (a remote).
    fn tell(&mut self, id: i64, action: &'static str, track: Option<i64>, queue: Option<i64>, ms: i64, cx: &mut Context<Self>) {
        self.ask_house(cx, move |h| h.device_command(id, action, queue, track, ms), |this, r| {
            if let Err(e) = r {
                this.toast(format!("The device was not asked: {e}"));
            }
            this.link.devices_asked = None;
        });
    }

    /// The music on device `d` brought here, from where it has got to.
    fn take_from(&mut self, d: &Device, cx: &mut Context<Self>) {
        let Some(t) = d.track.as_ref().map(|t| t.id) else { return };
        let ms = d.position_ms.unwrap_or(0) + if d.playing { d.age_ms } else { 0 };
        if let Some(me) = self.link.me {
            // asked of this device through the house: whoever had it stops
            self.tell(me, "take", Some(t), d.queue_id, ms, cx);
        }
        // played at once too (the stream may be down); the command's echo finds it playing
        self.play_house(t, d.queue_id, ms, cx);
    }

    /// What plays here handed to device `id`.
    fn hand_to(&mut self, id: i64, snap: &Snapshot, cx: &mut Context<Self>) {
        let Some(p) = snap.player.as_ref().filter(|p| p.record.id > 0) else {
            return self.toast("Nothing from the house plays here to hand over".to_string());
        };
        let (t, ms) = (p.record.id, (p.position * 1000.0) as i64);
        self.tell(id, "take", Some(t), None, ms, cx);
        lock(&self.desk).list_set_playing(false);
    }
}

fn device_symbol(d: &Device) -> &'static str {
    match d.kind.as_deref() {
        Some("phone") => "audio-headphones",
        Some("browser") => "view-grid",
        _ => "audio-speakers",
    }
}

fn round(id: impl Into<gpui::ElementId>, sym: &str) -> gpui::Stateful<gpui::Div> {
    div().id(id).size(px(28.)).rounded_full().flex().items_center().justify_center().hover(|d| d.bg(rgba(pal().pressed))).child(symbol(sym, 13., pal().text))
}

/// The devices, over the player bar's right: each with what it plays; a remote for the
/// ones around; the music brought here or handed there.
pub fn devices_view(this: &mut WetOwl, snap: &Snapshot, cx: &mut Context<WetOwl>) -> Option<AnyElement> {
    if !this.link.devices_open {
        return None;
    }
    let list = match &this.link.devices {
        Load::Ok(l) => l.clone(),
        Load::Err(e) => return Some(panel(dim(format!("The devices could not be asked: {e}"), 12.).into_any_element(), cx)),
        _ => return Some(panel(dim("Asking the house…", 12.).into_any_element(), cx)),
    };
    let snap2 = snap.clone();
    let (around, away): (Vec<Device>, Vec<Device>) = list.into_iter().partition(|d| d.is_this || d.live);
    let mut col = div().flex().flex_col().gap(px(4.)).child(div().px(px(8.)).pb(px(4.)).text_size(px(13.)).font_weight(FontWeight::BOLD).child("Devices"));
    for (k, d) in around.iter().enumerate() {
        let status = if d.is_this {
            match snap.player.as_ref() {
                Some(p) => format!("{} · {}", if p.playing { "Playing" } else { "Paused" }, p.record.title),
                None => "This computer · nothing playing".into(),
            }
        } else {
            match &d.track {
                Some(t) => format!("{} · {} — {}", if d.playing { "Playing" } else { "Paused" }, t.title, t.artist()),
                None => "Around · nothing playing".into(),
            }
        };
        let (dd, dt, id, playing) = (d.clone(), d.clone(), d.id, d.playing);
        let sn = snap2.clone();
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(8.))
            .rounded(px(10.))
            .when(d.is_this, |r| r.bg(rgba(pal().hover)))
            .child(div().size(px(32.)).rounded(px(8.)).bg(if d.is_this { rgb(pal().accent) } else { rgba(pal().pressed) }).flex().items_center().justify_center().child(symbol(device_symbol(d), 15., if d.is_this { 0xffffff } else { pal().text })))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(if d.is_this { format!("{} (this computer)", d.label()) } else { d.label() }))
                    .child(div().truncate().text_size(px(11.)).text_color(rgb(if d.playing && !d.is_this { pal().accent } else { pal().text_dim })).child(status)),
            );
        if !d.is_this {
            row = row
                .child(round(("dev-pp", k), if playing { "media-playback-pause" } else { "media-playback-start" }).on_click(cx.listener(move |this, _, _, cx| this.tell(id, if playing { "pause" } else { "play" }, None, None, 0, cx))))
                .child(round(("dev-next", k), "media-skip-forward").on_click(cx.listener(move |this, _, _, cx| this.tell(id, "next", None, None, 0, cx))))
                .when(dd.track.is_some(), |r| {
                    r.child(crate::library::pill(SharedString::from(format!("dev-here-{k}"))).px(px(10.)).child(div().text_size(px(11.)).child("Play Here")).on_click(cx.listener(move |this, _, _, cx| {
                        this.take_from(&dt, cx);
                        this.link.devices_open = false;
                    })))
                })
                .child(crate::library::pill(SharedString::from(format!("dev-there-{k}"))).px(px(10.)).child(div().text_size(px(11.)).child("Play There")).on_click(cx.listener(move |this, _, _, cx| {
                    this.hand_to(id, &sn, cx);
                    this.link.devices_open = false;
                })));
        }
        col = col.child(row);
    }
    if !away.is_empty() {
        let names = away.iter().take(6).map(|d| d.label()).collect::<Vec<_>>().join(", ");
        col = col.child(div().px(px(8.)).pt(px(6.)).child(dim(format!("Not around lately: {names}{}", if away.len() > 6 { "…" } else { "" }), 11.)));
    }
    Some(panel(col.into_any_element(), cx))
}

fn panel(body: AnyElement, cx: &mut Context<WetOwl>) -> AnyElement {
    div()
        .id("dev-scrim")
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.link.devices_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("dev-panel")
                .occlude()
                .child(lumen_ui::glass::occluder())
                .absolute()
                .right(px(60.))
                .top(px(crate::TOP + 6.))
                .w(px(440.))
                .max_h(px(520.))
                .overflow_y_scroll()
                .p(px(10.))
                .rounded(px(14.))
                .bg(rgba(pal().menu_solid))
                .border_1()
                .border_color(rgba(pal().separator))
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(body),
        )
        .into_any_element()
}

// ---- the jam page ------------------------------------------------------------------------

pub fn jam_page(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let head = crate::people::together(this, window, cx);
    let body = match this.link.jam.clone() {
        Some(j) => in_jam(this, &j, snap, cx),
        None => lobby(this, cx),
    };
    div().id("jam-page").size_full().overflow_y_scroll().track_scroll(&this.nav.scroll).pt(px(crate::TOP)).child(div().flex().flex_col().gap(px(24.)).p(px(26.)).max_w(px(900.)).child(head).child(body)).into_any_element()
}

fn lobby(this: &mut WetOwl, cx: &mut Context<WetOwl>) -> AnyElement {
    if this.link.running.idle() && this.ask_house(cx, |h| h.jams_running(), |this, r| this.link.running = r.map_or_else(Load::Err, Load::Ok)) {
        this.link.running = Load::Busy;
    }
    let code = this.link.code.get_or_insert_with(|| cx.new(|cx| TextInput::new("", "Code, as ABC234", cx))).clone();
    let busy = this.link.jam_busy;
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(h1("Jam"))
        .child(dim("Listen together: one queue, everyone in the room hears the same song at the same place, wherever they are. Anyone can play, pause, skip and put songs on.", 14.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(18.))
                .rounded(px(14.))
                .bg(rgba(pal().hover))
                .child(h2("Start one"))
                .child(dim("What plays here becomes the room's queue; you get a code to give out.", 13.))
                .child(div().flex().child(big_button("jam-start", "system-users", if busy { "Opening…" } else { "Start a Jam" }, true).on_click(cx.listener(|this, _, _, cx| this.start_jam(cx))))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(18.))
                .rounded(px(14.))
                .bg(rgba(pal().hover))
                .child(h2("Join one"))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(div().w(px(220.)).h(px(32.)).px(px(10.)).rounded(px(8.)).bg(rgb(pal().field_bg)).flex().items_center().child(code.clone()))
                        .child(big_button("jam-join", "go-next", "Join", false).on_click(cx.listener(move |this, _, _, cx| {
                            let c = code.read(cx).text().to_string();
                            this.join_jam(c, cx);
                        }))),
                ),
        );
    match this.link.running.clone() {
        Load::Ok(list) if !list.is_empty() => {
            let mut rows = div().flex().flex_col().gap(px(4.));
            for (i, r) in list.into_iter().enumerate() {
                let c = r.code.clone();
                rows = rows.child(
                    div()
                        .id(("jam-run", i))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .p(px(10.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(pal().hover)))
                        .child(symbol("system-users", 16., pal().accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().font_weight(FontWeight::MEDIUM).child(format!("{}'s jam", r.host.clone().unwrap_or_default())))
                                .child(dim(format!("{} listening{}", r.listening.unwrap_or(0), r.playing.map(|p| format!(" · {p}")).unwrap_or_default()), 12.)),
                        )
                        .child(crate::library::pill(SharedString::from(format!("jam-run-j{i}"))).px(px(12.)).child(div().text_size(px(12.)).child("Join")))
                        .on_click(cx.listener(move |this, _, _, cx| this.join_jam(c.clone(), cx))),
                );
            }
            col = col.child(div().flex().flex_col().gap(px(8.)).child(h2("Going on now")).child(rows));
        }
        Load::Ok(_) => col = col.child(dim("No jams going on right now.", 13.)),
        _ => {}
    }
    col.into_any_element()
}

fn in_jam(this: &mut WetOwl, j: &Jam, snap: &Snapshot, cx: &mut Context<WetOwl>) -> AnyElement {
    let who = if j.is_host { "Your jam".to_string() } else { format!("{}'s jam", j.host.clone().unwrap_or_default()) };
    let (jam_id, host) = (j.id, j.is_host);
    let members = div().flex().flex_wrap().gap(px(6.)).children(j.members.iter().enumerate().map(|(i, m)| {
        // the host takes a guest out with the ✕ on their chip
        let out = (host && !m.host).then_some(m.user_id).flatten();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(4.))
            .rounded_full()
            .bg(rgba(pal().hover))
            .child(div().size(px(7.)).rounded_full().bg(if m.online { rgb(0x30D158) } else { rgba(pal().pressed) }))
            .child(div().text_size(px(12.)).child(if m.host { format!("{} (host)", m.name) } else { m.name.clone() }))
            .when_some(out, |d, uid| {
                let name = m.name.clone();
                d.child(
                    div()
                        .id(("jam-out", i))
                        .cursor_pointer()
                        .rounded_full()
                        .hover(|d| d.bg(rgba(pal().pressed)))
                        .child(symbol("window-close", 10., pal().text_dim))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let name = name.clone();
                            this.ask_house(cx, move |h| h.jam_remove(jam_id, uid), move |this, r| match r {
                                Ok(()) => {
                                    this.toast(format!("{name} is out of the jam"));
                                    this.refresh_jam_now();
                                }
                                Err(e) => this.toast(format!("Not taken out: {e}")),
                            });
                        })),
                )
            })
    }));
    // the host's Invite: everyone on the house not in the room yet
    let in_room: Vec<i64> = j.members.iter().filter_map(|m| m.user_id).collect();
    let invite = this.link.invite.clone().map(|l| match l {
        Load::Ok(people) => {
            let out: Vec<JamPerson> = people.into_iter().filter(|p| !in_room.contains(&p.id)).collect();
            if out.is_empty() {
                return dim("Everyone on this house is in already.", 12.).into_any_element();
            }
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(out.into_iter().enumerate().map(|(i, p)| {
                    let (uid, name) = (p.id, p.name.clone());
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .py(px(4.))
                        .child(div().size(px(7.)).rounded_full().bg(if p.online { rgb(0x30D158) } else { rgba(pal().pressed) }))
                        .child(div().flex_1().text_size(px(13.)).child(p.name.clone()))
                        .child(dim(if p.online { "around" } else { "away" }, 11.))
                        .child(crate::library::pill(SharedString::from(format!("jam-inv-{i}"))).px(px(12.)).child(div().text_size(px(12.)).child("Invite")).on_click(cx.listener(move |this, _, _, cx| {
                            let name = name.clone();
                            this.ask_house(cx, move |h| h.jam_invite(jam_id, uid), move |this, r| match r {
                                Ok(()) => {
                                    this.toast(format!("{name} is in the jam"));
                                    this.refresh_jam_now();
                                }
                                Err(e) => this.toast(format!("Not invited: {e}")),
                            });
                        })))
                }))
                .into_any_element()
        }
        Load::Err(e) => dim(format!("Could not list people: {e}"), 12.).into_any_element(),
        _ => dim("Asking…", 12.).into_any_element(),
    });
    let now = snap.player.as_ref().map(|p| p.record.clone()).or(j.now_playing.as_ref().map(Record::from_house));
    let now_el = match now {
        Some(r) => {
            let path = this.covers.get(&mut lock(&this.desk), &r);
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(cover(path, &r, 96., 10.))
                .child(div().flex().flex_col().gap(px(2.)).child(dim("NOW PLAYING", 11.)).child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(r.title.clone())).child(dim(r.artist.clone(), 13.)))
                .into_any_element()
        }
        None => dim("Nothing playing yet", 13.).into_any_element(),
    };
    let mut up = div().flex().flex_col();
    let mut played = div().flex().flex_col();
    let (mut n_up, mut n_played) = (0, 0);
    if let Some(q) = &this.link.jam_queue {
        let cur = (q.cursor_index - q.window_from.unwrap_or(0)).max(0) as usize;
        // what the room heard already, latest first
        for (i, it) in q.items.iter().enumerate().take(cur).collect::<Vec<_>>().into_iter().rev().take(20) {
            n_played += 1;
            let r = Record::from_house(&it.track);
            let path = this.covers.get(&mut lock(&this.desk), &r);
            played = played.child(
                div()
                    .id(("jam-was", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(6.))
                    .opacity(0.7)
                    .child(cover(path, &r, 28., 4.))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).child(format!("{} — {}", r.title, r.artist)))
                    .children(it.added_by.clone().map(|b| dim(format!("by {b}"), 11.))),
            );
        }
        for (i, it) in q.items.iter().enumerate().skip(cur + 1).take(40) {
            n_up += 1;
            let r = Record::from_house(&it.track);
            let path = this.covers.get(&mut lock(&this.desk), &r);
            up = up.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(6.))
                    .rounded(px(8.))
                    .child(cover(path, &r, 36., 5.))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().child(r.title.clone())).child(div().truncate().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(r.artist.clone())))
                    .children(it.added_by.clone().map(|b| dim(format!("added by {b}"), 11.)))
                    .child(dim(if r.seconds > 0 { mmss(r.seconds as f64) } else { String::new() }, 11.))
                    .id(("jam-up", i)),
            );
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(h1(who))
                .child(div().flex_1())
                .child(big_button("jam-leave", "window-close", if j.is_host { "End Jam" } else { "Leave" }, false).on_click(cx.listener(|this, _, _, cx| this.leave_jam(cx)))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(18.))
                .p(px(18.))
                .rounded(px(14.))
                .bg(rgba(pal().hover))
                .child(div().flex().flex_col().child(dim("CODE", 11.)).child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(rgb(pal().accent)).child(j.code.clone())))
                .child(div().flex_1().child(dim(if j.is_host { "Give this out: anyone signed in to this house can join with it, or pick your jam from their list." } else { "Your player follows the host's. Right-click any song → Add to Jam." }, 12.)))
                .child({
                    let code = j.code.clone();
                    big_button("jam-copy", "edit-copy", "Copy", false).on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.clone()));
                        this.toast("Code copied");
                        cx.notify();
                    }))
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(h2(format!("In the room · {}", j.listening)))
                        .child(div().flex_1())
                        .when(host, |d| {
                            let open = this.link.invite.is_some();
                            d.child(big_button("jam-invite", if open { "object-select" } else { "list-add" }, if open { "Done" } else { "Invite…" }, false).on_click(cx.listener(|this, _, _, cx| this.toggle_invite(cx))))
                        }),
                )
                .child(members)
                .children(invite.map(|el| div().p(px(12.)).rounded(px(12.)).bg(rgba(pal().hover)).child(el))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(18.))
                .child(div().flex_1().child(now_el))
                .child(
                    // anyone in the room reaches for the transport (the host's player does it)
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(round("jam-back", "media-skip-backward").on_click(cx.listener(|this, _, _, cx| this.t_back(cx))))
                        .child(round("jam-play", if snap.player.as_ref().is_some_and(|p| p.playing) { "media-playback-pause" } else { "media-playback-start" }).on_click(cx.listener(|this, _, _, cx| this.t_toggle(cx))))
                        .child(round("jam-next", "media-skip-forward").on_click(cx.listener(|this, _, _, cx| this.t_next(cx)))),
                ),
        )
        .child(div().flex().flex_col().gap(px(6.)).child(h2("Up Next")).child(if n_up == 0 {
            dim(
                if this.link.jam_queue.as_ref().is_some_and(|q| !q.items.is_empty()) {
                    "Nothing after this one yet. Right-click any song → Add to Jam; everyone in the room can."
                } else {
                    "Nothing on yet. Play something here, or right-click any song → Add to Jam; everyone in the room can."
                },
                12.,
            )
            .into_any_element()
        } else {
            up.into_any_element()
        }))
        .when(n_played > 0, |d| d.child(div().flex().flex_col().gap(px(4.)).child(h2("Played")).child(played)))
        .into_any_element()
}

impl WetOwl {
    pub fn toggle_devices(&mut self, cx: &mut Context<Self>) {
        self.link.devices_open = !self.link.devices_open;
        if self.link.devices_open {
            self.link.devices_asked = None;
            self.want_devices(cx);
        }
        cx.notify();
    }

    /// Play/pause, next, back: here, or (a jam's guest) asked of the host.
    pub fn t_toggle(&mut self, cx: &mut Context<Self>) {
        if self.link.jam.as_ref().filter(|j| !j.is_host).is_none() && lock(&self.desk).booth_mixing() {
            self.toast("The booth is mixing · stop it on the decks");
            cx.notify();
            return;
        }
        let playing = lock(&self.desk).player().is_some_and(|p| p.playing);
        if !self.jam_transport(if playing { "pause" } else { "play" }, 0, cx) {
            lock(&self.desk).list_toggle_play();
        }
        cx.notify();
    }
    pub fn t_next(&mut self, cx: &mut Context<Self>) {
        if !self.jam_transport("next", 0, cx) {
            let mut d = lock(&self.desk);
            if d.player().is_some() {
                d.list_next();
            } else {
                // the booth mixing: the next record in now
                d.mix_now();
            }
        }
        cx.notify();
    }
    pub fn t_back(&mut self, cx: &mut Context<Self>) {
        if !self.jam_transport("previous", 0, cx) {
            lock(&self.desk).list_back();
        }
        cx.notify();
    }

    #[allow(dead_code)]
    fn go_jam(&mut self, cx: &mut Context<Self>) {
        self.set_page(Page::Jam, cx);
    }
}
