"""Where a listen came from, what each surface offered, and how the two add up."""
from __future__ import annotations

import pytest

from muse import db, recommend, recstats


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


@pytest.fixture()
def shelf(client, hdr):
    """Six songs in the library, all here, each by somebody different."""
    ids = []
    for n in range(6):
        t = client.post("/tracks/resolve", headers=hdr, json={"video_id": f"STATS{n}"}).json()
        db.run("update tracks set state='ready', title=%s, artists=%s where id=%s",
               (f"Stats Song {n}", [f"Stats Artist {n}"], t["id"]))
        ids.append(t["id"])
    return ids


def test_a_listen_says_where_it_came_from(client, hdr, shelf):
    r = client.post("/listens", headers=hdr, json={
        "track_id": shelf[0], "ms_played": 200_000, "completed": True,
        "source": "Station", "source_id": 12, "position": 3})
    assert r.status_code == 201
    row = db.one("select source, source_id, pos from listens where id=%s", (r.json()["id"],))
    assert row == {"source": "station", "source_id": "12", "pos": 3}


def test_a_listen_from_before_or_with_a_strange_label_is_still_kept(client, hdr, shelf):
    old = client.post("/listens", headers=hdr, json={"track_id": shelf[0], "ms_played": 1000})
    odd = client.post("/listens", headers=hdr, json={
        "track_id": shelf[1], "ms_played": 1000, "source": "drop table; --",
        "source_id": "x", "position": "here"})
    assert old.status_code == odd.status_code == 201
    rows = db.all_("select source, source_id, pos from listens order by id")
    assert rows == [{"source": None, "source_id": None, "pos": None}] * 2


def test_a_short_play_in_the_booth_is_not_a_skip(client, hdr, shelf):
    a, b, *_ = shelf
    for track, source in ((a, "booth"), (b, "playlist")):
        client.post("/listens", headers=hdr, json={
            "track_id": track, "ms_played": 8_000, "completed": False, "source": source})
    tas = recommend.taste(_me())
    assert a not in tas.heard, "the DJ cut it short: neither up nor down"
    assert tas.heard[b] < 0, "the same out of a playlist is a skip"


def test_what_a_surface_offers_is_written_down(client, hdr, shelf):
    a, b, c, *_ = shelf
    p = client.post("/playlists", headers=hdr, json={"name": "one"}).json()
    client.post(f"/playlists/{p['id']}/items", headers=hdr, json={"track_ids": [a, b, c]})
    r = client.get("/recommend", headers=hdr,
                   params={"seeds": str(a), "surface": "crate", "fresh": 0})
    shown = [i["track"]["id"] for i in r.json()["items"]]
    assert shown
    rows = db.all_("select surface, track_id, rank, kind, lead from rec_impressions order by rank")
    assert [r["track_id"] for r in rows] == shown
    assert rows[0]["surface"] == "recommend:crate" and rows[0]["rank"] == 0
    assert rows[0]["kind"] == "library" and rows[0]["lead"]


def test_a_station_writes_down_what_it_put_on(client, hdr, shelf):
    a, b, c, *_ = shelf
    p = client.post("/playlists", headers=hdr, json={"name": "one"}).json()
    client.post(f"/playlists/{p['id']}/items", headers=hdr, json={"track_ids": [a, b, c]})
    made = client.post("/stations", headers=hdr,
                       json={"kind": "track", "track_id": a, "fresh": 0}).json()
    sid = made["station"]["id"]
    surfaces = {r["surface"] for r in db.all_("select surface from rec_impressions")}
    assert surfaces == {f"station:{sid}"}


def test_the_report_counts_what_was_shown_and_then_played(client, hdr, shelf):
    me = _me()
    a, b, c, *_ = shelf
    recommend.log_impressions(me, "list:weekly", [a, b, c])
    client.post("/listens", headers=hdr, json={
        "track_id": a, "ms_played": 200_000, "completed": True, "source": "made_list",
        "source_id": "weekly"})
    client.post("/listens", headers=hdr, json={
        "track_id": b, "ms_played": 5_000, "completed": False, "source": "made_list"})
    surface = {r["surface"]: r for r in recstats.by_surface(30)}["list:weekly"]
    assert (surface["shown"], surface["played"], surface["heard"]) == (3, 2, 1)
    source = {r["source"]: r for r in recstats.by_source(30)}["made_list"]
    assert (source["listens"], source["heard"], source["skipped"]) == (2, 1, 1)
    assert "list:weekly" in recstats.report(30)


def test_a_listen_kept_offline_keeps_when_it_began(client, hdr, shelf):
    import time
    then = time.time() - 3 * 86400
    r = client.post("/listens", headers=hdr, json={
        "track_id": shelf[0], "ms_played": 200_000, "completed": True, "started_at": then})
    at = db.one("select extract(epoch from started_at) as t from listens where id=%s",
                (r.json()["id"],))["t"]
    assert abs(float(at) - then) < 1
    nonsense = client.post("/listens", headers=hdr, json={
        "track_id": shelf[0], "ms_played": 1, "started_at": 12})
    at = db.one("select extract(epoch from now() - started_at) as ago from listens where id=%s",
                (nonsense.json()["id"],))["ago"]
    assert float(at) < 60, "a year-1970 start is not believed: now instead"
