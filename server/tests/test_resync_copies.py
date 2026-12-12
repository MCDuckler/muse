"""A copy of somebody else's list — taken from a search — follows the original.

The phone's "Sync now" asks /sync/playlists/{id}/pull. For anything but Spotify and a
signed-in YouTube Music that answered "unknown sync provider", so a SoundCloud set or a
YouTube playlist taken from a search could never be brought up to date.
"""
from __future__ import annotations

from muse import db, routes_linked, ytm


def test_a_taken_list_is_read_again_from_the_original(client, hdr, monkeypatch):
    tracks = [{"remote_id": "vidA", "video_id": "vidA", "title": "A", "artists": ["One"],
               "album": None, "duration_ms": 1000}]
    monkeypatch.setattr(ytm, "playlist_tracks", lambda rid, auth=None, limit=2000: list(tracks))
    monkeypatch.setattr(ytm, "playlist_name", lambda rid, auth=None: "Late Night")

    r = client.post("/search/take", headers=hdr,
                    json={"place": "ytmusic", "kind": "playlist", "id": "PLlate", "title": "Late Night"})
    assert r.status_code == 200, r.text
    job = db.one("select payload from jobs where kind='mirror' order by id desc limit 1")
    pid = routes_linked.run_mirror_job(job["payload"])["playlist_id"]

    tracks[:] = [{"remote_id": v, "video_id": v, "title": v, "artists": ["X"],
                  "album": None, "duration_ms": 1000} for v in ("vidB", "vidC")]
    r = client.post(f"/sync/playlists/{pid}/pull", headers=hdr)
    assert r.status_code == 200, r.text
    job = db.one("select payload from jobs where kind='mirror' order by id desc limit 1")
    assert job["payload"]["remote_id"] == "PLlate"
    assert routes_linked.run_mirror_job(job["payload"])["playlist_id"] == pid

    full = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert sorted(t["title"] for t in full["items"]) == ["vidB", "vidC"]
    assert db.one("select count(*) n from playlists")["n"] == 1, "refreshed, not copied"


def test_a_soundcloud_copy_needs_no_account_to_refresh(client, hdr):
    pid = db.one("""insert into playlists(owner_id, name, kind, remote_id, sync_mode)
                    values(1, 'Late', 'soundcloud', 'dj/sets/late', 'pull') returning id""")["id"]
    r = client.post(f"/sync/playlists/{pid}/pull", headers=hdr)
    assert r.status_code == 200, r.text
    job = db.one("select payload from jobs where kind='mirror' order by id desc limit 1")
    assert job["payload"]["provider"] == "soundcloud"
    assert job["payload"]["remote_id"] == "dj/sets/late"
