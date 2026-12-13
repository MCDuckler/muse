"""Lyrics and listening history — the two things a player needs that are not audio."""
from __future__ import annotations

import pathlib
import re
import time
import subprocess

import httpx
from fastapi import APIRouter, Body, Depends, HTTPException, Response
from psycopg.types.json import Json

from . import catalog, db, traits
from . import analysis as _analysis
from . import beats as _beats
from . import peaks as _peaks
from . import pool
from . import pulse as _pulse
from . import scrobble
from .deps import cfg, current_user

router = APIRouter()

LRCLIB = "https://lrclib.net/api/get"
# LRCLIB throttles hard (roughly one request per 30s on the public endpoint), so this
# is fetch-on-demand and cached forever. A miss is cached too — an instrumental will
# not gain lyrics by being asked twice.
UA = "muse/0.1 (personal music server; https://github.com/local/muse)"


@router.get("/tracks/{track_id}/peaks")
def peaks(track_id: int, response: Response, slices: int = _peaks.SLICES,
          bands: bool = False, user: dict = Depends(current_user)):
    """The song's loudness, a slice at a time, for drawing the seek bar as its shape.

    Only for a song whose audio is here: the shape of something not downloaded yet is
    not known, and the bar draws flat until it is."""
    t = catalog.track_row(track_id)
    if not t or not t.get("path"):
        raise HTTPException(404, "not ready" if t else "no such track")
    audio = pathlib.Path(t["path"])
    if not audio.exists():
        raise HTTPException(404, "the audio is missing")
    try:
        shape = _peaks.for_track(cfg().data_dir, audio, t["sha256"],
                                 slices=slices, bands=bands)
    except (subprocess.SubprocessError, OSError) as e:
        raise HTTPException(502, "could not read the audio") from e
    # The same file always has the same shape, and the file is named by its hash.
    response.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    if bands:
        return {"bands": shape, "slices": len(shape["low"])}
    return {"peaks": shape, "slices": len(shape)}


@router.get("/tracks/{track_id}/pulse")
def pulse(track_id: int, response: Response, user: dict = Depends(current_user)):
    """The song's sound fifty times a second — five bands, the kick, the onsets, and
    each stem where the song is in parts — for the show (pulse.py). Bytes, base64."""
    t = catalog.track_row(track_id)
    if not t or not t.get("path"):
        raise HTTPException(404, "not ready" if t else "no such track")
    audio = pathlib.Path(t["path"])
    if not audio.exists():
        raise HTTPException(404, "the audio is missing")
    stems = pool.part_here(t["sha256"], "stems")
    try:
        packed = _pulse.for_track(cfg().data_dir, audio, t["sha256"], stems)
    except (subprocess.SubprocessError, OSError) as e:
        raise HTTPException(502, "could not read the audio") from e
    # With the stems the answer is final; without, the record may be taken apart
    # later and the fuller answer should be asked for again then.
    response.headers["Cache-Control"] = (
        "private, max-age=31536000, immutable" if stems else "private, max-age=600")
    return packed


