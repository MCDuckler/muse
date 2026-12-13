"""How a record sounds, as a model trained on Discogs hears it: a soundprint.

What goes with what was, until now, only ever what people did — the lists songs share,
what was played around them, what a service's listeners play together. That knows
nothing of a trance edit somebody made last week or a DJ who shares a name with a
crooner. A soundprint is the record itself: Discogs-EffNet (MTG, Essentia; trained to
tell Discogs' 400 styles apart) turns each three seconds of it into 1280 numbers, and
the average of those is how the record sounds. Two records whose prints point the same
way sound alike, whoever made them and whoever has heard of them.

The model wants Essentia's MusiCNN input: 16 kHz mono, 512-sample frames every 256, the
power spectrum through 96 Slaney mel bands, log10(1 + 10000·x), in patches of 128 frames
every 62. Essentia is not needed for that — the frame window is a Hann window, and the
filterbank is Essentia's own, read out of it once (assets/effnet_melfb.npy); checked
against Essentia on records from this library: the same prints, cosine 1.000000.

The model's licence (CC BY-NC-SA 4.0) is for non-commercial use: a house, not a shop.
Its file is fetched when the image is built (Dockerfile), not kept in the repository.

Worked through in the background, a record at a time on one core ([SoundprintWorker]),
like the beats; recommend.py reads the prints as `sound`, traits.py for "sounds alike".
"""
from __future__ import annotations

import json
import logging
import os
import pathlib
import subprocess
import threading
import time

import numpy as np

from . import db

log = logging.getLogger("muse.soundprint")

MODEL = "discogs-effnet-bsdynamic-1"
MODEL_PATH = pathlib.Path(os.environ.get(
    "MUSE_EFFNET", "/opt/models/discogs-effnet-bsdynamic-1.onnx"))
ASSETS = pathlib.Path(__file__).parent / "assets"

SR = 16000
FRAME, HOP = 512, 256
PATCH, PATCH_HOP = 128, 62
# A DJ's hour-long mix is not read whole: the first ten minutes, and of those at most
# this many patches (three seconds each), spread evenly — the average settles long
# before, and the library is printed in half the time.
MOST_SECONDS = 600
MOST_PATCHES = 64
BATCH = 32
STYLES_KEPT = 5

_session = None
_lock = threading.Lock()


def available() -> bool:
    return MODEL_PATH.exists()


def _model():
    global _session
    with _lock:
        if _session is None:
            import onnxruntime as ort
            opts = ort.SessionOptions()
            # One core: a small server stays a server.
            opts.intra_op_num_threads = 1
            opts.inter_op_num_threads = 1
            _session = ort.InferenceSession(str(MODEL_PATH), opts,
                                            providers=["CPUExecutionProvider"])
        return _session


_fb = None
_styles = None


def _filterbank() -> np.ndarray:
    global _fb
    if _fb is None:
        _fb = np.load(ASSETS / "effnet_melfb.npy").astype(np.float32)   # 96 x 257
    return _fb


def styles() -> list[str]:
    global _styles
    if _styles is None:
        _styles = json.loads((ASSETS / "effnet_styles.json").read_text())
    return _styles


def decode(path: pathlib.Path, seconds: int = MOST_SECONDS) -> np.ndarray:
    out = subprocess.run(
        ["ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-t", str(seconds),
         "-ac", "1", "-ar", str(SR), "-f", "f32le", "-"],
        capture_output=True, timeout=300, check=True)
    return np.frombuffer(out.stdout, dtype=np.float32)


def mel(x: np.ndarray) -> np.ndarray:
    """Essentia's TensorflowInputMusiCNN, frame by frame: (frames, 96)."""
    n = 0 if len(x) < FRAME else int(np.ceil((len(x) - FRAME) / HOP)) + 1
    if n == 0:
        return np.zeros((0, 96), dtype=np.float32)
    pad = np.zeros(FRAME + HOP * n, dtype=np.float32)
    pad[:len(x)] = x
    frames = np.lib.stride_tricks.sliding_window_view(pad, FRAME)[::HOP][:n]
    window = np.hanning(FRAME).astype(np.float32)
    fb = _filterbank()
    out = np.empty((n, fb.shape[0]), dtype=np.float32)
    for i in range(0, n, 4096):          # in pieces: a whole record's spectrum is big
        p = np.abs(np.fft.rfft(frames[i:i + 4096] * window, axis=1)) ** 2
        out[i:i + 4096] = np.log10(1 + 10000 * (p.astype(np.float32) @ fb.T))
    return out


