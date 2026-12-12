"""Somebody else's playlist, found in a search: opened, saved as a copy, refreshed.

A search could already find your own playlists, and a YouTube link could be mirrored
from the services screen — but a playlist that turned up while looking for something
was a row nobody could do anything with. Now it opens like a record does, saving it
makes a copy in your library, and that copy can be read again from the original.
"""
from __future__ import annotations

from muse import db, linked, routes_linked, search, ytm


def _preview(remote_id, limit=2000):
    return {
        "remote_id": ytm.playlist_id(remote_id), "name": "Late Night", "owner": "dj",
        "image": "https://lh3.googleusercontent.com/x=w544-h544", "count": 2,
        "url": "https://music.youtube.com/playlist?list=PLlate",
        "tracks": [
            {"remote_id": "vidA", "video_id": "vidA", "title": "A", "artists": ["One"],
             "album": None, "duration_ms": 1000, "image": None},
            {"remote_id": "vidB", "video_id": "vidB", "title": "B", "artists": ["Two"],
             "album": "Rec", "duration_ms": 2000, "image": None},
        ],
    }


def test_a_search_finds_other_peoples_playlists(client, hdr, monkeypatch):
    monkeypatch.setattr(ytm, "search_playlists", lambda q, limit=6: [
        {"playlist_id": "PLlate", "title": "Late Night", "author": "dj", "count": 40,
         "thumbnail": "https://lh3.googleusercontent.com/x"}])
    monkeypatch.setattr(linked, "search_soundcloud_playlists", lambda q, limit=6: [
        {"remote_id": "dj/sets/late", "title": "Late Night Set", "author": "dj",
         "count": 12, "thumbnail": None, "is_album": False}])

    got = client.get("/search/everything", headers=hdr,
                     params={"q": "late night", "kind": "playlist"}).json()["items"]
    remote = {(h["place"], h["id"]): h for h in got if h["place"] != "library"}
    yt = remote[("ytmusic", "PLlate")]
    assert yt["kind"] == "playlist" and yt["provider"] == "youtube"
    assert yt["subtitle"] == "Playlist · dj · 40 songs"
    assert yt["playlist_id"] is None
    assert remote[("soundcloud", "dj/sets/late")]["provider"] == "soundcloud"


def test_a_pasted_playlist_link_is_answered_with_that_playlist(client, hdr, monkeypatch):
    monkeypatch.setattr(ytm, "playlist_preview", _preview)
    got = client.get("/search/everything", headers=hdr, params={
        "q": "https://www.youtube.com/playlist?list=PLlate1234"}).json()
    assert [(h["kind"], h["id"]) for h in got["items"]] == [("playlist", "PLlate1234")]


def test_a_found_playlist_opens_without_being_kept(client, hdr, monkeypatch):
    monkeypatch.setattr(ytm, "playlist_preview", _preview)
    r = client.get("/linked/youtube/playlist", headers=hdr,
                   params={"remote_id": "https://music.youtube.com/playlist?list=PLlate"})
    assert r.status_code == 200, r.text
    got = r.json()
    assert got["name"] == "Late Night" and got["saved"] is None
    assert got["image"].startswith("https://"), "the copy needs the picture as it is"
    assert got["cover_url"].startswith("/art/remote")
    assert [(t["place"], t["id"], t["known"]) for t in got["tracks"]] == [
        ("ytmusic", "vidA", False), ("ytmusic", "vidB", False)]
    assert db.one("select count(*) n from playlists")["n"] == 0, "looking keeps nothing"


def test_only_public_lists_open_without_an_account(client, hdr):
    r = client.get("/linked/deezer/playlist", headers=hdr, params={"remote_id": "1"})
    assert r.status_code == 400


def test_a_soundcloud_set_is_saved_without_linking(client, hdr, monkeypatch):
    r = client.post("/linked/soundcloud/sync", headers=hdr, json={
        "remote_id": "https://soundcloud.com/dj/sets/late?si=x", "name": "Late"})
    assert r.status_code == 200, r.text
    assert r.json()["queued"] == ["dj/sets/late"]
    # Your own likes still need you to say who you are.
    assert client.post("/linked/deezer/sync", headers=hdr,
                       json={"remote_id": "123"}).status_code == 409


def test_a_saved_copy_refreshes_from_the_original(client, hdr, monkeypatch):
    tracks = [{"remote_id": "vidA", "video_id": "vidA", "title": "A",
               "artists": ["One"], "album": None, "duration_ms": 1000}]
    monkeypatch.setattr(ytm, "playlist_tracks",
                        lambda rid, auth=None, limit=2000: list(tracks))
    monkeypatch.setattr(ytm, "playlist_preview", _preview)

    client.post("/linked/youtube/sync", headers=hdr,
                json={"remote_id": "PLlate", "name": "Late Night"})
    job = db.one("select payload from jobs where kind='mirror' order by id desc limit 1")
    pid = routes_linked.run_mirror_job(job["payload"])["playlist_id"]
    assert client.get("/linked/youtube/playlist", headers=hdr,
                      params={"remote_id": "PLlate"}).json()["saved"]["id"] == pid

    # The original changes: one song comes off, two go on.
    tracks[:] = [{"remote_id": v, "video_id": v, "title": v, "artists": ["X"],
                  "album": None, "duration_ms": 1000} for v in ("vidB", "vidC")]
    r = client.post(f"/linked/playlists/{pid}/resync", headers=hdr)
    assert r.status_code == 202, r.text
    job = db.one("select payload from jobs where kind='mirror' order by id desc limit 1")
    assert job["payload"]["remote_id"] == "PLlate" and job["payload"]["name"] == "Late Night"
    assert routes_linked.run_mirror_job(job["payload"])["playlist_id"] == pid

    full = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert sorted(t["title"] for t in full["items"]) == ["vidB", "vidC"]
    assert db.one("select count(*) n from playlists")["n"] == 1, "refreshed, not copied"

    # Now a search says it is already yours.
    monkeypatch.setattr(ytm, "search_playlists", lambda q, limit=6: [
        {"playlist_id": "PLlate", "title": "Late Night", "author": "dj", "count": 2,
         "thumbnail": None}])
    hit = next(h for h in client.get("/search/everything", headers=hdr, params={
        "q": "late", "kind": "playlist", "where": "ytmusic"}).json()["items"])
    assert hit["known"] and hit["playlist_id"] == pid


def test_a_local_playlist_has_nothing_to_refresh_from(client, hdr):
    pid = db.one("insert into playlists(owner_id, name) values(1, 'Mine') returning id")["id"]
    assert client.post(f"/linked/playlists/{pid}/resync", headers=hdr).status_code == 400
    assert client.post("/linked/playlists/9999/resync", headers=hdr).status_code == 404


def test_soundcloud_set_ids_come_from_their_links():
    assert linked.sc_remote_id("https://soundcloud.com/dj/sets/late") == "dj/sets/late"
    assert linked.sc_remote_id("https://soundcloud.com/dj/likes") is None
    assert search._SC_SET.search("look https://soundcloud.com/dj/sets/late-night ok")
