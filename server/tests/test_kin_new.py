"""Songs not here yet, offered as new: similar songs ListenBrainz named and the best
known songs of related acts with nothing here, found on YouTube Music overnight."""
from __future__ import annotations

import pytest

from muse import catalog, db, discography, kin, recommend, ytm


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


def _song(vid, title, artist) -> int:
    t = catalog.create_from_ytm({"video_id": vid, "title": title, "artists": [artist],
                                 "album": None, "duration_ms": 200_000, "raw": {}},
                                download=False)
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    return t["id"]


@pytest.fixture()
def youtube(client, monkeypatch):
    db.run("delete from remote_cache where key like 'kin:top:%%'")
    asked = []
    catalogue = {
        "Two Princes Spin Doctors": [
            {"video_id": "COVER1", "title": "Two Princes", "artists": ["Karaoke Kings"]},
            {"video_id": "YT2P", "title": "Two Princes", "artists": ["Spin Doctors"],
             "album": "Pocket Full of Kryptonite", "duration_ms": 256_000}],
        "Battle Hymn Levellers": [
            {"video_id": "YTBH", "title": "Battle Hymn", "artists": ["Levellers"]}],
    }

    def search(q, limit=10):
        asked.append(q)
        return catalogue.get(q, [])
    monkeypatch.setattr(ytm, "search_songs", search)
    monkeypatch.setattr(kin.time, "sleep", lambda s: None)
    yield asked
    db.run("delete from remote_cache where key like 'kin:top:%%'")


def test_a_similar_song_not_here_is_found_and_offered_as_new(youtube):
    me = _me()
    seed = _song("NEW1", "Tubthumping", "Chumbawamba")
    db.run("""insert into song_kin(seed, mbid, track_id, score, meta) values
              (%s, 'rec-two', null, 1.0, '{"title": "Two Princes", "artist": "Spin Doctors"}'),
              (%s, 'rec-zzz', null, 0.5, '{"title": "Nowhere", "artist": "Nobody"}')""",
           (seed, seed))
    out = kin.prepare_new(pause=0)
    assert out["found"] == 1 and out["not_found"] == 1
    assert youtube == ["Two Princes Spin Doctors", "Nowhere Nobody"], "the stronger first"
    picks = recommend.recommend(me, {seed: 1.0}, limit=10, network=False, fresh=1.0)
    p = next(p for p in picks if p.key == "v:YT2P")
    assert p.where == "new" and p.lead == "alike" and p.row["title"] == "Two Princes"
    assert "v:COVER1" not in [q.key for q in picks], "a cover is not the song"
    youtube.clear()
    kin.prepare_new(pause=0)
    assert youtube == [], "not looked for again"


def test_a_related_act_with_nothing_here_brings_its_best_known_songs(youtube, monkeypatch):
    me = _me()
    seed = _song("NEW1", "Tubthumping", "Chumbawamba")
    _song("NEW2", "A New England", "Billy Bragg")
    db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,200000,true)",
           (me, seed))
    db.run("""insert into artist_kin(artist, other, source, score, other_name, other_ref) values
              ('chumbawamba', 'billy bragg', 'deezer', 1.0, 'Billy Bragg', '2'),
              ('chumbawamba', 'levellers', 'deezer', 0.7, 'Levellers', '3')""")

    def get(path, params=None, *, kind="search"):
        asked.append(path)
        if path == "/artist/2/top":
            return {"data": [{"id": 5, "title": "A New England", "artist": {"name": "Billy Bragg"}}]}
        return {"data": [{"id": 1, "title": "Battle Hymn", "artist": {"name": "Levellers"}},
                         {"id": 2, "title": "One Way", "artist": {"name": "Levellers"}}]}
    asked = []
    monkeypatch.setattr(discography, "_get", get)
    out = kin.prepare_new(pause=0)
    assert asked == ["/artist/3/top", "/artist/2/top"], "nothing here first, then the rest"
    assert out["acts"] == 2 and out["found"] == 1
    assert youtube == ["Battle Hymn Levellers", "One Way Levellers"], "what is here is not looked for"
    asked.clear()
    assert kin.prepare_new(pause=0)["acts"] == 0 and asked == [], "not again this month"
    picks = recommend.recommend(me, {seed: 1.0}, limit=10, network=False, fresh=1.0)
    p = next(p for p in picks if p.key == "v:YTBH")
    assert p.lead == "kin" and p.why.startswith("goes with Chumbawamba")


def test_a_related_act_written_down_before_ids_were_kept_is_found_by_name(youtube, monkeypatch):
    me = _me()
    seed = _song("NEW1", "Tubthumping", "Chumbawamba")
    db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,200000,true)",
           (me, seed))
    db.run("""insert into artist_kin(artist, other, source, score, other_name) values
              ('chumbawamba', 'levellers', 'deezer', 0.7, 'Levellers')""")

    def get(path, params=None, *, kind="search"):
        if path == "/search/artist":
            return {"data": [{"id": 3, "name": "Levellers", "nb_fan": 5},
                             {"id": 9, "name": "The Levellers Tribute", "nb_fan": 50}]}
        assert path == "/artist/3/top"
        return {"data": [{"id": 1, "title": "Battle Hymn", "artist": {"name": "Levellers"}}]}
    monkeypatch.setattr(discography, "_get", get)
    assert kin.prepare_new(pause=0)["acts"] == 1


def test_a_song_from_outside_gets_its_share_against_what_the_house_has(youtube, monkeypatch):
    me = _me()
    seed = _song("NEW1", "Tubthumping", "Chumbawamba")
    for n in range(8):    # a housemate fetched plenty by related acts: strong answers
        _song(f"HB{n}", f"Song {n}", f"Related Act {n}")
        db.run("""insert into artist_kin(artist, other, source, score, other_name)
                  values('chumbawamba', %s, 'deezer', 1.0, %s)""",
               (f"related act {n}", f"Related Act {n}"))
    db.run("""insert into song_kin(seed, mbid, track_id, score, meta, name_key) values
              (%s, 'rec-two', null, 0.2, '{"title": "Two Princes", "artist": "Spin Doctors"}',
               'spin doctors|two princes')""", (seed,))
    kin.find_name("Two Princes", "Spin Doctors")
    picks = recommend.recommend(me, {seed: 1.0}, limit=6, network=False, fresh=1.0)
    assert "v:YT2P" in [p.key for p in picks]
    monkeypatch.setattr(recommend, "OUTSIDE_SHARE", 0)
    picks = recommend.recommend(me, {seed: 1.0}, limit=6, network=False, fresh=1.0)
    assert "v:YT2P" not in [p.key for p in picks], "without the share it would lose"