def patches(m: np.ndarray) -> np.ndarray:
    starts = list(range(0, len(m) - PATCH + 1, PATCH_HOP))
    if not starts:
        return np.zeros((0, PATCH, m.shape[1]), dtype=np.float32)
    if len(starts) > MOST_PATCHES:
        pick = np.linspace(0, len(starts) - 1, MOST_PATCHES).round().astype(int)
        starts = [starts[i] for i in pick]
    return np.stack([m[s:s + PATCH] for s in starts])


def of_audio(x: np.ndarray) -> tuple[np.ndarray, np.ndarray] | None:
    """(the print, the 400 style scores) of 16 kHz mono audio, or None if too short."""
    ps = patches(mel(x))
    if not len(ps):
        return None
    sess = _model()
    embs, acts = [], []
    for i in range(0, len(ps), BATCH):
        a, e = sess.run(["activations", "embeddings"], {"melspectrogram": ps[i:i + BATCH]})
        embs.append(e)
        acts.append(a)
    return np.concatenate(embs).mean(0), np.concatenate(acts).mean(0)


def of_file(path: pathlib.Path) -> tuple[np.ndarray, np.ndarray] | None:
    return of_audio(decode(path))


def remember(track_id: int, emb: np.ndarray | None, acts: np.ndarray | None) -> None:
    top = []
    if acts is not None:
        names = styles()
        top = [[names[i], round(float(acts[i]), 3)]
               for i in np.argsort(-acts)[:STYLES_KEPT]]
    db.run("""insert into soundprints(track_id, model, print, styles)
              values(%s,%s,%s,%s)
              on conflict (track_id) do update
                set model=excluded.model, print=excluded.print, styles=excluded.styles,
                    made_at=now()""",
           (track_id, MODEL, emb.astype(np.float16).tobytes() if emb is not None else None,
            json.dumps(top)))
    forget()


# ------------------------------------------------------------------ reading them back
_MATRIX: tuple[float, dict[int, int], list[int], np.ndarray | None] | None = None
_FRESH_S = 600


def matrix() -> tuple[dict[int, int], list[int], np.ndarray | None]:
    """Every print, centred and normalised (rows of unit length), held for ten minutes:
    (track id → row, the ids by row, the rows)."""
    global _MATRIX
    if _MATRIX and time.monotonic() - _MATRIX[0] < _FRESH_S:
        return _MATRIX[1], _MATRIX[2], _MATRIX[3]
    rows = db.all_("select track_id, print from soundprints where print is not null and model=%s",
                   (MODEL,))
    if not rows:
        _MATRIX = (time.monotonic(), {}, [], None)
        return {}, [], None
    ids = [r["track_id"] for r in rows]
    m = np.frombuffer(b"".join(bytes(r["print"]) for r in rows), dtype=np.float16)
    m = m.reshape(len(rows), -1).astype(np.float32)
    m -= m.mean(0, keepdims=True)          # what every record shares says nothing
    norms = np.linalg.norm(m, axis=1, keepdims=True)
    norms[norms == 0] = 1
    _MATRIX = (time.monotonic(), {t: i for i, t in enumerate(ids)}, ids, m / norms)
    return _MATRIX[1], _MATRIX[2], _MATRIX[3]


def forget() -> None:
    global _MATRIX
    _MATRIX = None


# Where on the cosine of two centred prints "nothing alike" ends and "as alike as two
# records get" begins: measured over 2000 of this library's prints (calibrate(),
# 2026-12-13): a random pair p50 -0.02, p90 0.32; a record's 10th-best match 0.60,
# its best 0.73 (p90 0.85).
LOW, HIGH = 0.30, 0.75


def alike01(sim: float) -> float:
    """A prints' cosine on a 0 to 1 scale that tells records apart."""
    return min(1.0, max(0.0, (sim - LOW) / (HIGH - LOW)))


