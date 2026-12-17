//! Downloads: songs kept on this computer to play without a connection (wo_house::offline),
//! fetched one at a time on a thread of their own; the page lists them, what they take,
//! what is still coming.
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use gpui::{AnyElement, Context, Window, div, prelude::*, px, rgb, rgba};
use lumen_ui::theme::pal;
use wo_deskcore::{Record, Snapshot};
use wo_house::{Track, offline};

use crate::library::{dim, track_rows};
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
    /// Songs taken out to keep under the limit (this run).
    pub made_room: usize,
}

/// The most the downloads may take, GB (0: no limit), as Settings keeps it.
pub fn cap_gb() -> u32 {
    crate::prefs::word("dl_cap_gb").and_then(|w| w.parse().ok()).unwrap_or(0)
}

fn cap_bytes() -> Option<u64> {
    let gb = cap_gb();
    (gb > 0).then(|| gb as u64 * 1_000_000_000)
}

/// Settings' download limit (GB; 0 none).
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
pub struct DlCap(pub u32);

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

    /// Another answer once a song came in or went.
    pub fn mark(&self) -> (usize, usize, Option<String>) {
        let s = self.st.lock().unwrap_or_else(|e| e.into_inner());
        (s.ids.len(), s.queue.len(), s.now.clone())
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
                        // over the limit: the oldest kept make room
                        let gone = match (&r, cap_bytes()) {
                            (Ok(()), Some(cap)) => offline::trim_to(cap, id),
                            _ => vec![],
                        };
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        for g in &gone {
                            s.ids.remove(g);
                        }
                        s.made_room += gone.len();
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

    pub fn on_dl_cap(&mut self, a: &DlCap, _: &mut gpui::Window, cx: &mut Context<Self>) {
        crate::prefs::set_word("dl_cap_gb", &a.0.to_string());
        // a lower limit makes room now
        if let Some(cap) = cap_bytes() {
            let gone = offline::trim_to(cap, 0);
            let mut st = self.dl.st.lock().unwrap_or_else(|e| e.into_inner());
            for g in &gone {
                st.ids.remove(g);
            }
            st.changed = true;
            drop(st);
            if !gone.is_empty() {
                self.toast(format!("{} taken out to keep under {} GB", songs(gone.len()), a.0));
            }
        }
        cx.notify();
    }

    pub fn remove_download(&mut self, id: i64) {
        offline::remove(id);
        let mut st = self.dl.st.lock().unwrap_or_else(|e| e.into_inner());
        st.ids.remove(&id);
        st.queue.retain(|(i, _)| *i != id);
        st.changed = true;
    }
}

/// The house's own download queue as last read (the page's second tab), and when.
#[derive(Default)]
pub struct HouseQueue {
    pub on: bool,
    q: Option<Result<wo_house::DownloadQueue, String>>,
    at: Option<std::time::Instant>,
}

impl WetOwl {
    fn want_house_queue(&mut self, cx: &mut Context<Self>, now: bool) {
        if !now && self.dl_house.at.is_some_and(|t| t.elapsed().as_secs() < 3) {
            return;
        }
        self.dl_house.at = Some(std::time::Instant::now());
        self.ask_house(cx, |h| h.download_queue(), |this, r| this.dl_house.q = Some(r));
    }

    /// Something asked of the house's queue, then the queue read again.
    fn house_queue_do(&mut self, cx: &mut Context<Self>, f: impl FnOnce(wo_house::House) -> Result<(), wo_house::Error> + Send + 'static) {
        self.ask_house_cx(cx, f, |this, r, cx| {
            if let Err(e) = r {
                this.toast(format!("The house said no: {e}"));
            }
            this.want_house_queue(cx, true);
        });
    }
}

