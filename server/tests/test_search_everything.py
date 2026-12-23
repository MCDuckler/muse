"""One search, one list.

Four lists one under another answered "what does each service have"; the question
somebody is actually asking is "where is this song". These are about the merged list:
that everything in it is the same shape, that it says where each row came from, that
one service cannot own the screen, and that asking by the words in a song works.
"""
from __future__ import annotations

import pytest

from muse import catalog, db, search, ytm


def _song(title: str, artists: list[str], album: str | None = None) -> dict:
    return catalog.create_from_ytm({
        "video_id": f"V{abs(hash(title)) % 10**9}", "title": title,
        "artists": artists, "album": album, "duration_ms": 180_000, "raw": {},
    }, discovered_via=catalog.VIA_USER)


@pytest.fixture(autouse=True)
def no_real_videos(monkeypatch):
    """No test here searches the real YouTube for videos by accident."""
    monkeypatch.setattr(ytm, "search_videos", lambda q, limit=10: [])
    # nor the lists elsewhere (test_search_lists.py has those)
    monkeypatch.setattr(ytm, "search_playlists", lambda q, limit=6: [])
    monkeypatch.setattr(search, "_sc_playlists", lambda q, limit: [])
    monkeypatch.setattr(search, "_bc_albums", lambda q, limit: [])


@pytest.fixture()
def mine(client, hdr):
    """A small library belonging to whoever the tests log in as."""
    me = db.one("select id from users where name='chris'")["id"]
    made = [
        _song("Bohemian Rhapsody", ["Queen"], "A Night at the Opera"),
        _song("Under Pressure", ["Queen", "David Bowie"], "Hot Space"),
        _song("Chandelier", ["Sia"], "1000 Forms of Fear"),
    ]
    for t in made:
        catalog.remember(me, t["id"])
    # One of them has artwork, so the rows that borrow a cover from a song — a record,
    # an artist — have one to borrow.
    cover = db.one(
        """insert into covers(sha256, path, color)
               values('deadbeef', 'covers/de/deadbeef.jpg', '#223344')
             on conflict (sha256) do update set color=excluded.color
             returning id""")
    db.run("update tracks set cover_id=%s where id=%s", (cover["id"], made[0]["id"]))
    return made


def test_everything_answers_in_one_shape(client, hdr, mine, monkeypatch):
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])
    items = client.get("/search/everything", headers=hdr,
                       params={"q": "Bohemian"}).json()["items"]
    assert items, "the library has one"
    for row in items:
        # Every row is drawable without knowing what kind of thing it is.
        assert row["kind"] in ("song", "album", "artist")
        assert row["place"] in search.PLACES
        assert row["title"] and "subtitle" in row and "cover_url" in row
        assert "score" in row
    assert items[0]["title"] == "Bohemian Rhapsody"
    assert items[0]["place"] == "library"


def test_records_and_artists_are_found_too_not_only_songs(client, hdr, mine,
                                                          monkeypatch):
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [])
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])

    albums = client.get("/search/everything", headers=hdr,
                        params={"q": "Night at the Opera", "kind": "album"}).json()
    assert [a["title"] for a in albums["items"]] == ["A Night at the Opera"]
    assert albums["items"][0]["cover_url"], "a record shows a cover of one of its songs"

    artists = client.get("/search/everything", headers=hdr,
                         params={"q": "Queen", "kind": "artist"}).json()
    assert artists["items"][0]["title"] == "Queen"
    assert artists["items"][0]["subtitle"] == "2 songs"


def test_no_one_service_can_fill_the_screen(client, hdr, mine, monkeypatch):
    """A service with twenty near-identical uploads of one song is not a reason for it
    to own the list."""
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": f"YT{n}", "title": "Bohemian Rhapsody", "artists": ["Queen"],
         "album": None, "duration_ms": 355_000, "raw": {}} for n in range(20)])
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])

    items = client.get("/search/everything", headers=hdr,
                       params={"q": "Bohemian Rhapsody"}).json()["items"]
    from collections import Counter
    each = Counter(i["place"] for i in items)
    assert each["ytmusic"] <= search.PER_PLACE
    assert each["library"] >= 1, "and what is already here is still in there"