def calibrate(sample: int = 2000, seed: int = 7) -> dict:
    """What the cosines look like here: each sampled record's best match, and random
    pairs — to set LOW (a random pair) and HIGH (a near-best match)."""
    _, ids, m = matrix()
    if m is None or len(ids) < 10:
        return {}
    rng = np.random.default_rng(seed)
    rows = rng.choice(len(ids), size=min(sample, len(ids)), replace=False)
    sims = m[rows] @ m.T
    sims[np.arange(len(rows)), rows] = -1
    best = sims.max(1)
    tenth = np.sort(sims, axis=1)[:, -10]
    rand = sims[np.arange(len(rows)), rng.integers(0, len(ids), len(rows))]
    q = lambda a, p: round(float(np.percentile(a, p)), 3)   # noqa: E731
    return {"random p50": q(rand, 50), "random p90": q(rand, 90),
            "10th best p50": q(tenth, 50), "best p50": q(best, 50), "best p90": q(best, 90)}


def has(track_id: int) -> bool:
    return track_id in matrix()[0]


def nearest(track_id: int, top: int = 60) -> list[tuple[int, float]]:
    """The records that sound most like [track_id]: (id, cosine), best first."""
    at, ids, m = matrix()
    i = at.get(track_id)
    if m is None or i is None or len(ids) < 2:
        return []
    sims = m @ m[i]
    sims[i] = -1
    top = min(top, len(ids) - 1)
    best = np.argpartition(-sims, top - 1)[:top]
    best = best[np.argsort(-sims[best])]
    return [(ids[j], float(sims[j])) for j in best]


def similarity(a: int, b: int) -> float | None:
    """Cosine of two records' prints, or None when either has none."""
    at, _, m = matrix()
    i, j = at.get(a), at.get(b)
    if m is None or i is None or j is None:
        return None
    return float(m[i] @ m[j])


# ------------------------------------------------------------------ the worker
BETWEEN = 0.5
IDLE = 300.0


# The next records to print, asked for this many at a time: choosing the most played of
# twenty thousand unprinted records takes seconds, printing one takes one.
AHEAD = 200
_ahead: list[dict] = []


def _next() -> dict | None:
    while True:
        if not _ahead:
            _ahead.extend(db.all_(
                """select t.id, m.path from tracks t
                     join media m on m.track_id = t.id and m.role = 'canonical'
                     left join (select track_id, count(*) as plays from listens
                                 group by 1) l on l.track_id = t.id
                    where t.state = 'ready'
                      and not exists (select 1 from soundprints s where s.track_id = t.id
                                         and s.model = %s)
                    order by coalesce(l.plays, 0) desc, t.id desc
                    limit %s""", (MODEL, AHEAD)))
            if not _ahead:
                return None
        t = _ahead.pop(0)
        # Printed meanwhile (asked for twice, say): the next one.
        if not db.one("select 1 from soundprints where track_id=%s and model=%s",
                      (t["id"], MODEL)):
            return t


def one(data_dir: pathlib.Path) -> bool:
    """Print the next record that has none. True if there was one."""
    t = _next()
    if not t:
        return False
    path = pathlib.Path(t["path"])
    if not path.is_absolute():
        path = data_dir / path
    try:
        got = of_file(path)
    except Exception as e:  # noqa: BLE001 — a file that will not decode is written down
        log.info("no soundprint for %s: %s", t["id"], e)
        got = None
    remember(t["id"], *(got or (None, None)))
    return True


class SoundprintWorker:
    def __init__(self, cfg):
        self.cfg = cfg
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        if self._thread or not available():
            if not available():
                log.info("no soundprint model at %s: not printing", MODEL_PATH)
            return
        self._thread = threading.Thread(target=self._run, name="soundprint", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()

    def _run(self) -> None:
        while not self._stop.is_set():
            try:
                worked = one(pathlib.Path(self.cfg.data_dir))
            except Exception as e:  # noqa: BLE001
                log.warning("soundprint: %s", e)
                worked = False
            self._stop.wait(BETWEEN if worked else IDLE)
