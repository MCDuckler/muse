//! WetOwl: the music player and the DJ desk in one app, on GPUI + lumen-ui, so it looks like
//! Lumen's own apps (Files). Lumen's Music app on Linux; the same app, same look, standalone
//! on Windows. Plan: ~/.claude/plans/wetowl-music-player.md.
//!
//! P0 spike: the window and its sidebar (Music | Perform), the Desk core ticking on its own
//! clock, and the booth's two rekordbox waveform lanes drawn through a GPUI canvas at the
//! display's rate, with the frame times shown (and printed by `--smoke SECS`).
//!
//! Flags: `--page music|booth`, `--autoplay` (the Desk's bench start: records on both decks,
//! playing), `--smoke SECS` (quit after SECS, printing frame stats), `--size WxH`.

mod booth;
mod frames;
mod music;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use gpui::{App, Context, FocusHandle, Render, Window, actions, div, prelude::*, px, rgb};
use lumen_ui::{chrome, theme::*};
use wo_deskcore::Desk;

actions!(wetowl, [Quit]);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Music,
    Booth,
}

impl Page {
    fn named(s: &str) -> Option<Page> {
        match s {
            "music" | "listen" => Some(Page::Music),
            "booth" | "perform" => Some(Page::Booth),
            _ => None,
        }
    }
}

pub type SharedDesk = Arc<Mutex<Desk>>;

pub fn lock(desk: &SharedDesk) -> std::sync::MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|e| e.into_inner())
}

struct WetOwl {
    desk: SharedDesk,
    page: Page,
    focus: FocusHandle,
    frames: frames::Frames,
}

impl WetOwl {
    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }
}

impl Render for WetOwl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames.mark();
        // Decks moving: draw every frame the display gives; else the slow refresh below.
        let moving = {
            let d = lock(&self.desk);
            let s = d.snapshot();
            s.decks.iter().any(|k| k.playing) || s.player.as_ref().is_some_and(|p| p.playing)
        };
        if moving {
            window.request_animation_frame();
        }
        let item = |id: &'static str, sym: &str, label: &'static str, page: Page, current: Page| {
            chrome::sidebar_item(id, sym, label, page == current).on_click(cx.listener(move |this, _, _, cx| this.set_page(page, cx)))
        };
        let content = match self.page {
            Page::Music => music::page(&self.desk).into_any_element(),
            Page::Booth => booth::page(&self.desk).into_any_element(),
        };
        chrome::window_root()
            .key_context("WetOwl")
            .track_focus(&self.focus)
            .child(
                chrome::sidebar_pane(window)
                    .child(chrome::sidebar_section("Music", true))
                    .child(item("nav-music", "audio-x-generic", "Listen Now", Page::Music, self.page))
                    .child(chrome::sidebar_section("Perform", false))
                    .child(item("nav-booth", "media-playlist-shuffle", "Booth", Page::Booth, self.page)),
            )
            .child(
                chrome::main_column()
                    .child(
                        chrome::toolbar()
                            .child(chrome::title(match self.page {
                                Page::Music => "Listen Now",
                                Page::Booth => "Booth",
                            }))
                            .child(div().flex_1())
                            .child(chrome::caption_buttons(window)),
                    )
                    .child(div().flex_1().min_h_0().child(content))
                    .child(
                        chrome::status_bar()
                            .text_size(px(11.))
                            .text_color(rgb(pal().text_dim))
                            .child(self.frames.summary()),
                    ),
            )
    }
}

/// The Desk's own clock, as the egui Desk's: a tick every few ms (sooner when a controller
/// rings), whatever the window does.
fn keep_time(desk: SharedDesk, stop: Arc<AtomicBool>) {
    let bell = lock(&desk).doorbell();
    thread::Builder::new()
        .name("desk clock".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                lock(&desk).tick();
                match &bell {
                    Some(b) => {
                        if b.wait(Duration::from_millis(4)) {
                            thread::sleep(Duration::from_millis(1).saturating_sub(t0.elapsed()));
                        }
                    }
                    None => thread::sleep(Duration::from_millis(4)),
                }
            }
        })
        .expect("desk clock");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
    let page = flag("--page").as_deref().and_then(Page::named).unwrap_or(Page::Booth);
    let autoplay = args.iter().any(|a| a == "--autoplay");
    let smoke: Option<f64> = flag("--smoke").and_then(|s| s.parse().ok());
    let (w, h) = flag("--size")
        .and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
        .unwrap_or((1440.0, 900.0));

    let desk: SharedDesk = Arc::new(Mutex::new(Desk::open(autoplay)));
    let stop = Arc::new(AtomicBool::new(false));
    keep_time(desk.clone(), stop.clone());

    lumen_ui::app::application().run(move |cx: &mut App| {
        lumen_ui::app::init(cx);
        lumen_ui::menu::bind_keys(cx);
        cx.bind_keys([gpui::KeyBinding::new("ctrl-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let options = lumen_ui::app::window_options("io.wetowl.WetOwl", w, h, cx);
        let desk = desk.clone();
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                lumen_ui::app::watch_appearance(window);
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                // Nothing moving: still look at the Desk a few times a second (a record
                // arriving, the house answering).
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_millis(250)).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                WetOwl { desk, page, focus, frames: frames::Frames::default() }
            })
        })
        .detach();
        if let Some(secs) = smoke {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
                let _ = cx.update(|cx| {
                    println!("{}", frames::REPORT.lock().unwrap());
                    cx.quit();
                });
            })
            .detach();
        }
        cx.activate(true);
    });
    stop.store(true, Ordering::Relaxed);
}
