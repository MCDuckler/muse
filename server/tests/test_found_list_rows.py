"""A found list's songs say whether the house has them, the way a record's do.

A YouTube Music playlist opened from the search drew every song as a stranger's hit,
including the ones already here — so nothing on it changed as a saved copy's songs came
in. Songs the house has now come with the house's own row.
"""
from __future__ import annotations

from muse import ytm


def test_songs_already_here_come_with_the_houses_row(client, hdr, monkeypatch):
    made = client.post("/tracks/resolve", headers=hdr, json={"video_id": "vidHERE00001"})
    assert made.status_code in (200, 202), made.text
    monkeypatch.setattr(ytm, "playlist_tracks", lambda rid, auth=None, limit=2000: [
        {"remote_id": v, "video_id": v, "title": v, "artists": ["X"], "album": None,
         "duration_ms": 1000} for v in ("vidHERE00001", "vidNEW000001")])
    monkeypatch.setattr(ytm, "playlist_name", lambda rid, auth=None: "Late Night")

    got = client.get("/search/album", headers=hdr,
                     params={"place": "ytmusic", "kind": "playlist", "id": "PLlate"}).json()
    rows = {r["id"]: r for r in got["tracks"]}
    assert rows["vidHERE00001"]["known"] is True
    assert rows["vidHERE00001"]["track"]["id"] == made.json()["id"]
    assert rows["vidNEW000001"]["track"] is None
