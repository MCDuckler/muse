"""Soundprints: Essentia's MusiCNN input rebuilt without Essentia, the Discogs-EffNet
print of a record, and records that sound alike offered together and judged alike in
the booth. The model itself is only run where its file is (MUSE_EFFNET)."""
from __future__ import annotations

import pathlib

import numpy as np
import pytest

from muse import catalog, db, recommend, soundprint, traits

DATA = pathlib.Path(__file__).parent / "data"


def _me() -> int:
    return db.one("select id from users where name='chris'")["id"]


def _song(vid, title, artist) -> int:
    t = catalog.create_from_ytm({"video_id": vid, "title": title, "artists": [artist],
                                 "album": None, "duration_ms": 200_000, "raw": {}},
                                download=False)
    db.run("update tracks set state='ready' where id=%s", (t["id"],))
    return t["id"]


def test_the_model_input_is_essentias_to_the_fifth_decimal():
    x = np.load(DATA / "mel_fixture_in.npy")
    ref = np.load(DATA / "mel_fixture_ref.npy")       # essentia TensorflowInputMusiCNN
    mine = soundprint.mel(x)
    assert mine.shape == ref.shape
    assert float(np.abs(mine - ref).max()) < 1e-4


def test_a_long_record_is_read_in_at_most_so_many_patches():
    m = np.zeros((20_000, 96), dtype=np.float32)
    assert soundprint.patches(m).shape == (soundprint.MOST_PATCHES, 128, 96)
    assert soundprint.patches(np.zeros((100, 96), dtype=np.float32)).shape[0] == 0


@pytest.mark.skipif(not soundprint.available(), reason="no Discogs-EffNet model here")
def test_the_model_hears_a_print_and_styles():
    x = np.load(DATA / "mel_fixture_in.npy")
    emb, acts = soundprint.of_audio(np.tile(x, 3))
    assert emb.shape == (1280,) and acts.shape == (400,)
    assert len(soundprint.styles()) == 400


def _print(client, tid, vec):
    soundprint.remember(tid, np.asarray(vec, dtype=np.float32), None)


def test_records_that_sound_alike_come_together_and_the_booth_says_so(client):
    me = _me()
    rng = np.random.default_rng(3)
    base = rng.standard_normal(1280)
    seed = _song("SP1", "Hard One", "Act A")
    twin = _song("SP2", "Hard Two", "Act B")
    other = _song("SP3", "Soft", "Act C")
    for n in range(6):               # a library to centre against
        _print(client, _song(f"SPX{n}", f"Filler {n}", f"Filler {n}"), rng.standard_normal(1280))
    _print(client, seed, base)
    _print(client, twin, base + 0.3 * rng.standard_normal(1280))
    _print(client, other, -base)
    near = soundprint.nearest(seed, top=3)
    assert near[0][0] == twin and near[0][1] > 0.8
    assert soundprint.similarity(seed, other) < 0
    picks = recommend.recommend(me, {seed: 1.0}, limit=5, network=False)
    p = next(p for p in picks if p.key == twin)
    assert p.lead == "sound" and p.why.startswith("sounds like Hard One")
    assert other not in [q.key for q in picks]
    _, words = traits.judge({"track_id": seed}, {"track_id": twin})
    assert "sounds alike" in words
    _, words = traits.judge({"track_id": seed}, {"track_id": other})
    assert "a different sound" in words


def test_a_record_that_would_not_decode_is_not_tried_again(client, monkeypatch, tmp_path):
    t = _song("SPB", "Broken", "Act")
    db.run("insert into media(track_id, path, bytes, sha256, role) values(%s,%s,1,'x','canonical')",
           (t, str(tmp_path / "missing.m4a")))
    monkeypatch.setattr(soundprint, "_model", lambda: (_ for _ in ()).throw(AssertionError))
    soundprint._ahead.clear()
    assert soundprint.one(tmp_path) is True
    assert db.one("select print from soundprints where track_id=%s", (t,))["print"] is None
    assert soundprint.one(tmp_path) is False
