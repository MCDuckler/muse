"""What makes a song yours: a playlist of yours, asking for it, or having heard it. What a
queue or a station lines up is not yours until then."""
from __future__ import annotations

import pytest

from muse import auth, catalog, db


def _user(name: str) -> tuple[int, dict]:
    uid = auth.ensure_user(name)
    return uid, {"Authorization": f"Bearer {auth.issue_token(uid, 'phone', None)}"}


def _held(uid: int) -> set[int]:
    return {r["track_id"] for r in db.all_("select track_id from library_items where user_id=%s", (uid,))}


@pytest.fixture()
def songs(client):
    """Four songs of the house that are nobody's yet."""
    return [
            db.one("insert into tracks(title, artists, duration_ms) values(%s,%s,200000) returning id",
                   (f"Lined up {n}", ["Radio"]))["id"] for n in range(4)]


def test_queued_is_not_yours_until_heard(client, songs):
    me, hdr = _user("listener")
    q = client.post("/queues", headers=hdr, json={"name": "Now"}).json()
    client.put(f"/queues/{q['id']}", headers=hdr, json={"items": songs[:2]})
    client.post(f"/queues/{q['id']}/items", headers=hdr,
                json={"track_ids": songs[2:], "mode": "end", "origin": "radio"})
    assert _held(me) == set()

    # skipped at once: still not; three seconds in, or to its end: yours
    for track, ms, done in ((songs[0], 1500, False), (songs[1], 3000, False), (songs[2], 0, True)):
        assert client.post("/listens", headers=hdr, json={
            "track_id": track, "ms_played": ms, "completed": done}).status_code == 201
    assert _held(me) == {songs[1], songs[2]}


def test_a_stations_list_is_the_machines_and_a_playlist_is_yours(client, songs):
    me, hdr = _user("collector")
    station = db.one("insert into playlists(owner_id, name, kind) values(%s,'S','station') returning id", (me,))
    db.run("insert into playlist_items(playlist_id, pos, track_id) values(%s,0,%s)", (station["id"], songs[0]))
    assert _held(me) == set()
    p = client.post("/playlists", headers=hdr, json={"name": "Mix"}).json()
    client.post(f"/playlists/{p['id']}/items", headers=hdr, json={"track_ids": [songs[1]]})
    assert _held(me) == {songs[1]}


def test_what_somebody_has_waiting_is_not_deleted(client, songs):
    """One person's Remove takes a song off the house when it is nobody else's: a song in
    another's queue or station, not heard yet, is still wanted."""
    me, hdr = _user("remover")
    them, _ = _user("waiter")
    catalog.remember(me, *songs[:3])
    q = db.one("insert into queues(user_id, name) values(%s,'Now') returning id", (them,))
    db.run("insert into queue_items(queue_id, pos, track_id) values(%s,0,%s)", (q["id"], songs[0]))
    station = db.one("insert into playlists(owner_id, name, kind) values(%s,'S','station') returning id", (them,))
    db.run("insert into playlist_items(playlist_id, pos, track_id) values(%s,0,%s)", (station["id"], songs[1]))
    assert client.post("/library/remove", headers=hdr, json={"track_ids": songs[:3]}).json() \
        == {"removed": 3, "deleted": 1}
    left = {r["id"] for r in db.all_("select id from tracks where id = any(%s)", (songs,))}
    assert left == {songs[0], songs[1], songs[3]}


def test_a_found_song_lined_up_is_the_houses_not_yours(client, monkeypatch):
    from muse import ytm
    monkeypatch.setattr(ytm, "song", lambda v: pytest.fail("nobody is asked"))
    me, hdr = _user("finder")
    hit = {"place": "ytmusic", "id": "LINEDUP0001", "title": "Found", "subtitle": "One, Two",
           "album": "Record", "duration_ms": 201_000}
    r = client.post("/search/line-up", headers=hdr, json={"items": [
        hit, {"place": "ytmusic", "id": "../etc", "title": "x"}, "nonsense", hit]}).json()["items"]
    t = r[0]["track"]
    assert (t["title"], t["artists"], t["album"], t["duration_ms"], t["provider_id"]) \
        == ("Found", ["One", "Two"], "Record", 201_000, "LINEDUP0001")
    assert r[1]["track"] is None and r[1]["why"] and r[2]["track"] is None
    assert r[3]["track"]["id"] == t["id"], "asked for twice, one record"
    # a player asks where to play it from meanwhile
    ask = {"tracks": f"{t['id']},999999,x"}
    assert client.get("/search/videos", headers=hdr, params=ask).json() \
        == {"videos": {str(t["id"]): "LINEDUP0001"}}
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    assert client.get("/search/videos", headers=hdr, params=ask).json() == {"videos": {}}
    assert _held(me) == set()
    client.post("/listens", headers=hdr, json={"track_id": t["id"], "ms_played": 4000})
    assert _held(me) == {t["id"]}
    assert client.post("/search/line-up", headers=hdr, json={}).status_code == 400
