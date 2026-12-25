//! The crate's house calls (recommend, dismiss, the cue check) against a house of the test's
//! own: the paths and bodies the server's routes take, the answers as they come (no account
//! is touched).
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use wo_house::{House, Session};

/// What the house was asked: the method, the path, the body.
type Asked = Arc<Mutex<Vec<(String, String, Value)>>>;

/// A house that answers each path from `answers` (by its start) and keeps what it was asked.
fn fake(answers: Vec<(&'static str, &'static str, Value)>) -> (String, Asked) {
    let asked = Arc::new(Mutex::new(vec![]));
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let kept = asked.clone();
    std::thread::spawn(move || {
        for conn in l.incoming().flatten() {
            let mut r = BufReader::new(conn.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            let (mut len, mut h) = (0usize, String::new());
            while r.read_line(&mut h).is_ok_and(|n| n > 0) && h.trim() != "" {
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
                h.clear();
            }
            let mut body = vec![0; len];
            let _ = r.read_exact(&mut body);
            let mut p = line.split_whitespace();
            let (method, path) = (p.next().unwrap_or("").to_owned(), p.next().unwrap_or("").to_owned());
            kept.lock().unwrap().push((method.clone(), path.clone(), serde_json::from_slice(&body).unwrap_or_default()));
            let answer = answers.iter().find(|(m, pre, _)| *m == method && path.starts_with(pre)).map(|a| a.2.to_string()).unwrap_or_else(|| "{}".into());
            let mut c = conn;
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
        }
    });
    (format!("http://127.0.0.1:{port}"), asked)
}

fn track(id: i64, title: &str) -> Value {
    json!({"id": id, "title": title, "artists": ["Someone"], "state": "ready", "bpm": 124.0, "duration_ms": 200000})
}

#[test]
fn the_crate_asks_the_house_as_its_routes_take_it() {
    let (server, asked) = fake(vec![
        ("GET", "/recommend", json!({"items": [
            {"where": "library", "why": "same mood", "track": track(7, "Seven")},
            {"where": "house", "why": "", "track": track(8, "Eight")},
            {"where": "new", "why": "elsewhere", "hit": {"videoId": "x"}},
        ], "seeds": []})),
        ("GET", "/booth/check", json!({"items": [
            {"track": track(1, "One"), "hand_pads": {}, "grid": "ok", "note": null, "checked_at": "2026-11-07T10:00:00"},
            {"track": track(2, "Two"), "hand_pads": {}, "grid": null, "note": null, "checked_at": null},
        ], "checked": 1})),
    ]);
    let h = House::new(Session { server, token: "t".into(), user: None });
    let picks = h.recommend(&[3, 4], &[9], 0.5, 20).unwrap();
    assert_eq!(picks.iter().map(|p| p.track.as_ref().unwrap().id).collect::<Vec<_>>(), vec![7, 8], "a record found elsewhere is not one to play");
    assert_eq!((picks[0].where_.as_str(), picks[0].why.as_str(), picks[1].where_.as_str()), ("library", "same mood", "house"));
    h.dismiss_pick(8).unwrap();
    let checks = h.cue_checks(40).unwrap();
    assert_eq!(checks.len(), 2);
    assert!(checks[0].checked_at.is_some() && checks[0].grid.as_deref() == Some("ok") && checks[1].checked_at.is_none());
    h.check_cues(2, "half", &[(1, 12_000, true), (4, 190_500, false)]).unwrap();
    h.uncheck_cues(2).unwrap();
    let a = asked.lock().unwrap();
    assert_eq!(a[0].1, "/recommend?seeds=3%2C4&fresh=0.5&limit=20&exclude=9");
    assert_eq!((a[1].0.as_str(), a[1].1.as_str(), a[1].2.clone()), ("POST", "/recommend/dismiss", json!({"track_id": 8})));
    assert_eq!(a[2].1, "/booth/check?n=40");
    assert_eq!((a[3].0.as_str(), a[3].1.as_str()), ("PUT", "/booth/check/2"));
    assert_eq!(a[3].2, json!({"grid": "half", "pads": {"1": {"ms": 12000, "auto": true}, "4": {"ms": 190500, "auto": false}}}), "as the route takes a pad");
    assert_eq!((a[4].0.as_str(), a[4].1.as_str()), ("DELETE", "/booth/check/2"));
}

#[test]
fn a_listen_goes_to_the_house_as_its_route_takes_it() {
    let (server, asked) = fake(vec![("POST", "/listens", json!({"id": 1, "started_at": "x", "score": 3}))]);
    let h = House::new(Session { server, token: "t".into(), user: None });
    let full = wo_house::Listen {
        track_id: 12, ms_played: 190_000, completed: true, started_at: 1_765_500_000.5,
        source: Some("station".into()), source_id: Some("4".into()), position: Some(2),
    };
    h.listen(&full).unwrap();
    h.listen(&wo_house::Listen { source: None, source_id: None, position: None, ..full }).unwrap();
    let a = asked.lock().unwrap();
    assert_eq!((a[0].0.as_str(), a[0].1.as_str()), ("POST", "/listens"));
    assert_eq!(a[0].2, json!({"track_id": 12, "ms_played": 190000, "completed": true, "started_at": 1765500000.5,
                              "source": "station", "source_id": "4", "position": 2}));
    assert_eq!(a[1].2, json!({"track_id": 12, "ms_played": 190000, "completed": true, "started_at": 1765500000.5}),
               "nothing said is left out, not sent as null");
}

#[test]
fn the_diary_spotify_and_made_lists_as_the_routes_take_them() {
    let (server, asked) = fake(vec![
        ("GET", "/scrobbling", json!({"listenbrainz": {"connected": true, "name": "joe_lb", "sent": 12, "owed": 3, "last_sent": null, "error": null}})),
        ("PUT", "/scrobbling/listenbrainz", json!({"listenbrainz": {"connected": true, "name": "joe_lb", "sent": 0, "owed": 40}, "history": 40})),
        ("GET", "/spotify/account", json!({"configured": true, "reason": null, "account": {"display_name": "Joe", "needs_relink": true, "missing_scopes": ["user-top-read"]}})),
        ("GET", "/spotify/authorize", json!({"url": "https://accounts.spotify.com/authorize?x=1"})),
        ("GET", "/discover/lists", json!({"items": [{"slug": "lb:weekly-exploration", "name": "Weekly Exploration", "blurb": "b", "tracks": [track(5, "Five")]}], "building": false})),
    ]);
    let h = House::new(Session { server, token: "t".into(), user: None });
    let d = h.diary().unwrap();
    assert_eq!((d.connected, d.name.as_deref(), d.sent, d.owed), (true, Some("joe_lb"), 12, 3));
    let (d, history) = h.connect_diary("tok").unwrap();
    assert_eq!((d.owed, history), (40, 40));
    let sp = h.spotify().unwrap();
    assert!(sp.linked && sp.needs_relink && sp.name.as_deref() == Some("Joe"));
    assert!(h.spotify_authorize(false).unwrap().starts_with("https://accounts.spotify.com/"));
    let lists = h.made_lists().unwrap();
    assert_eq!((lists[0].slug.as_str(), lists[0].tracks[0].id), ("lb:weekly-exploration", 5));
    let a = asked.lock().unwrap();
    assert_eq!((a[1].0.as_str(), a[1].1.as_str(), a[1].2.clone()), ("PUT", "/scrobbling/listenbrainz", json!({"token": "tok"})));
}

#[test]
fn the_linked_services_are_asked_as_their_routes_take_it() {
    let (server, asked) = fake(vec![
        ("GET", "/linked/all/lists", json!({"items": [{"provider": "spotify", "remote_id": "37i", "name": "Late", "owner": "Me", "mine": true, "collaborative": false, "count": 12, "image": null, "label": "Spotify"}]})),
        ("GET", "/linked/all/follows", json!({"items": [{"name": "Bicep", "image": null, "here": true, "on": [{"provider": "deezer", "remote_id": "9", "here": true}, {"provider": "spotify", "remote_id": "f1", "here": false}]}]})),
        ("GET", "/linked/all", json!({"items": [{"provider": "spotify", "label": "Spotify", "linked": true, "name": "Me", "lists_here": 2, "troubled": 0, "checked_at": "2026-12-24T10:00:00+00:00", "error": null, "sign_in": "browser", "configured": true, "hint": "", "keeps_up": true, "needs_relink": false, "ends_at": null}]})),
        ("POST", "/linked/all/open", json!({"playlist_id": 41})),
        ("GET", "/playlists/41", json!({"id": 41, "name": "Late", "items": [track(1, "One")], "missing": [{"pos": 0, "remote_id": "x", "title": "Lost", "artists": ["A", "B"], "reason": "Nothing matched"}, {"pos": 2, "remote_id": null, "title": null, "artists": null, "reason": null}]})),
        ("GET", "/playlists", json!([{"id": 41, "name": "Late", "source": {"provider": "spotify", "label": "Spotify", "owner": "Me", "remote_id": "37i", "liked": false, "synced_at": null, "trouble": null, "url": "https://open.spotify.com/playlist/37i"}}, {"id": 1, "name": "Mine", "source": null}])),
        ("GET", "/spotify/playlists/41/suggestions", json!({"items": [{"video_id": "abc", "title": "Lost", "artists": ["A"], "album": null, "duration_ms": 1000, "confidence": 0.5}]})),
        ("GET", "/library/albums", json!({"items": [{"name": "Homework", "artist": "Daft Punk", "tracks": 0, "year": 1997, "cover_track_id": null, "duration_ms": null, "saved_on": "spotify", "tracks_there": 16, "cover_url": "http://img"}], "total": 1})),
        ("GET", "/library/artists", json!({"items": [{"name": "Bicep", "tracks": 0, "albums": 0, "cover_track_id": null, "cover_url": null, "following": true}], "total": 1})),
    ]);
    let h = House::new(Session { server, token: "t".into(), user: None });
    let s = h.linked_services().unwrap();
    assert!(s[0].linked && s[0].keeps_up && s[0].lists_here == 2);
    let there = h.lists_there().unwrap();
    assert_eq!((there[0].name.as_str(), there[0].count, there[0].mine), ("Late", Some(12), true));
    assert_eq!(h.open_list_there("spotify", "37i").unwrap(), 41);
    let p = h.playlist(41).unwrap();
    assert_eq!((p.missing.len(), p.missing[0].artist().as_str(), p.missing[1].artist().as_str()), (2, "A, B", ""));
    let lists = h.playlists().unwrap();
    assert_eq!((lists[0].source.as_ref().map(|s| s.label.as_str()), lists[1].source.is_none()), (Some("Spotify"), true));
    let f = h.follows().unwrap();
    assert!(f[0].here && f[0].on[0].here && !f[0].on[1].here);
    assert_eq!(h.guesses(41, 0).unwrap()[0].video_id, "abc");
    use wo_house::Among;
    assert_eq!(h.albums("", "name", 0, 10, Among::Theirs).unwrap().items[0].saved_on.as_deref(), Some("spotify"));
    assert!(h.artists("", "name", 0, 10, Among::All).unwrap().items[0].following);
    h.artists("", "name", 0, 10, Among::Here).unwrap();
    h.check_services().unwrap();
    assert!(h.follow("Bicep", true).unwrap().is_empty());
    h.resolve_missing(41, 0, "abc").unwrap();
    h.unlink_spotify(true).unwrap();
    let asked = asked.lock().unwrap();
    let said = |m: &str, p: &str| asked.iter().find(|a| a.0 == m && a.1 == p).unwrap_or_else(|| panic!("{m} {p} was not asked: {asked:?}")).2.clone();
    assert_eq!(said("POST", "/linked/all/open"), json!({"provider": "spotify", "remote_id": "37i"}));
    assert_eq!(said("POST", "/linked/all/follow"), json!({"name": "Bicep", "following": true}));
    assert_eq!(said("POST", "/spotify/playlists/41/unmatched/0/resolve"), json!({"video_id": "abc"}));
    said("POST", "/linked/all/check");
    said("DELETE", "/spotify/account?lists=keep");
    said("GET", "/library/albums?limit=10&offset=0&sort=name&saved=1");
    said("GET", "/library/artists?limit=10&offset=0&sort=name&services=1");
    said("GET", "/library/artists?limit=10&offset=0&sort=name");
}

#[test]
fn changes_on_spotify_are_asked_as_their_routes_take_it() {
    let (server, asked) = fake(vec![
        ("GET", "/linked/all/writing/preview", json!({"on": false, "allowed": false, "error": null, "waiting": 0, "held": 0, "failed": 0, "hearts_unsent": 7, "lists": 13, "lists_here": 2, "changes_now": 0})),
        ("GET", "/linked/all/writing/log", json!({"items": [{"id": 5, "kind": "add", "state": "sent", "name": "Glue", "was": null, "origin": "here", "error": null, "made_at": "2026-12-24T10:00:00+00:00", "sent_at": null, "playlist_id": 41, "playlist": "Late", "track_id": 1, "artists": ["Bicep"], "can_undo": true}]})),
        ("GET", "/linked/all/keep/41", json!({"songs": 20, "known": 15, "to_find": 5, "on": null})),
        ("GET", "/linked/all", json!({"items": [{"provider": "spotify", "linked": true, "writing": {"on": true, "allowed": true, "error": null, "waiting": 2, "held": 30, "failed": 1, "hearts_unsent": 4}}]})),
        ("GET", "/spotify/authorize", json!({"url": "https://accounts.spotify.com/x"})),
        ("GET", "/favourites", json!({"playlist_id": 1, "track_ids": [1, 2], "here": [1], "both_ways": false})),
        ("POST", "/favourites/2", json!({"favourite": false, "liked_there": true})),
        ("POST", "/linked/all/follow", json!({"following": false, "still_there": true})),
        ("GET", "/playlists", json!([{"id": 1, "name": "Liked Songs", "both_ways": false, "missing_on": 9, "source": {"provider": "spotify", "liked": true}}, {"id": 41, "name": "Late", "both_ways": true, "source": {"provider": "spotify", "born_here": true}}])),
    ]);
    let h = House::new(Session { server, token: "t".into(), user: None });
    let p = h.writing_preview().unwrap();
    assert_eq!((p.on, p.allowed, p.hearts_unsent, p.lists, p.lists_here), (false, false, 7, 13, 2));
    let w = h.linked_services().unwrap()[0].writing.clone().unwrap();
    assert!(w.on && (w.waiting, w.held, w.failed) == (2, 30, 1));
    let s = &h.sent_changes().unwrap()[0];
    assert!(s.can_undo && s.playlist.as_deref() == Some("Late"));
    assert_eq!(h.keep_plan(41).unwrap(), wo_house::KeepPlan { songs: 20, known: 15, to_find: 5 });
    h.spotify_authorize(true).unwrap();
    assert_eq!(h.favourites().unwrap(), (1, vec![1, 2]));
    assert_eq!(h.set_favourite(2, Some(false)).unwrap(), (false, true));
    assert_eq!(h.follow("Bicep", false).unwrap(), ["Spotify"]);
    let l = h.playlists().unwrap();
    assert!(l[0].missing_on == Some(9) && l[1].both_ways && l[1].source.as_ref().unwrap().born_here);
    h.set_writing(true).unwrap();
    h.held_changes(false).unwrap();
    h.send_hearts().unwrap();
    h.undo_sent(5).unwrap();
    h.keep_there(41, true).unwrap();
    h.keep_there(41, false).unwrap();
    h.delete_playlist(41, true).unwrap();
    h.delete_playlist(42, false).unwrap();
    let asked = asked.lock().unwrap();
    let said = |m: &str, p: &str| asked.iter().find(|a| a.0 == m && a.1 == p).unwrap_or_else(|| panic!("{m} {p} was not asked: {asked:?}")).2.clone();
    assert_eq!(said("POST", "/linked/all/writing"), json!({"on": true}));
    assert_eq!(said("POST", "/linked/all/writing/held"), json!({"send": false}));
    for (m, p) in [("POST", "/linked/all/writing/hearts"), ("POST", "/linked/all/writing/log/5/undo"), ("POST", "/linked/all/keep/41"), ("DELETE", "/linked/all/keep/41"), ("DELETE", "/playlists/41?there=1"), ("DELETE", "/playlists/42"), ("GET", "/spotify/authorize?write=1"), ("GET", "/playlists?services=1"), ("GET", "/favourites?services=1")] {
        said(m, p);
    }
}
