"""Kin: acts that go with acts, as Deezer's listeners know it, and the songs here by
them offered with a seed. Deezer itself is stood in for."""
from __future__ import annotations

import pytest

from muse import catalog, db, discography, kin, recommend


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


def _song(vid: str, title: str, artist: str) -> int:
    t = catalog.create_from_ytm({"video_id": vid, "title": title, "artists": [artist],
                                 "album": None, "duration_ms": 200_000, "raw": {}},
                                download=False)
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    return t["id"]


@pytest.fixture()
def deezer(client, monkeypatch):
    """Deezer as far as kin asks it: two acts it knows, one it does not."""
    monkeypatch.setattr(kin, "ask_deezer", _real_ask)   # conftest stands it in
    asked = []

    def get(path, params=None, *, kind="search"):
        asked.append(path)
        if path == "/search/artist":
            q = params["q"]
            known = {"Chumbawamba": 1, "Billy Bragg": 2}
            return {"data": [{"id": known[q], "name": q, "nb_fan": 10}] if q in known else
                    [{"id": 99, "name": q + " Tribute Band", "nb_fan": 1}]}
        if path == "/artist/1/related":
            return {"data": [{"name": "Billy Bragg"}, {"name": "Levellers"},
                             {"name": "Chumbawamba"}]}
        if path == "/artist/2/related":
            return {"data": [{"name": "Chumbawamba"}]}
        raise AssertionError(path)
    monkeypatch.setattr(discography, "_get", get)
    return asked


_real_ask = kin.ask_deezer


def test_related_acts_are_written_down_and_a_near_miss_is_not_taken(deezer):
    assert kin.ask_deezer("Chumbawamba") == 2, "itself left out"
    assert kin.ask_deezer("Nobody Here") is None, "only an exact name is the same act"
    rows = db.all_("select artist, other, score from artist_kin order by score desc")
    assert [(r["artist"], r["other"]) for r in rows] == [("chumbawamba", "billy bragg"),
                                                         ("chumbawamba", "levellers")]
    assert rows[0]["score"] > rows[1]["score"]
    assert kin.unasked(["Chumbawamba", "Nobody Here", "Somebody New"]) == ["Somebody New"]
    near = kin.related({"Chumbawamba": 1.0})
    assert set(near) == {"billy bragg", "levellers"}
    # read the other way too, for less
    back = kin.related({"Levellers": 1.0})
    assert set(back) == {"chumbawamba"} and back["chumbawamba"][0] < near["levellers"][0]


def test_the_most_played_acts_are_asked_first_overnight(deezer):
    me = _me()
    a = _song("KIN1", "Tubthumping", "Chumbawamba")
    _song("KIN2", "A New England", "Billy Bragg")
    _song("KIN3", "Unplayed", "Nobody Here")
    db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,1,true)",
           (me, a))
    got = kin.backfill(budget=2, pause=0, lb_budget=0)
    assert got == {"deezer": {"asked": 2, "found": 2, "unknown": 0, "failed": 0}}
    assert kin.unasked(["Chumbawamba", "Billy Bragg", "Nobody Here"]) == ["Nobody Here"]


def test_a_seed_brings_songs_here_by_acts_that_go_with_it(deezer):
    me = _me()
    seed = _song("KIN1", "Tubthumping", "Chumbawamba")
    bragg = _song("KIN2", "A New England", "Billy Bragg")
    far = _song("KIN3", "Something Else", "Unrelated Act")
    kin.ask_deezer("Chumbawamba")
    picks = recommend.recommend(me, {seed: 1.0}, limit=10, network=False)
    keys = [p.key for p in picks]
    assert bragg in keys and far not in keys
    p = next(p for p in picks if p.key == bragg)
    assert p.lead == "kin" and p.why.startswith("goes with Chumbawamba")


def test_an_answer_asks_about_a_seed_act_not_known_yet(deezer):
    me = _me()
    seed = _song("KIN1", "Tubthumping", "Chumbawamba")
    bragg = _song("KIN2", "A New England", "Billy Bragg")
    picks = recommend.recommend(me, {seed: 1.0}, limit=10)
    assert "/artist/1/related" in deezer
    assert bragg in [p.key for p in picks]


def test_listenbrainz_is_a_second_opinion_and_agreeing_adds_up(deezer, monkeypatch):
    from muse import brainz
    monkeypatch.setattr(brainz, "artist", lambda name, ask=True:
                        {"mbid": "m-chumba", "name": name} if name == "Chumbawamba" else None)
    monkeypatch.setattr(brainz, "similar_artists", lambda mbid, limit=30, ask=True: [
        {"mbid": "m1", "name": "Levellers", "score": 400},
        {"mbid": "m2", "name": "New Model Army", "score": 100}])
    assert kin.ask_listenbrainz("Chumbawamba") == 2
    assert kin.ask_listenbrainz("Nobody Here") is None
    assert kin.unasked(["Chumbawamba", "Nobody Here"], kin.LB_SOURCE) == []
    only_lb = kin.related({"Chumbawamba": 1.0})
    assert only_lb["levellers"][0] == 1.0 and only_lb["new model army"][0] == 0.5
    kin.ask_deezer("Chumbawamba")
    both = kin.related({"Chumbawamba": 1.0})
    assert both["levellers"][0] > only_lb["levellers"][0], "both services name them"
    assert "billy bragg" in both
