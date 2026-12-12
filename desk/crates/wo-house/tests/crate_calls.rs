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
    assert!(h.spotify_authorize().unwrap().starts_with("https://accounts.spotify.com/"));
    let lists = h.made_lists().unwrap();
    assert_eq!((lists[0].slug.as_str(), lists[0].tracks[0].id), ("lb:weekly-exploration", 5));
    let a = asked.lock().unwrap();
    assert_eq!((a[1].0.as_str(), a[1].1.as_str(), a[1].2.clone()), ("PUT", "/scrobbling/listenbrainz", json!({"token": "tok"})));
}