def test_narrowing_to_one_service_lets_it_have_the_room(client, hdr, monkeypatch):
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": f"YT{n}", "title": f"Take {n}", "artists": ["Someone"],
         "album": None, "duration_ms": 100_000, "raw": {}} for n in range(limit)])
    items = client.get("/search/everything", headers=hdr,
                       params={"q": "Take", "where": "ytmusic",
                               "kind": "song"}).json()["items"]
    assert len(items) > search.PER_PLACE
    assert {i["place"] for i in items} == {"ytmusic"}


def test_somewhere_that_does_not_exist_is_refused(client, hdr):
    assert client.get("/search/everything", headers=hdr,
                      params={"q": "x", "where": "tidal"}).status_code == 400
    assert client.get("/search/everything", headers=hdr,
                      params={"q": "x", "kind": "podcasts"}).status_code == 400


def test_one_service_being_down_is_not_a_failed_search(client, hdr, mine, monkeypatch):
    def sulk(q, limit=10):
        raise ytm.Unavailable("a challenge page")

    monkeypatch.setattr(ytm, "search_songs", sulk)
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])
    said = client.get("/search/everything", headers=hdr,
                      params={"q": "Bohemian"}).json()
    assert said["items"], "the library is right here"
    assert "ytmusic" in said["notes"]


# ---------------------------------------------------------------- by the words in it
def test_the_words_of_a_song_find_it_here(client, hdr, mine, monkeypatch):
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [])
    db.run("""insert into lyrics(track_id, synced, plain, source)
              values(%s, null, %s, 'test')""",
           (mine[0]["id"], "Is this the real life?\nIs this just fantasy?"))

    said = client.get("/search/everything", headers=hdr,
                      params={"q": "just fantasy", "lyrics": "true"}).json()
    assert said["items"][0]["title"] == "Bohemian Rhapsody"
    # And it says why it is a result, which a list of songs with no visible connection
    # to what was typed does not.
    assert said["items"][0]["lyric"] == "Is this just fantasy?"


def test_the_words_find_songs_nobody_here_owns_yet(client, hdr, monkeypatch):
    """The point of it: a song you have not added is exactly what you are looking for."""
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": "YTNEW", "title": "Bohemian Rhapsody", "artists": ["Queen"],
         "album": None, "duration_ms": 355_000, "raw": {}}])
    monkeypatch.setattr(search, "_confirm_lyrics",
                        lambda hits, q: hits and hits[0].update(
                            {"lyric": "Is this just fantasy?", "confirmed": True}))

    items = client.get("/search/everything", headers=hdr,
                       params={"q": "just fantasy", "lyrics": "true"}).json()["items"]
    assert items[0]["place"] == "ytmusic"
    assert items[0]["known"] is False
    assert items[0]["lyric"] == "Is this just fantasy?"


def test_a_line_across_two_lines_is_still_found():
    plain = "Caught in a landslide\nNo escape from reality"
    assert search._the_line(plain, "landslide no escape") == \
        "Caught in a landslide / No escape from reality"
    assert search._the_line(plain, "nothing like that") is None


# ---------------------------------------------------------------- adding the right one
#
# Spotify cannot be downloaded from, so what is actually added is the same song found
# on YouTube Music — and *found* is the word that matters. Taking the first hit for
# "title artist" is fine until the search is bad at something, and then it is a
# stranger's song with the right row on the screen.
def test_a_spotify_row_is_only_added_when_the_hit_is_that_song(client, hdr,
                                                               monkeypatch):
    from muse import ytm

    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": "RIGHT", "title": "Alice und Sarah", "artists": ["Broilers"],
         "album": None, "duration_ms": 200_000, "raw": {}},
        {"video_id": "WRONG", "title": "Alice and Sarah",
         "artists": ["Orion Rigel Dommisse"], "album": None,
         "duration_ms": 240_000, "raw": {}},
    ])
    r = client.post("/search/add", headers=hdr, json={
        "place": "spotify", "id": "sp1", "title": "Alice und Sarah",
        "subtitle": "Broilers", "duration_ms": 200_000})
    assert r.status_code in (200, 201, 202), r.text
    from muse import db

    where = db.one("select provider_id from track_sources where track_id=%s",
                   (r.json()["id"],))
    assert where["provider_id"] == "RIGHT", "the one that was asked for"


