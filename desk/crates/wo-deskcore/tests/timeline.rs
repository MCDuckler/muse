//! The desktop's timeline (Lumen's live wallpaper) follows what the room hears in every way
//! of playing: the master while it plays, the other deck when only it plays, nothing
//! playing the master standing still.
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::Desk;

fn settle(d: &mut Desk, ms: u64) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(ms) {
        d.tick();
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_timeline_follows_the_deck_the_room_hears() {
    let empty = std::env::temp_dir().join(format!("wo-no-records-timeline-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    // SAFETY: set before any thread of this test reads the environment.
    unsafe {
        std::env::set_var("WO_AUDIO", "off");
        std::env::set_var("WO_CONTROLLERS", "off");
        std::env::set_var("WO_RECORDS", &empty);
        std::env::set_var("WO_HOUSE", "off");
        std::env::set_var("XDG_CONFIG_HOME", &empty);
    }
    let mut d = Desk::open(true);
    d.set_auto(false);
    settle(&mut d, 300);
    let s = d.snapshot();
    let master = s.decks.iter().position(|k| k.master).unwrap_or(0);
    let other = 1 - master;
    let title = |d: &Desk| d.timeline().and_then(|t| t.facts.title.clone());
    // both playing (the bench): the master's record
    for k in 0..2 {
        if !d.snapshot().decks[k].playing {
            d.toggle_play(k);
        }
    }
    settle(&mut d, 200);
    let t = d.timeline().expect("a timeline while the decks play");
    assert!(t.playing);
    assert_eq!(title(&d), Some(s.decks[master].record.title.clone()));
    // the master stopped, the other still playing: the other's record, playing
    d.toggle_play(master);
    settle(&mut d, 200);
    let t = d.timeline().expect("a timeline while one deck plays");
    assert!(t.playing, "the room still hears the other deck");
    assert_eq!(title(&d), Some(s.decks[other].record.title.clone()));
    // both stopped: the master (whichever the Desk holds now), standing still
    d.toggle_play(other);
    settle(&mut d, 200);
    let t = d.timeline().expect("a timeline while nothing plays");
    assert!(!t.playing);
}
