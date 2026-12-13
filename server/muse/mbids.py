"""MusicBrainz recording ids for the catalog, which every ListenBrainz question about a
song wants (similar recordings: kin.py).

ListenBrainz's metadata lookup takes an artist and a title, hundreds at a time, and
answers with the recording it maps them to. It wants a user token: the house uses the
token of whoever connected ListenBrainz (scrobble.py) — a lookup, read only, nothing
written to their diary. Without one connected, nothing is asked.

The lookup is generous in what it matches, so an answer is only taken when its title and
artist are ours, folded: "Tubthumping (Radio Edit)" is "Tubthumping", "Chumbawamba &
Friends" is Chumbawamba, but "Tubthumping" by a covers band is not.
"""
from __future__ import annotations

import logging
import re
import time

import httpx

from . import brainz, db

log = logging.getLogger("muse.mbids")

# ListenBrainz takes at most 50 a request.
BATCH = 50
# Not asked again for this long, found or not (a song unknown today may be known later).
FRESH_DAYS = 90
NIGHT_BUDGET = 6000
# Batches that may fail one after another before the round stops for the night.
GIVE_UP_IN_A_ROW = 10
TIMEOUT = 40


def token() -> str | None:
    row = db.one("""select listenbrainz_token from users where listenbrainz_token is not null
                     order by id limit 1""")
    return (row or {}).get("listenbrainz_token")


_BRACKETS = re.compile(r"\s*[\(\[][^\)\]]*[\)\]]")
_FEAT = re.compile(r"\s+(feat\.?|ft\.?|featuring|with)\s.*$", re.I)


def _plain(title: str | None) -> str:
    t = _BRACKETS.sub("", title or "")
    t = _FEAT.sub("", t)
    t = re.sub(r"\s+-\s+.*(remaster|version|edit|mix|live).*$", "", t, flags=re.I)
    return re.sub(r"[^\w ]+", " ", brainz.fold(t)).strip()


def same_song(ours_title: str, ours_artists: list[str], title: str | None,
              artist: str | None) -> bool:
    a, b = _plain(ours_title), _plain(title)
    if not a or not b or not (a == b or (min(len(a), len(b)) >= 4 and (a in b or b in a))):
        return False
    theirs = brainz.fold(artist)
    for x in ours_artists or []:
        x = brainz.fold(x)
        if x and theirs and (x == theirs or x in theirs or theirs in x):
            return True
    return False


TRIES = 4


def post_patiently(url: str, body, headers: dict, timeout: float = TIMEOUT):
    """POST, waiting out a "slow down" (429) and trying again after a dropped
    connection or a 5xx — ListenBrainz drops a few in a long night."""
    last: Exception | None = None
    for attempt in range(TRIES):
        try:
            r = httpx.post(url, json=body, headers=headers, timeout=timeout)
        except httpx.TransportError as e:
            last = e
            time.sleep(2 ** attempt)
            continue
        if r.status_code == 429:
            time.sleep(min(30.0, float(r.headers.get("X-RateLimit-Reset-In") or 5) + 1))
            continue
        if r.status_code >= 500:
            last = httpx.HTTPStatusError(f"{r.status_code}", request=r.request, response=r)
            time.sleep(2 ** attempt)
            continue
        r.raise_for_status()
        return r.json()
    raise RuntimeError(f"ListenBrainz did not answer: {last or 'kept saying wait'}")


def _post(tok: str, recordings: list[dict]) -> list[dict]:
    return post_patiently(f"{brainz.LB}/metadata/lookup/", {"recordings": recordings},
                          {"Authorization": f"Token {tok}", "User-Agent": brainz.UA}) or []


def map_tracks(rows: list[dict], tok: str) -> dict:
    """Ask about [rows] (id, title, artists, album); write what was found."""
    found = missed = failed = in_a_row = 0
    for i in range(0, len(rows), BATCH):
        part = rows[i:i + BATCH]
        ask = [{"artist_name": (r["artists"] or [""])[0], "recording_name": r["title"],
                **({"release_name": r["album"]} if r.get("album") else {})} for r in part]
        try:
            answers = _post(tok, ask)
        except Exception as e:  # noqa: BLE001 — this batch tomorrow; the rest now
            failed += 1
            in_a_row += 1
            log.info("mbid lookup: %s", e)
            if in_a_row >= GIVE_UP_IN_A_ROW:
                break
            continue
        in_a_row = 0
        by_index = {a.get("index"): a for a in answers if isinstance(a, dict)}
        with db.pool().connection() as c:
            for n, r in enumerate(part):
                a = by_index.get(n) or {}
                mbid = a.get("recording_mbid")
                ok = bool(mbid) and same_song(r["title"], r["artists"],
                                              a.get("recording_name"),
                                              a.get("artist_credit_name"))
                if ok:
                    c.execute("update tracks set mbid=%s where id=%s and mbid is null",
                              (mbid, r["id"]))
                    found += 1
                else:
                    missed += 1
                c.execute("""insert into mbid_asked(track_id, found) values(%s,%s)
                             on conflict (track_id) do update
                               set found=excluded.found, asked_at=now()""", (r["id"], ok))
    return {"found": found, "unknown": missed, **({"failed": failed} if failed else {})}


def backfill(budget: int = NIGHT_BUDGET) -> dict:
    """The songs without an id not asked lately, the most played and kept first."""
    tok = token()
    if not tok:
        return {"skipped": "nobody has connected ListenBrainz"}
    rows = db.all_(
        """select t.id, t.title, t.artists, t.album from tracks t
            where t.mbid is null and t.state <> 'failed' and t.title <> ''
              and cardinality(t.artists) > 0
              and not exists (select 1 from mbid_asked a where a.track_id = t.id
                                 and a.asked_at > now() - %s * interval '1 day')
            order by (select count(*) from listens l where l.track_id = t.id) desc,
                     (t.state = 'ready') desc, t.id desc
            limit %s""", (FRESH_DAYS, budget))
    if not rows:
        return {"found": 0, "unknown": 0}
    try:
        out = map_tracks(rows, tok)
    except Exception as e:  # noqa: BLE001
        log.info("mbid lookup: %s", e)
        return {"failed": str(e)}
    log.info("mbids: %s", out)
    return out