def test_nothing_is_added_when_no_hit_is_the_song(client, hdr, monkeypatch):
    """A German punk record came back as an American folk song of nearly the same
    name, and nothing anywhere said so. Saying no is the honest answer."""
    from muse import ytm

    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": "NOPE", "title": "Alice and Sarah",
         "artists": ["Orion Rigel Dommisse"], "album": None,
         "duration_ms": 240_000, "raw": {}},
        {"video_id": "ALSONOPE", "title": "Sooraj Dooba Hain",
         "artists": ["Aditi Singh Sharma"], "album": None,
         "duration_ms": 210_000, "raw": {}},
    ])
    r = client.post("/search/add", headers=hdr, json={
        "place": "spotify", "id": "sp2", "title": "Alice und Sarah",
        "subtitle": "Broilers", "duration_ms": 200_000})
    assert r.status_code == 404
    assert "not on youtube music" in r.json()["detail"].lower()
    assert "closest" in r.json()["detail"].lower(), "and it says what it nearly took"


def test_a_youtube_row_is_still_taken_by_its_own_id(client, hdr, monkeypatch):
    """Nothing to judge: the row came from YouTube Music and carries its id."""
    from muse import ytm

    monkeypatch.setattr(ytm, "song", lambda vid: {
        "video_id": vid, "title": "Whatever", "artists": ["Someone"],
        "album": None, "duration_ms": 100_000, "raw": {}})
    r = client.post("/search/add", headers=hdr, json={
        "place": "ytmusic", "id": "EXACTID", "title": "Whatever",
        "subtitle": "Someone"})
    assert r.status_code in (200, 201, 202), r.text
    from muse import db

    assert db.one("select provider_id from track_sources where track_id=%s",
                  (r.json()["id"],))["provider_id"] == "EXACTID"


def _video(vid, title, channel="Some Channel", secs=3600, views="1.2M"):
    return {"video_id": vid, "title": title, "artists": [channel], "album": None,
            "duration_ms": secs * 1000, "views": views, "raw": {}}


def test_ordinary_videos_are_found_beside_the_songs(client, hdr, monkeypatch):
    """A live set, a bootleg, an upload of something never released: on YouTube, and
    on no streaming service, and until now not in any search here."""
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": "SONG0000001", "title": "Boiler Room", "artists": ["Someone"],
         "album": None, "duration_ms": 200_000, "raw": {}}])
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])
    monkeypatch.setattr(ytm, "search_videos", lambda q, limit=10: [
        _video("VIDEO000001", "Someone | Boiler Room Berlin (full set)"),
        # The same upload YouTube also files as a song: the song is the better copy.
        _video("SONG0000001", "Boiler Room (Official Video)"),
    ])
    items = client.get("/search/everything", headers=hdr,
                       params={"q": "boiler room"}).json()["items"]
    videos = [i for i in items if i["kind"] == "video"]
    assert [v["id"] for v in videos] == ["VIDEO000001"], "and not the duplicate"
    v = videos[0]
    assert v["place"] == "youtube"
    assert v["subtitle"] == "Some Channel · 1.2M views"
    assert v["duration_ms"] == 3_600_000

    only = client.get("/search/everything", headers=hdr,
                      params={"q": "boiler room", "kind": "video"}).json()["items"]
    assert only and all(i["kind"] == "video" for i in only)