/// The house's queue: what it is fetching now, what waits (first / not at all), what failed.
fn house_queue(this: &mut WetOwl, tabs: AnyElement, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    let top = |line: String, tabs: AnyElement| div().flex().items_end().gap(px(14.)).child(div().flex_1().flex().flex_col().gap(px(4.)).child(dim(line, 13.))).child(tabs);
    this.want_house_queue(cx, false);
    // read again while it is shown
    window.request_animation_frame();
    let q = match this.dl_house.q.clone() {
        None => return top("Asking the house…".into(), tabs).into_any_element(),
        Some(Err(e)) => return top(format!("The house's queue could not be read: {e}"), tabs).into_any_element(),
        Some(Ok(q)) => q,
    };
    let c = &q.counts;
    let worker = match (&q.worker.name, q.worker.online) {
        (Some(n), true) => format!("{n} is fetching"),
        (Some(n), false) => format!("{n} is offline"),
        (None, _) => "No fetcher has checked in".into(),
    };
    let paused = q.paused;
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().flex_1())
        .child(crate::library::pill("hq-pause").px(px(14.)).child(div().text_size(px(12.)).child(if paused { "Resume" } else { "Pause" })).on_click(cx.listener(move |this, _, _, cx| this.house_queue_do(cx, move |h| h.download_queue_pause(!paused)))))
        .when(!q.failed.is_empty(), |d| d.child(crate::library::pill("hq-retry").px(px(14.)).child(div().text_size(px(12.)).child("Retry Failed")).on_click(cx.listener(|this, _, _, cx| this.house_queue_do(cx, |h| h.download_queue_retry())))));
    let row = |key: &'static str, i: usize, j: &wo_house::QueueJob, what: AnyElement, actions: bool, cx: &mut Context<WetOwl>| {
        let (title, artist) = j.track.as_ref().map(|t| (t.title.clone(), t.artists.join(", "))).unwrap_or_else(|| (format!("Song {}", j.track_id.unwrap_or(0)), String::new()));
        let id = j.track_id.unwrap_or(0);
        div()
            .id((key, i))
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(40.))
            .px(px(10.))
            .rounded(px(8.))
            .hover(|d| d.bg(rgba(pal().hover)))
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().text_size(px(13.)).child(title)).child(div().truncate().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(artist)))
            .child(div().w(px(220.)).truncate().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(j.batch_label.clone().unwrap_or_default()))
            .child(div().w(px(180.)).flex().justify_end().child(what))
            .when(actions && id > 0, |d| {
                d.child(crate::library::pill(format!("hq-first-{i}")).px(px(10.)).child(div().text_size(px(11.)).child("First")).on_click(cx.listener(move |this, _, _, cx| this.house_queue_do(cx, move |h| h.download_queue_promote(id)))))
                    .child(crate::library::pill(format!("hq-cancel-{i}")).px(px(10.)).child(div().text_size(px(11.)).child("Cancel")).on_click(cx.listener(move |this, _, _, cx| this.house_queue_do(cx, move |h| h.download_queue_cancel(id)))))
            })
            .into_any_element()
    };
    let mut col = div().flex().flex_col().gap(px(4.)).child(top(format!("{worker} · {} now · {} waiting · {} failed · the house fetches for everyone", c.downloading, c.waiting, c.failed), tabs)).child(head);
    let section = |t: &str| div().pt(px(14.)).pb(px(4.)).text_size(px(13.)).font_weight(gpui::FontWeight::BOLD).child(t.to_owned());
    if !q.active.is_empty() {
        col = col.child(section("Fetching Now"));
        for (i, j) in q.active.iter().enumerate() {
            let pct = j.progress.as_ref().and_then(|p| p.get("percent")).and_then(|v| v.as_f64());
            let stage = j.progress.as_ref().and_then(|p| p.get("stage")).and_then(|v| v.as_str()).unwrap_or("starting").to_owned();
            let bar = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(px(11.)).text_color(rgb(pal().text_dim)).child(stage))
                .child(div().w(px(80.)).h(px(4.)).rounded_full().bg(rgba(pal().hover)).child(div().h_full().rounded_full().bg(rgb(pal().accent)).w(px(80. * pct.unwrap_or(0.) as f32))));
            col = col.child(row("hq-a", i, j, bar.into_any_element(), false, cx));
        }
    }
    if !q.waiting.is_empty() {
        col = col.child(section(&format!("Waiting · {}", c.waiting)));
        for (i, j) in q.waiting.iter().enumerate() {
            col = col.child(row("hq-w", i, j, div().into_any_element(), true, cx));
        }
    }
    if !q.failed.is_empty() {
        col = col.child(section("Failed"));
        for (i, j) in q.failed.iter().enumerate() {
            let why = dim(j.error.clone().unwrap_or_else(|| "failed".into()), 11.).text_color(rgb(pal().danger)).truncate();
            col = col.child(row("hq-f", i, j, why.into_any_element(), false, cx));
        }
    }
    if q.active.is_empty() && q.waiting.is_empty() && q.failed.is_empty() {
        col = col.child(dim("Nothing waiting: everything asked for is in the house.", 13.).pt(px(12.)));
    }
    col.into_any_element()
}

pub fn view(this: &mut WetOwl, snap: &Snapshot, window: &mut Window, cx: &mut Context<WetOwl>) -> AnyElement {
    this.want_favs(cx);
    let lib_tabs = div().flex().child(crate::mylib::tabs(this, window, cx));
    let tab = this.dl_house.on as usize;
    let me = cx.entity();
    let tabs = lumen_ui::controls::segmented_text("dl-tab", &["On This Computer", "The House's Queue"], 140., tab, move |i, _, cx| {
        me.update(cx, |this, cx| {
            this.dl_house.on = i == 1;
            cx.notify();
        })
    }, window);
    if tab == 1 {
        let body = house_queue(this, tabs.into_any_element(), window, cx);
        return div()
            .id("dl-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&this.nav.scroll)
            .pt(px(crate::TOP))
            .child(div().flex().flex_col().gap(px(18.)).px(px(28.)).pt(px(10.)).pb(px(26.)).child(lib_tabs).child(body))
            .into_any_element();
    }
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
        .items_center()
        .gap(px(14.))
        .child(div().flex().flex_col().gap(px(4.)).child(dim(format!("{} · {} on this computer · they play without a connection", songs(recs.len()), human_bytes(bytes)), 13.)))
        .child(div().flex_1())
        .child(tabs)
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
            .track_scroll(&this.nav.scroll)
        .pt(px(crate::TOP))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(18.))
                .px(px(28.))
                .pt(px(10.))
                .pb(px(26.))
                .child(lib_tabs)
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
