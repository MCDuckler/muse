//! The Desk as Windows' music player (System Media Transport Controls): the media flyout and
//! the lock screen show the record the room hears with its cover; the media keys and the
//! flyout's buttons drive Listen mode (play / pause / next / back / seek). In the booth (no
//! list) Pause is refused, so a media key can't stop a set. The Linux side is mpris.rs.
//!
//! The controls come from a MediaPlayer kept for them alone (its own playing turned off): no
//! window handle needed. Its own thread, as mpris.rs: commands take the Desk's lock briefly
//! (never from frame code), and every half second the state is read and shown.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties};
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::core::HSTRING;
use wo_deskcore::Desk;

use crate::wake::Wake;

#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    id: i64,
    title: String,
    artist: String,
    album: String,
    length: f64,
    playing: bool,
    list: bool,
}

/// 100 ns ticks, as WinRT counts time.
fn span(secs: f64) -> TimeSpan {
    TimeSpan { Duration: (secs.max(0.0) * 1e7) as i64 }
}

pub fn start(desk: Arc<Mutex<Desk>>, wake: Wake) {
    let _ = std::thread::Builder::new().name("smtc".into()).spawn(move || {
        if let Err(e) = run(desk, wake) {
            eprintln!("smtc: {e}");
        }
    });
}

fn with(desk: &Arc<Mutex<Desk>>, wake: &Wake, f: impl FnOnce(&mut Desk)) {
    if let Ok(mut d) = desk.lock() {
        f(&mut d);
    }
    wake.repaint();
}

/// The record's cover as a PNG in the temp folder (the flyout reads a file).
fn cover_file(desk: &mut Desk, rec: &wo_deskcore::Record) -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join(format!("wetowl-cover-{}.png", rec.id));
    if !path.exists() {
        let c = desk.cover(rec)?;
        let img = image::RgbaImage::from_raw(c.side, c.side, c.rgba.clone())?;
        img.save(&path).ok()?;
    }
    Some(path)
}

fn run(desk: Arc<Mutex<Desk>>, wake: Wake) -> windows::core::Result<()> {
    unsafe {
        // this thread in the multithreaded apartment (WinRT calls from it, events on others)
        let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
    let player = MediaPlayer::new()?;
    player.CommandManager()?.SetIsEnabled(false)?;
    let smtc: SystemMediaTransportControls = player.SystemMediaTransportControls()?;
    smtc.SetIsEnabled(true)?;
    smtc.SetIsPlayEnabled(true)?;
    smtc.SetIsPauseEnabled(true)?;
    smtc.SetIsNextEnabled(true)?;
    smtc.SetIsPreviousEnabled(true)?;
    smtc.SetIsStopEnabled(true)?;

    let (d1, w1) = (desk.clone(), wake.clone());
    smtc.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, args| {
        let Some(args) = args.as_ref() else { return Ok(()) };
        let b = args.Button()?;
        with(&d1, &w1, |d| {
            let list = d.player().is_some();
            match b {
                SystemMediaTransportControlsButton::Play => {
                    if list {
                        d.list_set_playing(true)
                    } else {
                        d.play_shelf(None)
                    }
                }
                // a set is not stopped by a key: only a list pauses
                SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop if list => d.list_set_playing(false),
                SystemMediaTransportControlsButton::Next => d.list_next(),
                SystemMediaTransportControlsButton::Previous => d.list_back(),
                _ => {}
            }
        });
        Ok(())
    }))?;
    let (d2, w2) = (desk.clone(), wake.clone());
    smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<SystemMediaTransportControls, PlaybackPositionChangeRequestedEventArgs>::new(move |_, args| {
        let Some(args) = args.as_ref() else { return Ok(()) };
        let at = args.RequestedPlaybackPosition()?.Duration as f64 / 1e7;
        with(&d2, &w2, |d| d.list_seek(at));
        Ok(())
    }))?;

    let mut shown = Now::default();
    let mut ticks = 0u32;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let (now, position, art) = {
            let Ok(mut d) = desk.lock() else { continue };
            let list = d.player().is_some();
            match d.now_playing() {
                Some((rec, playing, position, length)) => {
                    let art = if rec.id != shown.id { cover_file(&mut d, &rec) } else { None };
                    (Now { id: rec.id, title: rec.title.clone(), artist: rec.artist.clone(), album: rec.tags.album.clone(), length, playing, list }, position, art)
                }
                None => (Now::default(), 0.0, None),
            }
        };
        let record_changed = now.id != shown.id || now.title != shown.title;
        if record_changed {
            let du = smtc.DisplayUpdater()?;
            du.ClearAll()?;
            if now.id != 0 || !now.title.is_empty() {
                du.SetType(MediaPlaybackType::Music)?;
                let mp = du.MusicProperties()?;
                mp.SetTitle(&HSTRING::from(now.title.as_str()))?;
                mp.SetArtist(&HSTRING::from(now.artist.as_str()))?;
                mp.SetAlbumTitle(&HSTRING::from(now.album.as_str()))?;
                if let Some(p) = art
                    && let Ok(file) = StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str())).and_then(|op| op.get())
                {
                    du.SetThumbnail(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
                }
            }
            du.Update()?;
        }
        if record_changed || now.playing != shown.playing || now.list != shown.list {
            smtc.SetPlaybackStatus(match (now.id != 0 || !now.title.is_empty(), now.playing) {
                (false, _) => MediaPlaybackStatus::Closed,
                (true, true) => MediaPlaybackStatus::Playing,
                (true, false) => MediaPlaybackStatus::Paused,
            })?;
            // the booth's set: no pause from a key (Play stays: it starts a list)
            smtc.SetIsPauseEnabled(now.list)?;
            smtc.SetIsStopEnabled(now.list)?;
        }
        // the timeline: on a change, and every few seconds while it plays
        ticks += 1;
        if record_changed || now.playing != shown.playing || (now.playing && ticks % 6 == 0) {
            let tl = SystemMediaTransportControlsTimelineProperties::new()?;
            tl.SetStartTime(span(0.0))?;
            tl.SetEndTime(span(now.length))?;
            tl.SetMinSeekTime(span(0.0))?;
            tl.SetMaxSeekTime(span(now.length))?;
            tl.SetPosition(span(position))?;
            smtc.UpdateTimelineProperties(&tl)?;
        }
        shown = now;
        // the player kept alive with the controls (dropped, they go)
        let _ = &player;
    }
}
