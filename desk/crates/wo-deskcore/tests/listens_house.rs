//! What the room hears, told to a house, end to end: a house record played from a list
//! (named by what put it on) and the same record played in the booth, each a listen when
//! it ends. Opt-in, and only against a house of the test's own — never anybody's account:
//! `WO_TEST_SERVER=http://127.0.0.1:8791 WO_TEST_USER=… WO_TEST_PASSWORD=…
//!  cargo test -p wo-deskcore --test listens_house -- --ignored`.
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::Desk;
use wo_deskcore::listens::Source;

fn run(d: &mut Desk, ms: u64) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(ms) {
        d.tick();
        sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore]
fn what_the_room_hears_reaches_the_house() {
    let (Ok(server), Ok(user), Ok(password)) = (std::env::var("WO_TEST_SERVER"), std::env::var("WO_TEST_USER"), std::env::var("WO_TEST_PASSWORD")) else {
        eprintln!("no test house named: skipped");
        return;
    };
    let home = std::env::temp_dir().join(format!("wo-listens-house-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: before any thread reads the environment.
    unsafe {
        std::env::set_var("WO_AUDIO", "off");
        std::env::set_var("WO_CONTROLLERS", "off");
        std::env::set_var("WO_RESUME", "off");
        std::env::set_var("WO_RECORDS", &home);
        std::env::set_var("XDG_CONFIG_HOME", &home);
        std::env::set_var("XDG_CACHE_HOME", &home);
    }
    let house = wo_house::House::sign_in(&server, &user, &password).expect("signed in to the test house");
    let mut d = Desk::open(false);
    d.set_auto(false);
    d.use_session(house.session.clone());
    let t0 = Instant::now();
    while (d.library().loading || d.library().rows.is_empty()) && t0.elapsed() < Duration::from_secs(20) {
        run(&mut d, 100);
    }
    let rec = d.library().rows.iter().find(|r| r.playable()).cloned().expect("a ready record on the test house");

    // from a list: heard a few seconds, then to near its end — heard through
    d.play_list("Test list".into(), vec![rec.clone()], 0);
    d.set_list_source(Source::new("playlist", Some(99)));
    let t0 = Instant::now();
    while !d.snapshot().decks[d.master()].playing && t0.elapsed() < Duration::from_secs(30) {
        run(&mut d, 100);
    }
    run(&mut d, 4000);
    let len = d.snapshot().decks[d.master()].length;
    let m = d.master();
    d.seek_to(m, len - 12.0);
    run(&mut d, 3000);
    d.stop_list();
    d.listens_close();
    run(&mut d, 1500);

    // in the booth, by hand, cut short: a booth listen (which the house does not hold against it)
    d.load(1, rec.clone());
    let t0 = Instant::now();
    while d.snapshot().decks[1].decoded < 0.05 && t0.elapsed() < Duration::from_secs(30) {
        run(&mut d, 100);
    }
    d.set_crossfader(1.0);
    d.toggle_play(1);
    run(&mut d, 4000);
    d.listens_close();
    run(&mut d, 1500);
    eprintln!("played {} twice; the house's diary says the rest", rec.title);
}
