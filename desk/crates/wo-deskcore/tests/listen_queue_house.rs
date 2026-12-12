//! The list playing kept on a house as a queue, end to end: made, Play Next, Add, taken
//! off, moved, shuffled, the place told, a change made elsewhere laid over the list.
//! Opt-in, and only against a house of the test's own (its library a few ready records) —
//! never anybody's account:
//! `WO_TEST_SERVER=http://127.0.0.1:8795 WO_TEST_USER=… WO_TEST_PASSWORD=…
//!  cargo test -p wo-deskcore --test listen_queue_house -- --ignored --nocapture`.
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::{Desk, Origin};

fn run(d: &mut Desk, ms: u64) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(ms) {
        d.tick();
        sleep(Duration::from_millis(20));
    }
}

fn ids_here(d: &Desk) -> Vec<i64> {
    let (l, _) = d.list_records().expect("a list playing");
    l.iter().map(|r| r.id).collect()
}

fn ids_there(h: &wo_house::House, q: i64) -> Vec<i64> {
    h.queue(q).unwrap().items.iter().map(|i| i.track.id).collect()
}

#[test]
#[ignore]
fn the_list_is_kept_on_the_house() {
    let (Ok(server), Ok(user), Ok(password)) = (std::env::var("WO_TEST_SERVER"), std::env::var("WO_TEST_USER"), std::env::var("WO_TEST_PASSWORD")) else {
        eprintln!("no test house named: skipped");
        return;
    };
    let home = std::env::temp_dir().join(format!("wo-queue-house-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: before any thread reads the environment.
    unsafe {
        std::env::set_var("WO_AUDIO", "off");
        std::env::set_var("WO_CONTROLLERS", "off");
        std::env::set_var("WO_RESUME", "off");
        std::env::set_var("WO_RECORDS", &home);
        std::env::set_var("XDG_CONFIG_HOME", &home);
        std::env::set_var("XDG_CACHE_HOME", &home);
        std::env::set_var("XDG_DATA_HOME", &home);
    }
    let house = wo_house::House::sign_in(&server, &user, &password).expect("signed in to the test house");
    // kept as this Desk's own sign-in (in the test's own folder), so a second Desk opened
    // below signs in by itself and takes the session up
    house.session.save().unwrap();
    let mut d = Desk::open(false);
    d.set_auto(false);
    d.set_autoplay(false);
    let t0 = Instant::now();
    while (d.library().loading || d.library().rows.len() < 6) && t0.elapsed() < Duration::from_secs(20) {
        run(&mut d, 100);
    }
    let recs: Vec<_> = d.library().rows.iter().filter(|r| r.playable()).cloned().collect();
    assert!(recs.len() >= 6, "six ready records on the test house");
    let list: Vec<_> = recs[..4].to_vec();
    let (e, f) = (recs[4].clone(), recs[5].clone());

    // made: a queue of the list's name with its records, the cursor on the first
    d.play_list("Queue test".into(), list.clone(), 0);
    run(&mut d, 1500);
    let q = d.listen_queue_id().expect("the list kept on the house");
    assert_eq!(ids_there(&house, q), ids_here(&d));

    // Play Next twice: in the order pressed, after the record playing; Add: at the end
    d.list_play_next(e.clone());
    d.list_play_next(f.clone());
    d.list_add(list[1].clone());
    run(&mut d, 1500);
    let here = ids_here(&d);
    assert_eq!(&here[..3], &[list[0].id, e.id, f.id]);
    assert_eq!(*here.last().unwrap(), list[1].id);
    assert_eq!(ids_there(&house, q), here);
    let v = d.player().unwrap();
    assert_eq!(&v.origins[..2], &[Origin::Next, Origin::Next], "Play Next rows named so");

    // taken off, moved
    d.list_remove(2);
    d.list_move(1, 3);
    run(&mut d, 1500);
    assert_eq!(ids_there(&house, q), ids_here(&d));

    // shuffled: what comes is dealt, here and there alike; and back
    d.list_set_shuffle(true);
    run(&mut d, 1500);
    assert_eq!(ids_there(&house, q), ids_here(&d));
    d.list_set_shuffle(false);
    run(&mut d, 1500);
    assert_eq!(ids_there(&house, q), ids_here(&d));

    // a new record: the place told
    let next_id = ids_here(&d)[1];
    d.list_next();
    run(&mut d, 2500);
    let cur = house.queue(q).unwrap();
    assert_eq!(cur.items[cur.cursor_index as usize].track.id, next_id, "the house knows the record playing");

    // a change made on another device: read again and laid over, the record playing on
    let playing = d.player().unwrap().record.id;
    house.queue_add(q, &[list[3].id], false).unwrap();
    let rev = house.queue(q).unwrap().rev;
    d.queue_changed(q, Some(rev));
    run(&mut d, 2000);
    assert_eq!(ids_there(&house, q), ids_here(&d), "another device's song came in");
    assert_eq!(d.player().unwrap().record.id, playing, "the record playing went on");

    // Clear Up Next: only what has played and the record playing stay
    d.list_clear(false);
    run(&mut d, 1500);
    assert_eq!(ids_there(&house, q), ids_here(&d));
    assert_eq!(ids_here(&d).len(), d.player().unwrap().at + 1);
    eprintln!("queue {q} kept in step through every change");

    // closed and opened again: the list comes back as the list (not the Auto DJ mixing)
    d.list_play_next(e.clone());
    run(&mut d, 7000);
    let before = ids_here(&d);
    drop(d);
    // SAFETY: the first Desk's threads read no environment from here on.
    unsafe { std::env::remove_var("WO_RESUME") };
    let mut d = Desk::open(false);
    run(&mut d, 4000);
    assert_eq!(d.listen_queue_id(), Some(q), "the same queue taken up");
    assert_eq!(ids_here(&d), before, "the list as it was");
    eprintln!("taken up again after a restart");
}
