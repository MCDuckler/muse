"""MusicBrainz ids for the catalog, and the songs ListenBrainz's listeners play together
offered with a seed. Both services stood in for."""
from __future__ import annotations

import pytest

from muse import catalog, db, kin, mbids, recommend


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


def _song(vid, title, artist, album=None) -> int:
    t = catalog.create_from_ytm({"video_id": vid, "title": title, "artists": [artist],
                                 "album": album, "duration_ms": 200_000, "raw": {}},
                                download=False)
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    return t["id"]


@pytest.mark.parametrize("ours,theirs,ok", [
    (("Tubthumping (Radio Edit)", ["Chumbawamba"]), ("Tubthumping", "Chumbawamba"), True),
    (("Tubthumping", ["Chumbawamba"]), ("Tubthumping", "Chumbawamba & Friends"), True),
    (("Tubthumping", ["Chumbawamba"]), ("Tubthumping", "The Covers Band"), False),
    (("Low", ["Flo Rida"]), ("Lowlands", "Flo Rida"), False),
    (("Sonne - Remastered 2011", ["Rammstein"]), ("Sonne", "Rammstein"), True),
])
def test_an_answer_is_taken_only_when_it_is_our_song(ours, theirs, ok):
    assert mbids.same_song(ours[0], ours[1], theirs[0], theirs[1]) is ok


def test_ids_are_asked_in_batches_with_a_connected_token(client, monkeypatch):
    me = _me()
    a = _song("MB1", "Tubthumping", "Chumbawamba", "Tubthumper")
    b = _song("MB2", "Nothing Known", "Nobody")
    assert mbids.backfill() == {"skipped": "nobody has connected ListenBrainz"}
    db.run("update users set listenbrainz_token='tok' where id=%s", (me,))
    sent = []

    def post(tok, recordings):
        sent.append((tok, recordings))
        return [{"index": 0, "recording_mbid": "rec-tub", "recording_name": "Tubthumping",
                 "artist_credit_name": "Chumbawamba"}, {"index": 1}]
    monkeypatch.setattr(mbids, "_post", post)
    db.run("insert into listens(user_id, track_id, ms_played, completed) values(%s,%s,1,true)",
           (me, a))
    assert mbids.backfill() == {"found": 1, "unknown": 1}
    assert sent[0][0] == "tok" and sent[0][1][0] == {
        "artist_name": "Chumbawamba", "recording_name": "Tubthumping",
        "release_name": "Tubthumper"}, "the most played first, with its album"
    assert db.one("select mbid from tracks where id=%s", (a,))["mbid"] == "rec-tub"
    assert db.one("select mbid from tracks where id=%s", (b,))["mbid"] is None
    assert mbids.backfill() == {"found": 0, "unknown": 0}, "not asked again so soon"


def test_songs_played_together_come_with_a_seed(client, monkeypatch):
    me = _me()
    seed = _song("MB1", "Tubthumping", "Chumbawamba")
    by_id = _song("MB2", "Two Princes", "Spin Doctors")
    by_name = _song("MB3", "One Week", "Barenaked Ladies")
    later = _song("MB4", "Torn", "Natalie Imbruglia")
    db.run("update tracks set mbid='rec-tub' where id=%s", (seed,))
    db.run("update tracks set mbid='rec-two' where id=%s", (by_id,))
    asked = []

    def similar(m):
        asked.append(m)
        return [{"reference_mbid": "rec-tub", "recording_mbid": "rec-two", "score": 300,
                 "recording_name": "Two Princes", "artist_credit_name": "Spin Doctors"},
                {"reference_mbid": "rec-tub", "recording_mbid": "rec-week", "score": 75,
                 "recording_name": "One Week", "artist_credit_name": "Barenaked Ladies"},
                {"reference_mbid": "rec-tub", "recording_mbid": "rec-torn", "score": 30,
                 "recording_name": "Torn (Live)", "artist_credit_name": "Someone Else"}]
    monkeypatch.setattr(kin, "_similar_recordings", similar)
    picks = recommend.recommend(me, {seed: 1.0}, limit=10)
    assert asked == [["rec-tub"]], "asked on demand, the seed having an id"
    alike = {p.key: p for p in picks if p.lead == "alike"}
    assert set(alike) == {by_id, by_name}
    assert alike[by_id].score > alike[by_name].score
    assert alike[by_id].why.startswith("played with Tubthumping")
    # not asked again; a song written down before it was here is matched once it is
    recommend.recommend(me, {seed: 1.0}, limit=10)
    assert len(asked) == 1
    db.run("update tracks set mbid='rec-torn' where id=%s", (later,))
    kin.songs_backfill(pause=0)
    assert db.one("select track_id from song_kin where mbid='rec-torn'")["track_id"] == later


def test_a_dropped_connection_is_tried_again_and_a_bad_batch_skipped(client, monkeypatch):
    import httpx
    from muse import mbids as m
    monkeypatch.setattr(m.time, "sleep", lambda s: None)
    calls = []

    def flaky(url, json=None, headers=None, timeout=None):
        calls.append(url)
        if len(calls) == 1:
            raise httpx.ConnectError("reset by peer")
        return httpx.Response(200, json=[{"index": 0}], request=httpx.Request("POST", url))
    monkeypatch.setattr(m.httpx, "post", flaky)
    assert m.post_patiently("https://lb.example/x", {}, {}) == [{"index": 0}]
    assert len(calls) == 2

    me = _me()
    for n in range(3):
        _song(f"MBF{n}", f"Song {n}", "Act")
    db.run("update users set listenbrainz_token='tok' where id=%s", (me,))
    monkeypatch.setattr(m, "BATCH", 1)
    tries = []

    def post(tok, recordings):
        tries.append(recordings[0]["recording_name"])
        if len(tries) == 1:
            raise RuntimeError("ListenBrainz did not answer")
        return [{"index": 0}]
    monkeypatch.setattr(m, "_post", post)
    out = m.backfill()
    assert out == {"found": 0, "unknown": 2, "failed": 1}, "the rest still asked"
