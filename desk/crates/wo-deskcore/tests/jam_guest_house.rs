//! A guest in a jam, end to end: the jam's queue is the guest's list, and what the guest
//! adds, takes off or moves there goes to the room's queue (it used to go to a queue of
//! the guest's own, so nobody else saw it and the next song put it back). The host is a
//! plain house client here. Opt-in, and only against a house of the test's own with two
//! accounts and a few ready records — never anybody's account:
//! `WO_TEST_SERVER=http://127.0.0.1:8795 WO_TEST_HOST=… WO_TEST_USER=… WO_TEST_PASSWORD=…
//!  cargo test -p wo-deskcore --test jam_guest_house -- --ignored --nocapture`.
use std::thread::sleep;
use std::time::{Duration, Instant};

use wo_deskcore::{Desk, Record};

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
fn a_guests_changes_go_to_the_room() {
    let (Ok(server), Ok(host_name), Ok(user), Ok(password)) =
        (std::env::var("WO_TEST_SERVER"), std::env::var("WO_TEST_HOST"), std::env::var("WO_TEST_USER"), std::env::var("WO_TEST_PASSWORD"))
    else {
        eprintln!("no test house named: skipped");
        return;
    };
    let home = std::env::temp_dir().join(format!("wo-jam-guest-{}", std::process::id()));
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
    // the host: a queue of four, a jam opened on it
    let host = wo_house::House::sign_in(&server, &host_name, &password).expect("host signed in");
    let tracks: Vec<i64> = (1..=8).filter(|&id| host.track(id).is_ok_and(|t| t.ready())).take(6).collect();
    assert!(tracks.len() >= 6, "six ready records on the test house");
    let q = host.queue_named("WetOwl Desk").unwrap();
    let room = host.queue_replace(q.id, &tracks[..4], 0).unwrap().id;
    let jam = host.jam_start(room).unwrap();

    // the guest: a Desk of its own sign-in, in the jam
    let guest = wo_house::House::sign_in(&server, &user, &password).expect("guest signed in");
    guest.session.save().unwrap();
    guest.jam_join(&jam.code).unwrap();
    let mut d = Desk::open(false);
    d.set_auto(false);
    d.set_autoplay(false);
    run(&mut d, 500);

    // the room's queue is the list, its first record playing
    let rq = guest.queue(room).unwrap();
    assert!(d.follow_queue(rq, tracks[0]), "the room's record is on its queue");
    run(&mut d, 500);
    assert_eq!(d.followed_queue(), Some(room));
    assert_eq!(ids_here(&d), &tracks[..4]);

    // added, taken off, moved here: so in the room
    let rec = |id: i64| Record::from_house(&guest.track(id).unwrap());
    d.list_add(rec(tracks[4]));
    d.list_play_next(rec(tracks[5]));
    run(&mut d, 1500);
    assert_eq!(ids_there(&host, room), ids_here(&d), "added here, in the room");
    assert!(ids_there(&host, room).contains(&tracks[4]) && ids_there(&host, room).contains(&tracks[5]));
    let at = ids_here(&d).iter().position(|&i| i == tracks[2]).unwrap();
    d.list_remove(at);
    d.list_move(1, 3);
    run(&mut d, 1500);
    assert_eq!(ids_there(&host, room), ids_here(&d), "taken off and moved here, so in the room");
    assert!(!ids_there(&host, room).contains(&tracks[2]));

    // nothing of the guest's own: no queue of its own was made or written
    let own = guest.queue_named("WetOwl Desk").unwrap();
    assert_ne!(own.id, room);
    assert!(own.items.is_empty(), "the guest's own queue untouched: {:?}", own.items.iter().map(|i| i.track.id).collect::<Vec<_>>());

    // the guest's place is not the room's: the host's cursor stays where the host put it
    let before = host.queue(room).unwrap().cursor_index;
    d.list_seek(30.0);
    run(&mut d, 1200);
    assert_eq!(host.queue(room).unwrap().cursor_index, before, "a guest does not move the room's place");

    // the host adds one: the guest's list follows
    host.queue_add(room, &[tracks[2]], false).unwrap();
    let rev = host.queue(room).unwrap().rev;
    d.queue_changed(room, Some(rev));
    run(&mut d, 1500);
    assert_eq!(ids_here(&d), ids_there(&host, room), "the host's change here");

    // the host's next record: played from the list as it is
    let next = ids_here(&d)[1];
    assert!(d.follow_record(next));
    run(&mut d, 300);
    assert_eq!(d.player().unwrap().at, 1);
    assert_eq!(ids_here(&d), ids_there(&host, room), "the list kept");

    // out of the jam: the list stays, here only
    d.unfollow_queue(room);
    assert_eq!(d.followed_queue(), None);
    let n = ids_there(&host, room).len();
    d.list_add(rec(tracks[0]));
    run(&mut d, 1000);
    assert_eq!(ids_there(&host, room).len(), n, "left: nothing more goes to the room");
    let _ = host.jam_leave(jam.id);
}