@router.get("/tracks/{track_id}/analysis")
def analysis(track_id: int, response: Response, structure: bool = False,
             user: dict = Depends(current_user)):
    """Where the song really starts and ends, how fast it goes, and where its beats are.

    What playing one song straight into the next is done from, and what anything that
    moves with the music keeps time by. Worked out on the first ask — about half a
    second a song — and kept; see beats.py.

    With ?structure=1, the same with the record's structure on it — its sections,
    drops and breakdowns, how loud each part is in each bar, its key by section, the
    places to come in and go out — built from the parts and the beats the pool handed
    in (structure.py), and the plain analysis where there are none yet."""
    t = catalog.track_row(track_id)
    if not t or not t.get("path"):
        raise HTTPException(404, "not ready" if t else "no such track")
    audio = pathlib.Path(t["path"])
    if not audio.exists():
        raise HTTPException(404, "the audio is missing")
    try:
        found = _beats.for_track(cfg().data_dir, audio, t["sha256"])
        # The library's tempo is the plain analysis's, whoever asks: the structure may
        # count another octave, and a track whose bpm flipped with every structure=1
        # ask and back with the worker's next pass was sorted and matched by both.
        plain_bpm = found.get("bpm")
        if structure:
            from . import structure as _structure
            found = _structure.for_track(cfg().data_dir, t, found)
    except (subprocess.SubprocessError, OSError) as e:
        raise HTTPException(502, "could not read the audio") from e
    if found.get("cues") and found.get("downbeats"):
        found["cues"] = _analysis.sane_cues(found["cues"], found["downbeats"])
    if (t.get("analysed_at") is None
            or t.get("bpm") != plain_bpm
            or t.get("beats_version") != _beats.VERSION):
        db.run("update tracks set bpm=%s, analysed_at=now(), beats_version=%s where id=%s",
               (plain_bpm, _beats.VERSION, track_id))
    # A record measured before there was a sound to it: given one now, and kept.
    if "sound" not in found and found.get("downbeats"):
        try:
            found = _beats.with_sound(cfg().data_dir, audio, t["sha256"], found)
        except (subprocess.SubprocessError, OSError):
            found["sound"] = None
    try:
        traits.remember(t, found)
    except Exception:  # noqa: BLE001 — the index is a convenience, the analysis is not
        pass
    hand = db.one("select out_ms, in_ms from track_cues where track_id=%s", (track_id,))
    if hand and (hand["out_ms"] is not None or hand["in_ms"] is not None):
        found = {**found, "hand_cues": {"out_ms": hand["out_ms"], "in_ms": hand["in_ms"]}}
    # The same file always has the same beats, and the file is named by its hash; the
    # structure is built again as the parts and the beats arrive.
    response.headers["Cache-Control"] = (
        "private, max-age=600" if structure else "private, max-age=31536000, immutable")
    return found


@router.get("/tracks/{track_id}/cues")
def cues(track_id: int, user: dict = Depends(current_user)):
    """Where a hand said this record leaves and comes in, if anybody has, and the pads
    a hand set or cleared. Asked apart from the analysis, which is cached for a year."""
    row = db.one("select out_ms, in_ms, pads, updated_at from track_cues where track_id=%s",
                 (track_id,))
    return {"track_id": track_id, "out_ms": row["out_ms"] if row else None,
            "in_ms": row["in_ms"] if row else None,
            "pads": (row["pads"] or {}) if row else {},
            "updated_at": row["updated_at"].isoformat() if row else None}


PADS = 8


@router.put("/tracks/{track_id}/cues")
def set_cues(track_id: int, body: dict = Body(...), user: dict = Depends(current_user)):
    """Keep a hand's cue: either or both of out_ms and in_ms; null clears one. The
    other is left as it was. `pads` names only the pads that changed: milliseconds a
    pad set by hand, null one cleared by hand, "auto" one given back to the booth."""
    if not catalog.track_row(track_id):
        raise HTTPException(404, "no such track")
    have = db.one("select out_ms, in_ms, pads from track_cues where track_id=%s",
                  (track_id,)) or {}
    out_ms = body["out_ms"] if "out_ms" in body else have.get("out_ms")
    in_ms = body["in_ms"] if "in_ms" in body else have.get("in_ms")
    for v in (out_ms, in_ms):
        if v is not None and (not isinstance(v, int) or v < 0):
            raise HTTPException(400, "a cue is milliseconds, or null")
    pads = dict(have.get("pads") or {})
    for k, v in (body.get("pads") or {}).items():
        if not str(k).isdigit() or not 1 <= int(k) <= PADS:
            raise HTTPException(400, f"a pad is 1 to {PADS}")
        if v == "auto":
            pads.pop(str(int(k)), None)
        elif v is None or (isinstance(v, int) and not isinstance(v, bool) and v >= 0):
            pads[str(int(k))] = v
        else:
            raise HTTPException(400, 'a pad is milliseconds, null or "auto"')
    db.run(
        """insert into track_cues(track_id, out_ms, in_ms, pads, set_by, updated_at)
           values(%s,%s,%s,%s,%s,now())
           on conflict (track_id) do update set out_ms=excluded.out_ms, in_ms=excluded.in_ms,
             pads=excluded.pads, set_by=excluded.set_by, updated_at=now()""",
        (track_id, out_ms, in_ms, Json(pads), user["id"]))
    return {"track_id": track_id, "out_ms": out_ms, "in_ms": in_ms, "pads": pads}