def test_a_pasted_youtube_link_is_that_video(client, hdr, monkeypatch):
    asked = []
    monkeypatch.setattr(ytm, "video", lambda vid: asked.append(vid) or
                        _video(vid, "A set filmed in a kitchen", secs=1800) | {"views": None})
    for link in ("https://youtu.be/dQw4w9WgXcQ?si=abc",
                 "https://www.youtube.com/watch?feature=share&v=dQw4w9WgXcQ",
                 "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=x",
                 "https://youtube.com/shorts/dQw4w9WgXcQ"):
        items = client.get("/search/everything", headers=hdr,
                           params={"q": link}).json()["items"]
        assert [i["id"] for i in items] == ["dQw4w9WgXcQ"], link
        assert items[0]["title"] == "A set filmed in a kitchen"
    assert set(asked) == {"dQw4w9WgXcQ"}


def test_a_video_is_added_as_its_sound_under_its_own_name(client, hdr, monkeypatch):
    monkeypatch.setattr(ytm, "video", lambda vid: _video(vid, "Live at the Roxy 1994",
                                                         channel="tapes4ever"))
    r = client.post("/search/add", headers=hdr, json={
        "place": "youtube", "id": "ROXY1994abc", "title": "ignored",
        "subtitle": "tapes4ever · 3K views"})
    assert r.status_code in (200, 201, 202), r.text
    made = r.json()
    assert made["title"] == "Live at the Roxy 1994"
    assert made["artists"] == ["tapes4ever"]
    assert db.one("select provider_id from track_sources where track_id=%s",
                  (made["id"],))["provider_id"] == "ROXY1994abc"

    # And when YouTube will not describe it, what the row said is used.
    monkeypatch.setattr(ytm, "video", lambda vid: None)
    r = client.post("/search/add", headers=hdr, json={
        "place": "youtube", "id": "OTHER000001", "title": "Basement tape",
        "subtitle": "somebody · 40 views"})
    assert r.json()["title"] == "Basement tape" and r.json()["artists"] == ["somebody"]


def test_your_playlists_and_folders_are_found_by_name(client, hdr, mine, monkeypatch):
    """The library's own box finds these as you type; the Search tab did not know they
    existed, so "Night Drive" everywhere got every song called that and not the list."""
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [])
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])

    p = client.post("/playlists", headers=hdr, json={"name": "Night Drive"}).json()
    client.post(f"/playlists/{p['id']}/items", headers=hdr,
                json={"track_ids": [mine[0]["id"]]})
    f = client.post("/playlist-folders", headers=hdr, json={"name": "Night things"}).json()
    client.post(f"/playlists/{p['id']}/place", headers=hdr, json={"folder_id": f["id"]})

    found = client.get("/search/everything", headers=hdr,
                       params={"q": "night", "where": "library"}).json()["items"]
    kinds = {(r["kind"], r["title"]) for r in found}
    assert ("playlist", "Night Drive") in kinds
    assert ("folder", "Night things") in kinds
    assert ("album", "A Night at the Opera") in kinds, "the rest of the library still answers"
    row = next(r for r in found if r["kind"] == "playlist")
    assert row["subtitle"] == "Night things · 1 songs".replace("1 songs", "1 songs")
    assert row["cover_url"].startswith(f"/playlists/{p['id']}/cover?v=")
    assert row["id"] == str(p["id"])

    only = client.get("/search/everything", headers=hdr,
                      params={"q": "night", "kind": "playlist"}).json()["items"]
    assert {r["kind"] for r in only} <= {"playlist", "folder"}

    # The heart is not a list anybody searches for, and other people's unsaved lists
    # are not yours to find.
    assert not any(r["title"] == "Favourites" for r in client.get(
        "/search/everything", headers=hdr,
        params={"q": "favour", "kind": "playlist"}).json()["items"])


