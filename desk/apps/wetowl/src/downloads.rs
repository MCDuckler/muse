//! Downloads: songs kept on this computer to play without a connection (wo_house::offline),
//! fetched one at a time on a thread of their own; the page lists them, what they take,
//! what is still coming.
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use gpui::{AnyElement, Context, Window, div, prelude::*, px, rgb};
use wo_deskcore::{Record, Snapshot};
use wo_house::{Track, offline};

use crate::library::{dim, h1, track_rows};
use crate::{WetOwl, lock};

#[derive(Default)]
pub struct DlState {
    /// Still to fetch: (record, its title).
    queue: VecDeque<(i64, String)>,
    /// Being fetched now (its title).
    pub now: Option<String>,
    pub done: usize,
    pub failed: Vec<String>,
    running: bool,
    /// Kept or being fetched: the ids (the menus' Download / Remove).
    pub ids: HashSet<i64>,
    /// The index changed since the page last read it.
    pub changed: bool,
}

#[derive(Default)]
pub struct Downloads {
    pub st: Arc<Mutex<DlState>>,
    /// The index as last read (the page's list), and its size in bytes.
    list: Option<(Vec<Track>, u64)>,
    /// Remove All pressed once: a second press (within a few seconds) removes them.
    pub confirm_clear: Option<std::time::Instant>,
}

impl Downloads {
    pub fn new() -> Downloads {
        let d = Downloads::default();
        let ids = offline::index().into_iter().map(|t| t.id).collect();
        d.st.lock().unwrap_or_else(|e| e.into_inner()).ids = ids;
        d
    }

    pub fn kept(&self, id: i64) -> bool {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).ids.contains(&id)
    }
}

impl WetOwl {
    /// Records kept for listening without a connection (those from the house).
    pub fn download(&mut self, recs: &[Record]) {
        let Some(house) = lock(&self.desk).house_client() else {
            return self.toast("Sign in to the house to download".to_string());
        };
        let mut st = self.dl.st.lock().unwrap_or_else(|e| e.into_inner());
        let mut n = 0;
        for r in recs.iter().filter(|r| r.id > 0) {
            if st.ids.insert(r.id) {
                st.queue.push_back((r.id, r.title.clone()));
                n += 1;
            }
        }
        if n == 0 {
            drop(st);
            return self.toast("Already downloaded".to_string());
        }
        if !st.running {
            st.running = true;
            let shared = self.dl.st.clone();
            std::thread::Builder::new()
                .name("wetowl-downloads".into())
                .spawn(move || {
                    loop {
                        let next = {
                            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                            let n = s.queue.pop_front();
                            s.now = n.as_ref().map(|x| x.1.clone());
                            if n.is_none() {
                                s.running = false;
                            }
                            n
                        };
                        crate::wake::Wake.repaint();
                        let Some((id, title)) = next else { return };
                        let r = house.track(id).and_then(|t| house.keep_offline(&t));
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        match r {
                            Ok(()) => s.done += 1,
                            Err(e) => {
                                s.ids.remove(&id);
                                s.failed.push(format!("{title}: {e}"));
                            }
                        }
                        s.changed = true;
                    }
                })
                .ok();
        }
        drop(st);
        self.toast(if n == 1 { "Downloading 1 song".to_string() } else { format!("Downloading {n} songs") });
    }

    pub fn remove_download(&mut self, id: i64) {
        offline::remove(id);
        let mut st = self.dl.st.lock().unwrap_or_else(|e| e.into_inner());
        st.ids.remove(&id);
        st.queue.retain(|(i, _)| *i != id);
        st.changed = true;
    }
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_favs(cx);
    let (now, left, done, failed) = {
        let mut st = this.dl.st.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut st.changed) {
            this.dl.list = None;
        }
        (st.now.clone(), st.queue.len(), st.done, st.failed.clone())
    };
    let (tracks, bytes) = this.dl.list.get_or_insert_with(|| (offline::index(), offline::size())).clone();
    let recs: Vec<Record> = tracks.iter().map(Record::from_house).collect();
    let progress = match now {
        Some(t) => Some(format!("Downloading “{t}”{} · {done} done", if left > 0 { format!(" and {left} more") } else { String::new() })),
        None if done > 0 => Some(format!("{done} downloaded this session")),
        None => None,
    };
    let ids: Vec<i64> = recs.iter().map(|r| r.id).collect();
    let head = div()
        .flex()
        .items_end()
        .gap(px(14.))
        .child(div().flex().flex_col().gap(px(4.)).child(h1("Downloads")).child(dim(format!("{} · {} on this computer · they play without a connection", songs(recs.len()), human_bytes(bytes)), 13.)))
        .child(div().flex_1())
        .when(!recs.is_empty(), |d| {
            let armed = this.dl.confirm_clear.is_some_and(|t| t.elapsed().as_secs_f32() < 4.0);
            let label = if armed { format!("Remove {}? Click Again", songs(ids.len())) } else { "Remove All".to_string() };
            let pill = crate::library::pill("dl-clear").px(px(14.)).when(armed, |p| p.bg(rgb(0xd70015)).text_color(rgb(0xffffff)));
            d.child(pill.child(div().text_size(px(12.)).child(label)).on_click(cx.listener(move |this, _, _, cx| {
                if !this.dl.confirm_clear.is_some_and(|t| t.elapsed().as_secs_f32() < 4.0) {
                    this.dl.confirm_clear = Some(std::time::Instant::now());
                    // un-armed again after a while, drawn back as it was
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                    cx.notify();
                    return;
                }
                this.dl.confirm_clear = None;
                for id in &ids {
                    this.remove_download(*id);
                }
                this.toast("Downloads removed".to_string());
                cx.notify();
            })))
        });
    let body = if recs.is_empty() {
        dim("Nothing downloaded yet. Right-click a song → Download, or Download on a playlist or an album.", 13.).into_any_element()
    } else {
        track_rows(this, snap, "downloads", "Downloads", &recs, true, window, cx).into_any_element()
    };
    div()
        .id("dl-page")
        .size_full()
        .overflow_y_scroll()
        .pt(px(crate::TOP))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(18.))
                .p(px(26.))
                .child(head)
                .children(progress.map(|p| dim(p, 12.)))
                .children(failed.last().map(|f| dim(format!("Not downloaded: {f}"), 12.)))
                .child(body),
        )
        .into_any_element()
}

pub fn songs(n: usize) -> String {
    if n == 1 { "1 song".into() } else { format!("{n} songs") }
}

pub fn human_bytes(b: u64) -> String {
    match b {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{:.0} MB", b as f64 / 1e6),
        b => format!("{} KB", b / 1000),
    }
}
