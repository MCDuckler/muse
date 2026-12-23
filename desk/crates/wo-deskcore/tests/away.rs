//! Songs not on the house, played as any other: a list goes on past one that will not
//! play, one whose sound is here is not asked for anywhere, and (opt-in, it asks YouTube)
//! click to sound: `cargo test -p wo-deskcore --test away -- --ignored --nocapture`.
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::{Audio, Desk, Record};

static TURN: Mutex<()> = Mutex::new(());

fn desk(name: &str) -> Desk {
    let home = std::env::temp_dir().join(format!("wo-away-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: one test at a time (TURN), before the Desk's threads.
    unsafe {
        for (k, v) in [("WO_AUDIO", "off"), ("WO_CONTROLLERS", "off"), ("WO_RESUME", "off"), ("WO_HOUSE", "off")] {
            std::env::set_var(k, v);
        }
        for k in ["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "WO_RECORDS"] {
            std::env::set_var(k, &home);
        }
    }
    let mut d = Desk::open(false);
    d.set_auto(false);
    d
}

fn until(d: &mut Desk, secs: f64, mut done: impl FnMut(&mut Desk) -> bool) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed().as_secs_f64() < secs {
        d.tick();
        if done(d) {
            return Some(t.elapsed());
        }
        sleep(Duration::from_millis(5));
    }
    None
}

fn away(id: i64, title: &str, video: Option<&str>) -> Record {
    Record { id, title: title.into(), seconds: 200, audio: Audio::Away { video: video.map(str::to_owned), found: None }, ..wo_deskcore::records::synth_rows()[0].clone() }
}

fn synth(id: i64) -> Record {
    Record { id, title: format!("Here {id}"), ..wo_deskcore::records::synth_rows()[0].clone() }
}

fn on(d: &Desk) -> String {
    d.player().map(|p| p.record.title).unwrap_or_default()
}

#[test]
fn a_list_goes_on_past_what_will_not_play() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = desk("past");
    // the one played cannot be had: the next that can plays
    d.play_list("List".into(), vec![away(-5001, "Gone", None), synth(-901), away(-5002, "Gone too", None), synth(-902)], 0);
    assert!(until(&mut d, 10.0, |d| on(d) == "Here -901" && d.player().unwrap().position > 0.5).is_some(), "on: {}", on(&d));
    // and the one waiting after it, which cannot either, is passed over
    assert!(until(&mut d, 10.0, |d| d.player().unwrap().next.is_some_and(|n| n.title == "Here -902")).is_some());

    // nothing plays at all: it stops trying, and says nothing plays
    d.play_list("Gone".into(), (0..8).map(|i| away(-6000 - i, &format!("Gone {i}"), None)).collect(), 0);
    until(&mut d, 3.0, |_| false);
    assert!(!d.player().unwrap().playing);

    one_streamed_before_plays_from_here(&mut d);
}

fn one_streamed_before_plays_from_here(d: &mut Desk) {
    let file = wo_house::tube::file("aaaaaaaaaaa").unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=d=30", "-c:a", "aac"]).arg(&file).status().is_ok_and(|s| s.success());
    if !ok {
        return eprintln!("no ffmpeg: skipped");
    }
    d.play_list("One".into(), vec![away(-7001, "Kept", Some("aaaaaaaaaaa"))], 0);
    assert!(until(d, 5.0, |d| d.player().unwrap().position > 0.3).is_some());
    let v = d.snapshot().decks[0].clone();
    assert!(v.playing && !v.waiting);
}

#[test]
#[ignore]
fn click_to_sound() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = desk("live");
    let songs = ["dQw4w9WgXcQ", "kJQP7kiw5Fk", "9bZkp7q19f0", "fJ9rUzIMcZQ", "hTWKbfoikeg", "JGwWNGJdvx8", "RgKAFK5djSk", "OPf0YbXqDm0", "60ItHLz5WEA", "YQHsXMglC9A"];
    let list: Vec<Record> = songs.iter().enumerate().map(|(i, v)| away(-8000 - i as i64, v, Some(v))).collect();
    // (the deck's last place is read until its next block: the new record's start is waited for)
    let mut began = false;
    let mut playing = move |d: &mut Desk| {
        let p = d.player().unwrap().position;
        began |= p < 0.02;
        let on = began && p > 0.02 && p < 5.0;
        began &= !on;
        on
    };
    d.play_list("Live".into(), list.clone(), 0);
    let first = until(&mut d, 15.0, &mut playing).expect("sound");
    eprintln!("the first: {first:?}");
    // skipped through quickly: only the last is waited for
    for i in 1..9 {
        d.play_at(i);
        until(&mut d, 0.15, |_| false);
    }
    d.play_at(9);
    eprintln!("after nine skips: {:?}", until(&mut d, 15.0, &mut playing).expect("sound"));
    // far into one just begun: it waits, and plays from there
    d.play_at(3);
    d.list_seek(120.0);
    let at = until(&mut d, 20.0, |d| d.player().unwrap().position > 120.1).expect("sound at two minutes");
    eprintln!("to two minutes in: {at:?}");
    for (i, v) in songs.iter().enumerate().take(3) {
        let _ = std::fs::remove_file(wo_house::tube::file(v).unwrap());
        d.play_at(i);
        eprintln!("{v}: {:?}", until(&mut d, 15.0, &mut playing).expect("sound"));
    }
}