def test_a_song_with_two_files_is_one_row(client, hdr, mine, monkeypatch):
    # Two canonical files for one song made the library's join answer it twice, and the
    # app keys its list by kind, place and id: a repeat there is a crash.
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [])
    monkeypatch.setattr(ytm, "search_albums", lambda q, limit=6: [])
    monkeypatch.setattr(ytm, "search_artists", lambda q, limit=4: [])
    song = mine[2]
    for sha in ("aa" * 32, "bb" * 32):
        db.run("insert into media(track_id,sha256,codec,bitrate,bytes,path,role)"
               " values(%s,%s,'aac',128,1,%s,'canonical')", (song["id"], sha, f"/x/{sha}.m4a"))
    items = client.get("/search/everything", headers=hdr,
                       params={"q": "Chandelier", "kind": "song"}).json()["items"]
    keys = [(r["kind"], r["place"], r["id"]) for r in items]
    assert ("song", "library", str(song["id"])) in keys
    assert len(keys) == len(set(keys))


def test_a_song_fetched_again_keeps_one_file(mine):
    # The second file to land is the song's file; the first is kept but no longer the
    # canonical one, so no list joins the song to two files.
    song = mine[0]
    for sha in ("cc" * 32, "dd" * 32):
        db.run("insert into media(track_id,sha256,codec,bitrate,bytes,path,role)"
               " values(%s,%s,'aac',128,1,%s,'canonical')", (song["id"], sha, f"/x/{sha}.m4a"))
        catalog.one_file(song["id"], sha)
    rows = db.all_("select sha256, role from media where track_id=%s order by sha256", (song["id"],))
    assert [(r["sha256"][:2], r["role"]) for r in rows] == [("cc", "replaced"), ("dd", "canonical")]
    # Fetched once more with the first file's bytes: that one is the song's again.
    catalog.one_file(song["id"], "cc" * 32)
    rows = db.all_("select sha256, role from media where track_id=%s order by sha256", (song["id"],))
    assert [r["role"] for r in rows] == ["canonical", "replaced"]


def test_a_song_found_elsewhere_says_whose_library_it_is_in(client, hdr, mine, monkeypatch):
    """`known` is anybody's here; `mine` is the asker's, and the row carries the house's
    own record of the song either way."""
    me = db.one("select id from users where name='chris'")["id"]
    theirs = _song("Hallelujah", ["Leonard Cohen"])
    ids = [catalog.track_row(t["id"])["provider_id"] for t in (mine[0], theirs)] + ["NEVERSEEN01"]
    names = ["Bohemian Rhapsody", "Hallelujah", "Something New"]
    monkeypatch.setattr(ytm, "search_songs", lambda q, limit=10: [
        {"video_id": i, "title": n, "artists": ["x"], "album": None, "duration_ms": 1000, "raw": {}}
        for i, n in zip(ids, names)])
    got = client.get("/search/everything", headers=hdr,
                     params={"q": "song", "where": "ytmusic", "kind": "song"}).json()["items"]
    by = {r["title"]: r for r in got}
    assert (by["Bohemian Rhapsody"]["mine"], by["Bohemian Rhapsody"]["track"]["id"]) == (True, mine[0]["id"])
    assert (by["Hallelujah"]["mine"], by["Hallelujah"]["known"]) == (False, True)
    assert by["Hallelujah"]["track"]["provider_id"] == ids[1]
    assert by["Something New"]["mine"] is False and "track" not in by["Something New"]

    monkeypatch.setattr(ytm, "album_tracks", lambda i: {
        "title": "A", "artist": "Queen", "year": "1975", "thumbnail": None,
        "tracks": [{"video_id": ids[0], "title": "Bohemian Rhapsody", "artists": [], "duration_ms": 1}]})
    row = client.get("/search/album", headers=hdr,
                     params={"place": "ytmusic", "id": "x"}).json()["tracks"][0]
    assert row["mine"] is True and row["track"]["id"] == mine[0]["id"]
    catalog.remember(me, theirs["id"])


def test_which_app_to_ask_youtube_as(client, hdr, cfg):
    assert client.get("/search/tube", headers=hdr).json() == {"client": None}
    f = cfg.data_dir / "tube-client.json"
    f.write_text('{"context": {"clientName": "X"}, "number": "1", "user_agent": "u"}')
    assert client.get("/search/tube", headers=hdr).json()["client"]["number"] == "1"
    f.write_text("not json")
    assert client.get("/search/tube", headers=hdr).json() == {"client": None}
    f.unlink()
