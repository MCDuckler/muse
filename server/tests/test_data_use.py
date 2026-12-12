"""What a phone downloads: the lighter copy for mobile data, covers no bigger than a
screen, lyrics a phone may keep, conversions that do not grow a song, and the house's
fast-moving news sent at most once a second."""
from __future__ import annotations

import asyncio
import io
import subprocess

import pytest

from muse import app as app_mod
from muse import audiofile, lighter, routes_play


def _upload(client, hdr, tmp_path, name: str, bitrate: str, seconds: int = 4) -> dict:
    f = tmp_path / f"{name}.m4a"
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi",
                    "-i", f"anoisesrc=d={seconds}:a=0.3", "-ac", "2", "-c:a", "aac",
                    "-b:a", bitrate, "-metadata", f"title={name}",
                    "-metadata", "artist=Someone", str(f)], check=True)
    with f.open("rb") as fh:
        r = client.post("/uploads", headers=hdr,
                        files={"audio": (f.name, io.BytesIO(fh.read()), "audio/mp4")})
    assert r.status_code in (200, 201), r.text
    return r.json()


def test_a_big_song_has_a_lighter_copy_and_the_full_one_stays(client, hdr, tmp_path):
    song = _upload(client, hdr, tmp_path, "big", "256k")
    full = client.get(f"/tracks/{song['id']}/stream", headers=hdr)
    light = client.get(f"/tracks/{song['id']}/stream?q=saver", headers=hdr)
    assert full.status_code == light.status_code == 200
    assert "saver" in light.headers["etag"] and "saver" not in full.headers["etag"]
    assert len(light.content) < len(full.content) * 0.6
    # And it is the same copy every time — a seek halfway through gets the same bytes.
    part = client.get(f"/tracks/{song['id']}/stream?q=saver",
                      headers={**hdr, "Range": "bytes=100-199"})
    assert part.status_code == 206 and part.content == light.content[100:200]
    # The song carries which file it is, for a phone's kept copy.
    assert song.get("audio_version")


def test_a_small_song_is_its_own_lighter_copy(client, hdr, tmp_path):
    song = _upload(client, hdr, tmp_path, "small", "64k")
    full = client.get(f"/tracks/{song['id']}/stream", headers=hdr)
    light = client.get(f"/tracks/{song['id']}/stream?q=saver", headers=hdr)
    assert light.headers["etag"] == full.headers["etag"]
    assert light.content == full.content


def test_which_songs_get_a_lighter_copy():
    assert lighter.saver_wanted({"codec": "aac", "bitrate": 160_000, "duration_ms": 200_000})
    assert lighter.saver_wanted({"codec": "alac", "bitrate": 900_000, "duration_ms": 200_000})
    assert not lighter.saver_wanted({"codec": "aac", "bitrate": 96_000, "duration_ms": 200_000})
    assert not lighter.saver_wanted({"codec": "aac", "bitrate": 160_000,
                                     "duration_ms": 60 * 60 * 1000})


def test_a_conversion_keeps_a_small_song_small():
    assert audiofile.aac_rate_for(128_000) == "128k"
    assert audiofile.aac_rate_for(320_000) == "160k"
    assert audiofile.aac_rate_for(900_000) == "160k"
    assert audiofile.aac_rate_for(32_000) == "64k"
    assert audiofile.aac_rate_for(None) == "160k"


def test_a_huge_cover_is_served_no_bigger_than_a_screen(tmp_path):
    from PIL import Image
    big = tmp_path / "abc.jpg"
    Image.new("RGB", (2400, 2400), (200, 30, 30)).save(big, quality=95)
    out = lighter.cover_lg(big, "abc")
    assert out != big
    with Image.open(out) as img:
        assert max(img.size) == lighter.COVER_LG_PX
    small = tmp_path / "def.jpg"
    Image.new("RGB", (600, 600)).save(small)
    assert lighter.cover_lg(small, "def") == small


def test_lyrics_say_how_long_a_phone_may_keep_them(client, hdr, tmp_path, monkeypatch):
    song = _upload(client, hdr, tmp_path, "words", "128k", seconds=2)

    class Found:
        status_code = 200

        def json(self):
            return {"syncedLyrics": "[00:01.00]la", "plainLyrics": "la"}

    monkeypatch.setattr(routes_play.httpx, "get", lambda url, **kw: Found())
    first = client.get(f"/tracks/{song['id']}/lyrics", headers=hdr)
    again = client.get(f"/tracks/{song['id']}/lyrics", headers=hdr)
    for r in (first, again):
        assert f"max-age={routes_play.LYRICS_HOLD_S}" in r.headers["cache-control"]


def test_progress_goes_out_at_most_once_a_second_and_the_last_one_always(monkeypatch):
    async def run():
        loop = asyncio.get_running_loop()
        monkeypatch.setattr(app_mod, "_loop", loop)
        monkeypatch.setattr(app_mod, "_EVERY", 0.2)
        q: asyncio.Queue = asyncio.Queue()
        app_mod._subscribers.add((1, q))
        try:
            for n in range(20):
                app_mod.publish("track_progress",
                                {"track_id": 99, "stage": "downloading", "percent": n / 20})
            await asyncio.sleep(0.05)
            app_mod.publish("track_progress", {"track_id": 99, "stage": "converting"})
            app_mod.publish("track_progress",
                            {"track_id": 99, "stage": "converting", "percent": 0.5})
            app_mod.publish("track_ready", {"track_id": 99})
            await asyncio.sleep(0.4)
            got = []
            while not q.empty():
                got.append(q.get_nowait())
            return got
        finally:
            app_mod._subscribers.discard((1, q))

    got = asyncio.run(run())
    progress = [g for g in got if g.startswith("event: track_progress")]
    # The first downloading tick, the new stage at once, and the last converting tick
    # when its window closes — not twenty-two of them.
    assert len(progress) == 3, got
    assert '"percent": 0.0' in progress[0]
    assert '"converting"' in progress[1]
    assert '"percent": 0.5' in progress[2]
    # Everything else goes straight through.
    assert any(g.startswith("event: track_ready") for g in got)
