//! WetOwl without its window, and with the laptop shut.
//!
//! Closing the window while the room plays keeps WetOwl running: an icon in the menu bar's
//! tray (StatusNotifierItem, Linux) brings the window back, plays / pauses, skips and quits.
//! Closing it with nothing playing quits, as does closing it where there is no tray to come
//! back from (Windows, a desktop without an SNI host).
//!
//! While the room plays, logind's lid switch is held (as the Flutter app's Keepalive):
//! closing the laptop does not suspend it and the music goes on with the screen shut. A
//! setting (on by default), kept in app.json as `lid_awake`.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wo_deskcore::Desk;

use crate::SharedDesk;

static KEEP_LID: AtomicBool = AtomicBool::new(true);
static TRAY_UP: AtomicBool = AtomicBool::new(false);

/// Keep the laptop awake with the lid shut while music plays.
pub fn lid_awake() -> bool {
    KEEP_LID.load(Ordering::Relaxed)
}

pub fn set_lid_awake(on: bool) {
    KEEP_LID.store(on, Ordering::Relaxed);
    crate::prefs::set_word("lid_awake", if on { "on" } else { "off" });
}

/// Whether a tray icon is up to bring a closed window back.
pub fn tray_up() -> bool {
    TRAY_UP.load(Ordering::Relaxed)
}

/// The room hears music: a list playing, or the booth's decks.
pub fn room_playing(d: &Desk) -> bool {
    d.now_playing().is_some_and(|n| n.1) || d.booth_mixing()
}

