"""ListenBrainz as a well: a diary connected sends its history, ListenBrainz's own lists
for somebody become lists here, and a Spotify link from before the listening scopes says
it wants linking again. Nothing reaches the network."""
from __future__ import annotations

import httpx
import pytest

from muse import brainz, catalog, db, discover, recommend, scrobble, spotify
from tests.test_scrobble import Said


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


@pytest.fixture(autouse=True)
def _no_cache(client):
    db.run("delete from remote_cache")
    yield
    db.run("delete from remote_cache")


@pytest.fixture()
def lb(monkeypatch):
    said = Said()
    monkeypatch.setattr(scrobble, "_call", said)
    monkeypatch.setattr(scrobble.threading, "Thread",
                        lambda target, args, daemon: type("T", (), {
                            "start": staticmethod(lambda: target(*args))})())
    monkeypatch.setattr(scrobble, "IMPORT_PAUSE_S", 0)
    return said


def _song(n: int) -> dict:
    t = catalog.create_from_ytm({"video_id": f"LBV{n}", "title": f"LB Song {n}",
                                 "artists": [f"LB Act {n}"], "album": None,
                                 "duration_ms": 200_000, "raw": {}}, download=False)
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    return catalog.track_row(t["id"])


def test_connecting_a_diary_sends_what_was_played_before(client, hdr, lb, monkeypatch):
    monkeypatch.setattr(scrobble, "IMPORT_BATCH", 2)
    me = _me()
    songs = [_song(n) for n in range(3)]
    for s in songs:
        db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,%s,%s)",
               (me, s["id"], 200_000, True))
    db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,%s,%s)",
           (me, songs[0]["id"], 3_000, False))            # a skip: not a scrobble
    r = client.put("/scrobbling/listenbrainz", headers=hdr, json={"token": "good-token"})
    assert r.status_code == 200 and r.json()["history"] == 3
    sent = lb.submitted
    assert [len(p["payload"]) for p in sent] == [2, 1], "in batches, oldest first"
    assert sent[0]["listen_type"] == "import"
    assert client.get("/scrobbling", headers=hdr).json()["listenbrainz"]["sent"] == 3


def test_listenbrainz_lists_become_lists_here(client, hdr, monkeypatch):
    me = _me()
    db.run("update users set listenbrainz_name='chris_lb' where id=%s", (me,))
    a, b = _song(1), _song(2)
    pages = {
        "/user/chris_lb/playlists/createdfor": {"playlists": [
            {"playlist": {"identifier": "https://listenbrainz.org/playlist/aaa", "title": "WE",
                          "extension": {"https://musicbrainz.org/doc/jspf#playlist": {
                              "additional_metadata": {"algorithm_metadata": {
                                  "source_patch": "weekly-exploration"}}}}}},
            {"playlist": {"identifier": "https://listenbrainz.org/playlist/old", "title": "old",
                          "extension": {"https://musicbrainz.org/doc/jspf#playlist": {
                              "additional_metadata": {"algorithm_metadata": {
                                  "source_patch": "weekly-exploration"}}}}}},
            {"playlist": {"identifier": "https://listenbrainz.org/playlist/zzz", "title": "y",
                          "extension": {"https://musicbrainz.org/doc/jspf#playlist": {
                              "additional_metadata": {"algorithm_metadata": {
                                  "source_patch": "top-discoveries-of-2025"}}}}}},
        ]},
        "/playlist/aaa": {"playlist": {"track": [
            {"title": "LB Song 1", "creator": "LB Act 1", "album": None},
            {"title": "Nowhere", "creator": "Nobody", "album": None},
            {"title": "LB Song 2", "creator": "LB Act 2", "album": None},
        ]}},
    }
    asked = []

    def get(path, **params):
        asked.append(path)
        return pages.get(path)
    monkeypatch.setattr(discover, "_lb_get", get)
    monkeypatch.setattr(discover, "resolve_song",
                        lambda title, artist, **k: discover._find_song(title, artist))
    tas = recommend.taste(me)
    assert discover.build_listenbrainz(me, tas) == ["lb:weekly-exploration"]
    made = discover.one_list(me, "lb:weekly-exploration")
    assert [t["id"] for t in made["tracks"]] == [a["id"], b["id"]], "what cannot be found is left out"
    assert made["name"] == "Weekly Exploration"
    # the same list again is answered from what was found, not asked track by track
    asked.clear()
    discover.build_listenbrainz(me, tas)
    assert "/playlist/aaa" not in asked
    cards = discover.cards(me)["items"]
    assert cards and cards[0]["why"] == "ListenBrainz picked it for you"
    # the diary disconnected: the lists go
    db.run("update users set listenbrainz_name=null where id=%s", (me,))
    discover.build_listenbrainz(me, tas)
    assert discover.one_list(me, "lb:weekly-exploration") is None


def test_a_spotify_link_from_before_the_listening_scopes_wants_linking_again(client, hdr):
    me = _me()
    spotify._store(me, {"access_token": "x", "refresh_token": "r", "expires_in": 3600},
                   {"id": "sp", "display_name": "Sp"})
    assert spotify.account(me)["needs_relink"] is True, "a grant never kept: linked before it was"
    spotify._store(me, {"access_token": "y", "expires_in": 3600,
                        "scope": "playlist-read-private user-library-read"})
    acc = client.get("/spotify/account", headers=hdr).json()["account"]
    assert acc["needs_relink"] is True and "user-top-read" in acc["missing_scopes"]
    spotify._store(me, {"access_token": "z", "expires_in": 3600, "scope": spotify.SCOPES})
    assert spotify.account(me)["needs_relink"] is False
