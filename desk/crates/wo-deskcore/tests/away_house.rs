//! A song found on YouTube played with a house behind it, end to end: found, heard, then
//! this person's, the list a queue on the house, and after half a minute the song kept there.
//! Opt-in, it asks YouTube, and only against a house of the test's own — never anybody's
//! account: `WO_TEST_SERVER=http://127.0.0.1:8795 WO_TEST_USER=… WO_TEST_PASSWORD=…
//! cargo test -p wo-deskcore --test away_house -- --ignored --nocapture`.
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::{Desk, Record};

fn until(d: &mut Desk, secs: f64, mut done: impl FnMut(&mut Desk) -> bool) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed().as_secs_f64() < secs {
        d.tick();
        if done(d) {
            return Some(t.elapsed());
        }
        sleep(Duration::from_millis(10));
    }
    None
}

fn video(r: &Record) -> String {
    match &r.audio {
        wo_deskcore::Audio::Away { video: Some(v), .. } => v.clone(),
        a => panic!("{a:?}"),
    }
}

#[test]
#[ignore]
fn found_heard_and_kept() {
    let (Ok(server), Ok(user), Ok(password)) = (std::env::var("WO_TEST_SERVER"), std::env::var("WO_TEST_USER"), std::env::var("WO_TEST_PASSWORD")) else {
        eprintln!("no test house named: skipped");
        return;
    };
    let home = std::env::temp_dir().join(format!("wo-away-house-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: before any thread reads the environment.
    unsafe {
        for (k, v) in [("WO_AUDIO", "off"), ("WO_CONTROLLERS", "off"), ("WO_RESUME", "off")] {
            std::env::set_var(k, v);
        }
        for k in ["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "WO_RECORDS"] {
            std::env::set_var(k, &home);
        }
    }
    let house = wo_house::House::sign_in(&server, &user, &password).expect("signed in to the test house");
    house.session.save().unwrap();
    let mut d = Desk::open(false);
    d.set_autoplay(false);
    assert!(until(&mut d, 10.0, |d| d.house_client().is_some()).is_some());

    let q = std::env::var("WO_TEST_SONG").unwrap_or_else(|_| "Tycho Awake".into());
    let t = Instant::now();
    let (hits, notes) = house.everything(&q, "song", "ytmusic").expect("a search");
    eprintln!("YouTube Music answered in {:?}: {} songs {notes:?}", t.elapsed(), hits.len());
    let songs: Vec<Record> = hits.iter().filter(|h| h.track.is_none()).take(2).map(Record::from_found).collect();
    assert!(songs.len() == 2 && songs.iter().all(|r| r.playable() && r.id < 0 && r.tags.outside), "{songs:?}");

    d.play_list("Found".into(), songs.clone(), 0);
    let first = until(&mut d, 15.0, |d| d.player().unwrap().position > 0.02).expect("sound");
    eprintln!("sound after {first:?}");
    assert!(d.listen_queue_id().is_none(), "not on the house before it is heard");

    // heard a few seconds: this person's, and known by the house's number
    let known = until(&mut d, 20.0, |d| d.player().unwrap().record.id > 0).expect("a number from the house");
    let r = d.player().unwrap().record;
    eprintln!("the house's record {} after {known:?}", r.id);
    assert!(!r.tags.outside && r.title == songs[0].title && d.player().unwrap().playing);

    // half a minute: handed in
    let kept = until(&mut d, 60.0, |_| {
        sleep(Duration::from_millis(400));
        house.track(r.id).is_ok_and(|t| t.ready())
    })
    .expect("kept on the house");
    eprintln!("kept after {kept:?} more");
    let mine = house.tracks("added", 0, 50).unwrap();
    assert!(mine.items.iter().any(|t| t.id == r.id), "in the library");
    let again = house.everything(&q, "song", "ytmusic").unwrap().0;
    let of = |r: &Record| again.iter().find(|f| f.id == video(r)).expect("found again").clone();
    assert_eq!(of(&songs[0]).mine, Some(true));
    assert_eq!(of(&songs[1]).mine, Some(false), "the one after it, not heard, is not");
    assert!(d.player().unwrap().playing);

    // the next one heard too: every song has its number, and the list is a queue there
    d.list_next();
    assert!(until(&mut d, 25.0, |d| d.listen_queue_id().is_some()).is_some(), "a queue on the house");
    assert_eq!(house.queue(d.listen_queue_id().unwrap()).unwrap().items.len(), 2);
    let _ = std::fs::remove_dir_all(&home);
}
