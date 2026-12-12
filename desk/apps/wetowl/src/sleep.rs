//! The sleep timer (the toolbar's moon): the music stops after a while, or when the song
//! playing ends.
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use lumen_ui::menu::{self, Item};
use wo_deskcore::Snapshot;

use crate::{WetOwl, lock};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    At(Instant),
    /// When this record has played to its end (its id).
    EndOf(i64),
    /// Done: held stopped a moment (a record still loading would start by itself).
    Hold(Instant),
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = wetowl, no_json)]
/// Minutes; 0 off, u32::MAX the end of the song.
pub struct SleepDo(pub u32);

impl WetOwl {
    pub fn on_sleep_do(&mut self, a: &SleepDo, _: &mut Window, cx: &mut Context<Self>) {
        self.sleep = match a.0 {
            0 => None,
            u32::MAX => lock(&self.desk).player().map(|p| Sleep::EndOf(p.record.id)),
            m => Some(Sleep::At(Instant::now() + Duration::from_secs(m as u64 * 60))),
        };
        self.toast(match self.sleep {
            None => "Sleep timer off".to_string(),
            Some(Sleep::EndOf(_)) => "The music stops when this song ends".to_string(),
            Some(Sleep::At(_)) => format!("The music stops in {} minutes", a.0),
            Some(Sleep::Hold(_)) => String::new(),
        });
        cx.notify();
    }

    /// Each frame: the music stopped when the time has come.
    pub fn sleep_tick(&mut self, snap: &Snapshot) {
        let Some(s) = self.sleep else { return };
        let Some(p) = snap.player.as_ref() else {
            self.sleep = None;
            return;
        };
        let due = match s {
            Sleep::At(t) => Instant::now() >= t,
            // its last moment, before the crossfade into the next begins (or already the next)
            Sleep::EndOf(id) => p.record.id != id || (p.length > 0. && p.position >= p.length - p.fade.max(0.) - 0.3),
            Sleep::Hold(t) => {
                if p.playing {
                    lock(&self.desk).list_set_playing(false);
                }
                if t.elapsed() > Duration::from_secs(3) {
                    self.sleep = None;
                }
                return;
            }
        };
        if due {
            self.sleep = Some(Sleep::Hold(Instant::now()));
            lock(&self.desk).list_set_playing(false);
            self.toast("Sleep timer: the music stopped");
        }
    }

    /// The moon's words: what is set.
    pub fn sleep_label(&self) -> String {
        match self.sleep {
            None | Some(Sleep::Hold(_)) => "Sleep Timer".into(),
            Some(Sleep::EndOf(_)) => "Sleep: at the end of this song".into(),
            Some(Sleep::At(t)) => {
                let left = t.saturating_duration_since(Instant::now()).as_secs();
                format!("Sleep in {}:{:02}", left / 60, left % 60)
            }
        }
    }
}

pub fn open_menu(on: bool, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let mut items: Vec<Item> = [15, 30, 45, 60, 90].iter().map(|&m| Item::new(format!("{m} Minutes"), SleepDo(m))).collect();
    items.push(Item::new("End of This Song", SleepDo(u32::MAX)));
    if on {
        items.push(Item::Separator);
        items.push(Item::new("Turn Off", SleepDo(0)));
    }
    menu::open(window, at, items, cx);
}