@router.get("/tracks/{track_id}/vocals")
def vocals(track_id: int, user: dict = Depends(current_user)):
    """Where the voice is, bar by bar, and what it sings — the lines when they can be
    trusted to be where the voice is, and the hook. See vocals.py. The bars are null
    until the record has been taken apart; the lyrics say "later" while LRCLIB is
    being given its thirty seconds."""
    from . import structure as _structure
    from . import vocals as _vocals

    t = catalog.track_row(track_id)
    if not t or not t.get("path"):
        raise HTTPException(404, "not ready" if t else "no such track")
    audio = pathlib.Path(t["path"])
    try:
        found = _beats.for_track(cfg().data_dir, audio, t["sha256"])
        # On the bars as the structure has them: the tracker may have moved the bar.
        found = _structure.for_track(cfg().data_dir, t, found)
    except (subprocess.SubprocessError, OSError) as e:
        raise HTTPException(502, "could not read the audio") from e
    return _vocals.for_track(cfg().data_dir, t, found.get("downbeats") or [])


# How long a phone may keep a song's lyrics before asking again: a week where there
# were some, a day where there were none (lrclib may have them by then).
LYRICS_HOLD_S = 7 * 24 * 3600
LYRICS_MISS_HOLD_S = 24 * 3600


def _lyrics_held(response: Response, synced, plain) -> None:
    hold = LYRICS_HOLD_S if (synced or plain) else LYRICS_MISS_HOLD_S
    response.headers["Cache-Control"] = f"private, max-age={hold}"


@router.get("/tracks/{track_id}/lyrics")
def lyrics(track_id: int, response: Response, refresh: bool = False,
           user: dict = Depends(current_user)):
    t = catalog.track_row(track_id)
    if not t:
        raise HTTPException(404, "no such track")

    cached = db.one("select * from lyrics where track_id=%s", (track_id,))
    if cached and not refresh:
        _lyrics_held(response, cached["synced"], cached["plain"])
        return {"track_id": track_id, "synced": cached["synced"], "plain": cached["plain"],
                "source": cached["source"], "cached": True}

    params = {
        "track_name": t["title"] or "",
        "artist_name": (t["artists"] or [""])[0],
        "album_name": t["album"] or "",
        "duration": round((t["duration_ms"] or 0) / 1000),
    }
    synced = plain = None
    source = "lrclib"
    try:
        r = httpx.get(LRCLIB, params=params, headers={"User-Agent": UA}, timeout=15)
        if r.status_code == 200:
            d = r.json()
            synced, plain = d.get("syncedLyrics"), d.get("plainLyrics")
        elif r.status_code == 404:
            source = "lrclib-miss"
        else:
            raise HTTPException(502, f"lrclib returned {r.status_code}")
    except httpx.HTTPError as e:
        raise HTTPException(502, f"lrclib unreachable: {e}")

    db.run(
        """insert into lyrics(track_id,synced,plain,source) values(%s,%s,%s,%s)
           on conflict (track_id) do update set synced=excluded.synced,
                 plain=excluded.plain, source=excluded.source, fetched_at=now()""",
        (track_id, synced, plain, source),
    )
    if not refresh:
        _lyrics_held(response, synced, plain)
    return {"track_id": track_id, "synced": synced, "plain": plain,
            "source": source, "cached": False}


# What put a song on, as a client names it: a word (station, made_list, playlist, album,
# artist, queue, search, booth, autodj, jam, ...). Anything else is kept as nothing rather
# than refused: a listen is worth more than its label.
_SOURCE = re.compile(r"^[a-z][a-z_]{0,23}$")


def listen_source(body: dict) -> tuple[str | None, str | None, int | None]:
    """A listen's [source], [source_id] (which station, list, ...) and [position] in it."""
    source = str(body.get("source") or "").strip().lower() or None
    if source and not _SOURCE.match(source):
        source = None
    sid = body.get("source_id")
    sid = (str(sid).strip()[:64] or None) if sid is not None and source else None
    try:
        pos = int(body["position"]) if body.get("position") is not None else None
    except (TypeError, ValueError):
        pos = None
    if pos is not None and not 0 <= pos < 1_000_000:
        pos = None
    return source, sid, pos


# How far back a client may say a listen began: one kept while offline and sent later.
STARTED_MOST_DAYS = 30