/// The lid keeper and (Linux) the tray, each on its own thread.
pub fn start(desk: SharedDesk) {
    KEEP_LID.store(crate::prefs::word("lid_awake").as_deref() != Some("off"), Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    let tray = tray::start(desk.clone());
    let _ = std::thread::Builder::new().name("background".into()).spawn(move || {
        let mut lid = Lid::default();
        #[cfg(target_os = "linux")]
        let mut shown = String::new();
        loop {
            let (playing, _said) = {
                let d = crate::lock(&desk);
                (room_playing(&d), d.now_playing().map(|n| format!("{}\u{1}{}\u{1}{}", n.0.title, n.0.artist, n.1)).unwrap_or_default())
            };
            lid.hold(playing && lid_awake());
            // the tray's menu and tooltip say what plays: told when it changes
            #[cfg(target_os = "linux")]
            if let Some(t) = &tray
                && _said != shown
            {
                shown = _said;
                t.update(|_| {});
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    });
}

/// logind's lid switch, held by `systemd-inhibit --what=handle-lid-switch … cat` reading our
/// pipe: the lock lives exactly as long as the pipe, so a crash lets go too.
#[derive(Default)]
struct Lid {
    #[cfg(target_os = "linux")]
    child: Option<std::process::Child>,
}

impl Lid {
    #[cfg(target_os = "linux")]
    fn hold(&mut self, on: bool) {
        use std::process::{Command, Stdio};
        if on == self.child.is_some() {
            return;
        }
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let _ = c.kill();
            let _ = c.wait();
            eprintln!("lid: let go");
            return;
        }
        match Command::new("systemd-inhibit")
            .args(["--what=handle-lid-switch", "--who=WetOwl", "--why=Playing music", "--mode=block", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => {
                eprintln!("lid: held while music plays");
                self.child = Some(c);
            }
            Err(e) => {
                // no systemd: nothing to hold; don't try again every tick
                eprintln!("lid: {e}");
                KEEP_LID.store(false, Ordering::Relaxed);
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    fn hold(&mut self, _on: bool) {}
}

#[cfg(target_os = "linux")]
mod tray {
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{CheckmarkItem, StandardItem};
    use ksni::{Icon, MenuItem, ToolTip};

    use super::TRAY_UP;
    use crate::{SharedDesk, lock, wake::Wake};

    pub struct Tray {
        desk: SharedDesk,
    }

    impl Tray {
        fn with(&self, f: impl FnOnce(&mut wo_deskcore::Desk)) {
            f(&mut lock(&self.desk));
            Wake.repaint();
        }
        fn now(&self) -> Option<(String, String, bool)> {
            let d = lock(&self.desk);
            let mixing = d.booth_mixing();
            d.now_playing().map(|n| (n.0.title.clone(), n.0.artist.clone(), n.1 || mixing))
        }
    }

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            "io.wetowl.WetOwl".into()
        }
        fn title(&self) -> String {
            "WetOwl".into()
        }
        fn icon_name(&self) -> String {
            "io.wetowl.WetOwl".into()
        }
        fn icon_pixmap(&self) -> Vec<Icon> {
            [include_bytes!("../data/icons/32.png").as_slice(), include_bytes!("../data/icons/64.png").as_slice()]
                .into_iter()
                .filter_map(|png| {
                    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
                    let (w, h) = img.dimensions();
                    let data = img.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                    Some(Icon { width: w as i32, height: h as i32, data })
                })
                .collect()
        }
        fn tool_tip(&self) -> ToolTip {
            let description = self.now().map(|(t, a, _)| if a.is_empty() { t } else { format!("{t} — {a}") }).unwrap_or_default();
            ToolTip { title: "WetOwl".into(), description, ..Default::default() }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            Wake.raise();
        }
        // a menu bar (Lumen's, a desktop's) coming and going: closing the window plays on
        // only while one shows the icon
        fn watcher_online(&self) {
            TRAY_UP.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
            TRAY_UP.store(false, std::sync::atomic::Ordering::Relaxed);
            true
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            let now = self.now();
            let playing = now.as_ref().is_some_and(|n| n.2);
            let mixing = lock(&self.desk).booth_mixing();
            let mut items: Vec<MenuItem<Self>> = vec![
                StandardItem { label: "Show WetOwl".into(), activate: Box::new(|_: &mut Self| Wake.raise()), ..Default::default() }.into(),
                MenuItem::Separator,
            ];
            if let Some((t, a, _)) = &now {
                let label = if a.is_empty() { t.clone() } else { format!("{t} — {a}") };
                items.push(StandardItem { label: label.replace('_', "__"), enabled: false, ..Default::default() }.into());
            }
            items.extend([
                StandardItem {
                    label: if playing { "Pause".into() } else { "Play".into() },
                    // the booth mixing by itself: the room is never stopped from here (as the media keys)
                    enabled: !mixing,
                    activate: Box::new(|t: &mut Self| t.with(|d| if d.player().is_some() { d.list_toggle_play() } else if !d.booth_mixing() { d.play_shelf(None) })),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Next".into(),
                    activate: Box::new(|t: &mut Self| t.with(|d| if d.booth_mixing() { d.mix_now() } else { d.list_next() })),
                    ..Default::default()
                }
                .into(),
                StandardItem { label: "Previous".into(), enabled: !mixing, activate: Box::new(|t: &mut Self| t.with(|d| d.list_back())), ..Default::default() }.into(),
                MenuItem::Separator,
                CheckmarkItem {
                    label: "Keep Playing with the Lid Closed".into(),
                    checked: super::lid_awake(),
                    activate: Box::new(|_: &mut Self| super::set_lid_awake(!super::lid_awake())),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem { label: "Quit WetOwl".into(), activate: Box::new(|_: &mut Self| Wake.quit()), ..Default::default() }.into(),
            ]);
            items
        }
    }

    pub fn start(desk: SharedDesk) -> Option<Handle<Tray>> {
        // up before any menu bar is fine: it registers once a watcher shows up
        TRAY_UP.store(true, std::sync::atomic::Ordering::Relaxed);
        match (Tray { desk }).assume_sni_available(true).spawn() {
            Ok(h) => Some(h),
            Err(e) => {
                TRAY_UP.store(false, std::sync::atomic::Ordering::Relaxed);
                eprintln!("tray: {e}");
                None
            }
        }
    }
}