def listen_started(body: dict) -> float | None:
    """When the listen began, as the client says it (Unix seconds), where that is believable;
    else None, and it is now — what every client from before gets."""
    try:
        at = float(body["started_at"])
    except (KeyError, TypeError, ValueError):
        return None
    now = time.time()
    return at if now - STARTED_MOST_DAYS * 86400 <= at <= now + 300 else None


@router.post("/listens", status_code=201)
def record_listen(body: dict = Body(...), user: dict = Depends(current_user)):
    """One row per play attempt. `completed` is the client's call, not a guess from ms."""
    track_id = body.get("track_id")
    track = catalog.track_row(track_id) if track_id else None
    if not track:
        raise HTTPException(404, "no such track")
    ms_played, completed = int(body.get("ms_played", 0)), bool(body.get("completed", False))
    source, source_id, pos = listen_source(body)
    at = listen_started(body)
    row = db.one(
        """insert into listens(user_id,track_id,ms_played,completed,source,source_id,pos,
                               started_at)
           values(%s,%s,%s,%s,%s,%s,%s, coalesce(to_timestamp(%s), now()))
           returning id, started_at""",
        (user["id"], track_id, ms_played, completed, source, source_id, pos, at),
    )
    # Into a listening diary elsewhere, if this person keeps one. After the listen is
    # written and off to one side: see scrobble.after_a_listen.
    scrobble.after_a_listen(user["id"], row["id"], ms_played,
                            track.get("duration_ms"), completed)
    # The tally comes back with it, so a score can tick up at the moment the record
    # ends rather than the next time the app is opened. Counted rather than kept: the
    # listens are the record of what happened, and a number kept beside them can only
    # ever disagree with them.
    score = db.one("select count(*) n from listens where user_id=%s and completed",
                   (user["id"],))["n"]
    return {"id": row["id"], "started_at": row["started_at"], "score": score}


@router.post("/playback-log", status_code=201)
def playback_log(body: dict = Body(...), user: dict = Depends(current_user)):
    """What the audio engine did on a phone, as the phone wrote it down.

    Sent when the app comes back to the front, because the minute worth reading is the
    one it was not in front for. Only the last handful per person is kept — this is for
    answering "why did it stop" this week, not a diary. Since phones send only what is
    new since their last report (with a few lines before it), a handful is thirty.
    """
    lines = body.get("lines") or []
    if not isinstance(lines, list) or not lines:
        raise HTTPException(400, "lines required")
    text = "\n".join(str(l) for l in lines[-400:])[:60_000]
    db.run(
        """insert into playback_reports(user_id, device, build, lines)
           values(%s,%s,%s,%s)""",
        (user["id"], str(body.get("device") or "")[:120],
         str(body.get("build") or "")[:40], text),
    )
    db.run(
        """delete from playback_reports
            where user_id=%s and id not in (
                select id from playback_reports where user_id=%s
                 order by at desc limit 30)""",
        (user["id"], user["id"]),
    )
    return {"kept": True}


@router.get("/history")
def history(limit: int = 50, user: dict = Depends(current_user)):
    rows = db.all_(
        """select distinct on (l.track_id) l.track_id, l.started_at, l.ms_played, l.completed,
                  t.*, m.path
             from listens l join tracks t on t.id=l.track_id
             left join media m on m.track_id=t.id and m.role='canonical'
            where l.user_id=%s
            order by l.track_id, l.started_at desc""",
        (user["id"],),
    )
    rows.sort(key=lambda r: r["started_at"], reverse=True)
    return [{**catalog.public(r), "last_played": r["started_at"],
             "completed": r["completed"]} for r in rows[:limit]]


@router.get("/stats")
def stats(user: dict = Depends(current_user)):
    top = db.all_(
        """select t.id, t.title, t.artists, count(*) plays,
                  sum(l.ms_played) ms
             from listens l join tracks t on t.id=l.track_id
            where l.user_id=%s and l.completed
            group by t.id order by plays desc, ms desc limit 20""",
        (user["id"],),
    )
    totals = db.one(
        """select count(*) plays, coalesce(sum(ms_played),0) ms
             from listens where user_id=%s and completed""",
        (user["id"],),
    )
    return {"top": top, "plays": totals["plays"],
            "hours": round(int(totals["ms"]) / 3_600_000, 2)}
