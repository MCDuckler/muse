"""Acts that go with acts, from services that hear far more people than this house.

The house's own map of what goes with what — songs on the same lists, played in the same
sitting, what YouTube Music's radio plays next — reaches the songs somebody here has
played or listed, a few percent of the library. Deezer knows, for most acts there are,
a couple of dozen others their listeners also play ("related artists"): no key, no
quota worth the name; ListenBrainz knows, from its listeners' sittings, the acts played
alongside one (by MusicBrainz id: MusicBrainz is asked the act's id first, once a second,
so it is the slower of the two). Asked about once per act every couple of months, the
most played first, overnight and a few (Deezer only) on demand; written down in
artist_kin, both directions read, the services agreeing adding up.

recommend.py reads it as `kin`: the songs here by acts related to a seed's acts.
"""
from __future__ import annotations

import json
import logging
import math
import time

from . import brainz, db, discography

log = logging.getLogger("muse.kin")

SOURCE = "deezer"
LB_SOURCE = "listenbrainz"
SOURCES = (SOURCE, LB_SOURCE)
RELATED_MOST = 25
# How long an answer (or a "never heard of them") holds before the act is asked again.
FRESH_DAYS = 60
# The overnight round: this many acts, a breath between each (Deezer allows ~50
# requests in 5 s; an act is two).
NIGHT_BUDGET = 800
PAUSE_S = 0.25
# ListenBrainz's round is smaller: each act is a MusicBrainz lookup at one a second.
LB_NIGHT_BUDGET = 300
# Read back the other way ("who lists this act as related") for this much.
BACK = 0.5


def key(name: str | None) -> str:
    return (name or "").strip().lower()


def ask_deezer(name: str) -> int | None:
    """Ask Deezer who goes with [name]; write it down. Returns how many, or None when
    Deezer does not know the act by that exact name (a near miss is a different act)."""
    k = key(name)
    if not k:
        return None
    data = discography._get("/search/artist", {"q": discography._quotable(name), "limit": 8},
                            kind="search").get("data") or []
    want = discography.norm(name)
    exact = [a for a in data if discography.norm(a.get("name")) == want]
    pick = max(exact, key=lambda a: a.get("nb_fan") or 0, default=None)
    if not pick:
        _asked(k, found=False)
        return None
    related = discography._get(f"/artist/{pick['id']}/related", {"limit": RELATED_MOST},
                               kind="artist").get("data") or []
    return _write(k, SOURCE, [(a.get("name"), 1.0 / math.sqrt(1 + rank), a.get("id"))
                              for rank, a in enumerate(related)])


def ask_listenbrainz(name: str) -> int | None:
    """Ask ListenBrainz who is played alongside [name] (its MusicBrainz entry by exact
    name first). Returns how many, or None when MusicBrainz does not know the name."""
    k = key(name)
    if not k:
        return None
    found = brainz.artist(name)
    if not found or not found.get("mbid"):
        _asked(k, found=False, source=LB_SOURCE)
        return None
    sims = brainz.similar_artists(found["mbid"], limit=RELATED_MOST)
    top = max((s["score"] for s in sims), default=0) or 1
    # Its scores are counts of shared sittings: the best one 1, the rest by share, with
    # the same gentle fall by rank as Deezer's so neither drowns the other.
    return _write(k, LB_SOURCE, [(s["name"], math.sqrt(s["score"] / top), None)
                                 for s in sims])


def _write(k: str, source: str, named: list[tuple]) -> int:
    rows = []
    for name, score, ref in named:
        other = key(name)
        if other and other != k:
            rows.append((k, other, source, float(score), name,
                         str(ref) if ref is not None else None))
    with db.pool().connection() as c:
        c.execute("delete from artist_kin where artist=%s and source=%s", (k, source))
        if rows:
            c.cursor().executemany(
                """insert into artist_kin(artist, other, source, score, other_name, other_ref)
                   values(%s,%s,%s,%s,%s,%s) on conflict do nothing""", rows)
    _asked(k, found=True, source=source)
    return len(rows)


def _asked(k: str, *, found: bool, source: str = SOURCE) -> None:
    db.run("""insert into kin_asked(artist, source, found) values(%s,%s,%s)
              on conflict (artist, source) do update
                set found=excluded.found, asked_at=now()""", (k, source, found))


def unasked(names: list[str], source: str = SOURCE) -> list[str]:
    """Of [names], those not asked about lately."""
    keys = list({key(n): n for n in names if key(n)}.items())
    if not keys:
        return []
    fresh = {r["artist"] for r in db.all_(
        """select artist from kin_asked where source=%s and artist = any(%s)
              and asked_at > now() - %s * interval '1 day'""",
        (source, [k for k, _ in keys], FRESH_DAYS))}
    return [n for k, n in keys if k not in fresh]


def ask(names: list[str], *, budget: int = 2) -> int:
    """Ask about the acts of [names] not known yet, [budget] at most. Never raises."""
    done = 0
    for n in unasked(names)[:max(0, budget)]:
        try:
            ask_deezer(n)
            done += 1
        except Exception as e:  # noqa: BLE001 — the network is not a reason to fail an answer
            log.info("kin for %s: %s", n, e)
            break
    return done


def backfill(budget: int = NIGHT_BUDGET, pause: float = PAUSE_S, *,
             lb_budget: int = LB_NIGHT_BUDGET) -> dict:
    """Both services' rounds: the acts most played and most kept here that each was not
    asked about lately."""
    out = {SOURCE: _round(SOURCE, ask_deezer, budget, pause)}
    if lb_budget:
        out[LB_SOURCE] = _round(LB_SOURCE, ask_listenbrainz, lb_budget, 0.0)
    log.info("kin backfill: %s", out)
    return out


def _round(source: str, ask_one, budget: int, pause: float) -> dict:
    rows = db.all_(
        """with acts as (
               select lower(trim(a)) as artist, min(a) as name,
                      count(l.id) as plays, count(distinct t.id) as songs
                 from tracks t cross join lateral unnest(t.artists) a
                 left join listens l on l.track_id = t.id
                where t.state <> 'failed' and trim(a) <> ''
                group by 1
           )
           select name from acts
            where not exists (select 1 from kin_asked k
                               where k.artist = acts.artist and k.source = %s
                                 and k.asked_at > now() - %s * interval '1 day')
            order by plays desc, songs desc, artist
            limit %s""", (source, FRESH_DAYS, budget))
    found = missed = failed = 0
    for r in rows:
        try:
            n = ask_one(r["name"])
        except Exception as e:  # noqa: BLE001
            failed += 1
            log.info("kin (%s) for %s: %s", source, r["name"], e)
            if failed >= 10:
                break  # the service is down or saying no: tomorrow
            continue
        if n is None:
            missed += 1
        else:
            found += 1
        if pause:
            time.sleep(pause)
    return {"asked": found + missed, "found": found, "unknown": missed, "failed": failed}


def related(names: dict[str, float]) -> dict[str, tuple[float, str]]:
    """The acts that go with [names] (act → weight): related act (lower-cased) → (weight,
    the act of [names] it came from most). The acts of [names] themselves are left out."""
    keys = {key(n): (w, n) for n, w in names.items() if key(n)}
    if not keys:
        return {}
    out: dict[str, tuple[float, str]] = {}
    rows = db.all_(
        """select artist as seed, other, sum(score) as score from artist_kin
            where artist = any(%s) group by 1, 2
           union all
           select other as seed, artist as other, sum(score) * %s from artist_kin
            where other = any(%s) group by 1, 2""",
        (list(keys), BACK, list(keys)))
    for r in rows:
        if r["other"] in keys:
            continue
        w, name = keys[r["seed"]]
        v = float(r["score"]) * w
        have = out.get(r["other"])
        if have is None:
            out[r["other"]] = (v, name)
        else:
            out[r["other"]] = (have[0] + v, name if v > have[0] else have[1])
    return out


# ------------------------------------------------------------------ songs
# ListenBrainz's similar recordings: what its listeners play in the same sitting as a
# song, by MusicBrainz recording id (mbids.py gives the catalog its ids). Many songs a
# request; no key.
SIMILAR_RECORDINGS_ALGO = ("session_based_days_9000_session_300_contribution_5_threshold_15"
                           "_limit_50_skip_30")
SONG_BATCH = 25
SONG_MOST = 30
SONG_FRESH_DAYS = 60
SONG_NIGHT_BUDGET = 3000


def _similar_recordings(mbids: list[str]) -> list[dict]:
    from .mbids import post_patiently
    body = post_patiently(f"{brainz.LABS}/similar-recordings/json",
                          [{"recording_mbids": mbids, "algorithm": SIMILAR_RECORDINGS_ALGO}],
                          {"User-Agent": brainz.UA}, timeout=60)
    return body if isinstance(body, list) else []


def ask_songs(rows: list[dict]) -> int:
    """Ask about [rows] (id, mbid); write down what goes with each. Returns how many
    songs ListenBrainz knew."""
    from .elsewhere import _find
    by_mbid = {r["mbid"]: r["id"] for r in rows if r.get("mbid")}
    if not by_mbid:
        return 0
    got: dict[int, list[dict]] = {}
    for a in _similar_recordings(list(by_mbid)):
        seed = by_mbid.get(a.get("reference_mbid"))
        if seed is not None and a.get("recording_mbid"):
            got.setdefault(seed, []).append(a)
    other_mbids = list({a["recording_mbid"] for v in got.values() for a in v})
    here = {r["mbid"]: r["id"] for r in db.all_(
        "select mbid, id from tracks where mbid = any(%s) and state <> 'failed'",
        (other_mbids,))} if other_mbids else {}
    with db.pool().connection() as c:
        for seed in by_mbid.values():
            found = got.get(seed) or []
            found.sort(key=lambda a: -(a.get("score") or 0))
            found = found[:SONG_MOST]
            top = max((a.get("score") or 0 for a in found), default=0) or 1
            c.execute("delete from song_kin where seed=%s", (seed,))
            for a in found:
                tid = here.get(a["recording_mbid"]) or _find(
                    a.get("recording_name"), [a.get("artist_credit_name")])
                if tid == seed:
                    continue
                c.execute(
                    """insert into song_kin(seed, mbid, track_id, score, meta, name_key)
                       values(%s,%s,%s,%s,%s,%s) on conflict do nothing""",
                    (seed, a["recording_mbid"], tid,
                     math.sqrt((a.get("score") or 0) / top),
                     json.dumps({"title": a.get("recording_name"),
                                 "artist": a.get("artist_credit_name"),
                                 "album": a.get("release_name")}),
                     name_key(a.get("artist_credit_name"), a.get("recording_name"))))
            c.execute("""insert into song_kin_asked(track_id, found) values(%s,%s)
                         on conflict (track_id) do update
                           set found=excluded.found, asked_at=now()""", (seed, bool(found)))
    return len(got)


def songs_unasked(track_ids) -> list[dict]:
    return db.all_(
        """select t.id, t.mbid from tracks t
            where t.id = any(%s) and t.mbid is not null
              and not exists (select 1 from song_kin_asked a where a.track_id = t.id
                                 and a.asked_at > now() - %s * interval '1 day')""",
        (list(track_ids), SONG_FRESH_DAYS))


def ask_songs_for(track_ids, *, most: int = SONG_BATCH) -> int:
    """On demand: the seeds with an id not asked lately, one request. Never raises."""
    rows = songs_unasked(track_ids)[:most]
    if not rows:
        return 0
    try:
        return ask_songs(rows)
    except Exception as e:  # noqa: BLE001
        log.info("similar recordings: %s", e)
        return 0


def songs_backfill(budget: int = SONG_NIGHT_BUDGET, pause: float = 0.5) -> dict:
    """The songs with an id not asked lately, the most played first; and the songs
    written down before they were here, matched again now that they may be."""
    rows = db.all_(
        """select t.id, t.mbid from tracks t
            where t.mbid is not null and t.state <> 'failed'
              and not exists (select 1 from song_kin_asked a where a.track_id = t.id
                                 and a.asked_at > now() - %s * interval '1 day')
            order by (select count(*) from listens l where l.track_id = t.id) desc, t.id desc
            limit %s""", (SONG_FRESH_DAYS, budget))
    known = failed = in_a_row = 0
    for i in range(0, len(rows), SONG_BATCH):
        try:
            known += ask_songs(rows[i:i + SONG_BATCH])
            in_a_row = 0
        except Exception as e:  # noqa: BLE001
            failed += 1
            in_a_row += 1
            log.info("similar recordings: %s", e)
            if in_a_row >= 10:
                break
        if pause:
            time.sleep(pause)
    db.run("""update song_kin k set track_id = t.id from tracks t
               where k.track_id is null and t.mbid = k.mbid and t.state <> 'failed'""")
    out = {"asked": len(rows), "known": known, "failed": failed}
    log.info("song kin: %s", out)
    return out


def song_neighbours(seeds: dict[int, float]) -> list[tuple[int, int, float]]:
    """(seed, song here, weight) for the songs that go with [seeds]; read the other way
    too, for less."""
    if not seeds:
        return []
    rows = db.all_(
        """select seed, track_id as cand, score from song_kin
            where seed = any(%s) and track_id is not null
           union all
           select track_id as seed, seed as cand, score * %s from song_kin
            where track_id = any(%s)""", (list(seeds), BACK, list(seeds)))
    return [(r["seed"], r["cand"], float(r["score"]) * seeds[r["seed"]]) for r in rows
            if r["cand"] != r["seed"]]


# ------------------------------------------------------------------ not here yet
# What goes with a song is often not in the house: a similar song nobody fetched, an
# act related to one somebody plays that nobody has anything by. Those are offered as
# new — found on YouTube Music overnight (one search a name, kept in yt_names), fetched
# when somebody plays one. An answer never searches while it is waited for.
NEW_NIGHT_BUDGET = 1500
NEW_PAUSE_S = 0.5
NEW_ACTS_PER_PERSON = 40     # related acts, per person a night (nothing here first)
NEW_ACT_SONGS = 5            # their best known songs offered
TOP_FRESH_S = 30 * 86400     # an act's best known songs, asked again after this
TOP_KEY = "kin:top:{}"


def name_key(artist: str | None, title: str | None) -> str | None:
    from .mbids import _plain
    a, t = brainz.fold(artist), _plain(title)
    return f"{a}|{t}" if a and t else None


def found_names(keys) -> dict[str, dict]:
    """The songs of [keys] found on YouTube Music: key → meta with video_id."""
    keys = [k for k in set(keys) if k]
    if not keys:
        return {}
    return {r["key"]: {**r["meta"], "video_id": r["video_id"]} for r in db.all_(
        "select key, video_id, meta from yt_names where key = any(%s) and video_id is not null",
        (keys,))}


def find_name(title: str, artist: str) -> dict | None:
    """Look for one song on YouTube Music; write down what was found, or that nothing
    was. A near miss is nothing: the wrong song offered is worse than none."""
    from . import ytm
    from .mbids import same_song
    k = name_key(artist, title)
    if not k:
        return None
    hits = ytm.search_songs(f"{title} {artist}", limit=5)
    best = next((h for h in hits if h.get("video_id") and same_song(
        title, [artist], h.get("title"), ", ".join(h.get("artists") or []))), None)
    meta = {}
    if best:
        meta = {"title": best.get("title"), "artists": best.get("artists") or [artist],
                "album": best.get("album"), "duration_ms": best.get("duration_ms"),
                "thumbnails": ((best.get("raw") or {}).get("thumbnails") or [])[:3]}
    db.run("""insert into yt_names(key, video_id, meta) values(%s,%s,%s)
              on conflict (key) do update
                set video_id=excluded.video_id, meta=excluded.meta, asked_at=now()""",
           (k, best.get("video_id") if best else None, json.dumps(meta)))
    return {**meta, "video_id": best["video_id"]} if best else None


def _wanted_songs(budget: int) -> list[tuple[str, str]]:
    """Similar songs not here, never looked for, the ones going with the most played
    songs first."""
    while True:      # rows written before there was a name_key: named now
        todo = db.all_("""select seed, mbid, meta from song_kin
                           where name_key is null and track_id is null limit 5000""")
        if not todo:
            break
        with db.pool().connection() as c:
            c.cursor().executemany(
                "update song_kin set name_key=%s where seed=%s and mbid=%s",
                [(name_key((r["meta"] or {}).get("artist"), (r["meta"] or {}).get("title"))
                  or "-", r["seed"], r["mbid"]) for r in todo])
    rows = db.all_(
        """select k.name_key, max(k.meta->>'title') as title, max(k.meta->>'artist') as artist,
                  max(k.score * (1 + coalesce(p.plays, 0))) as pri
             from song_kin k
             left join (select track_id, count(*) as plays from listens group by 1) p
                    on p.track_id = k.seed
            where k.track_id is null and k.name_key is not null
              and not exists (select 1 from yt_names y where y.key = k.name_key)
            group by 1 order by pri desc limit %s""", (budget,))
    return [(r["title"], r["artist"]) for r in rows if r["title"] and r["artist"]]


def _wanted_acts(per_person: int) -> list[dict]:
    """For each person, the acts related to the ones they play most whose best known
    songs were not looked at lately — those with nothing here first, then those with
    something (their best known songs are often not what was fetched): their Deezer id
    and name."""
    from . import recommend
    acts: dict[str, dict] = {}
    for u in db.all_("select id from users order by id"):
        tas = recommend.taste(u["id"])
        top = dict(sorted(tas.artist.items(), key=lambda kv: -kv[1])[:40])
        if not top:
            continue
        near = related({a: max(w, 0.1) for a, w in top.items()})
        here = {r["a"] for r in db.all_(
            """select distinct lower(trim(a)) as a from tracks t, unnest(t.artists) a
                where lower(trim(a)) = any(%s) and t.state <> 'failed'""", (list(near),))}
        fresh = {r["key"][len(TOP_KEY.format("")):] for r in db.all_(
            """select key from remote_cache where key = any(%s)
                  and fetched_at > now() - %s * interval '1 second'""",
            ([TOP_KEY.format(a) for a in near], TOP_FRESH_S))}
        n = 0
        ordered = sorted(near.items(), key=lambda kv: (kv[0] in here, -kv[1][0]))
        for act, _ in ordered:
            if act in acts or act in fresh:
                continue
            acts[act] = {"act": act}
            n += 1
            if n >= per_person:
                break
    if not acts:
        return []
    for r in db.all_("""select other, max(other_ref) as ref, max(other_name) as name
                          from artist_kin where other = any(%s)
                         group by 1""", (list(acts), )):
        acts[r["other"]].update(ref=r["ref"], name=r["name"])
    for a in acts.values():
        if not a.get("ref") and a.get("name"):
            # Written down before the service's id was kept: the act by its exact name.
            try:
                a["ref"] = deezer_id(a["name"])
            except Exception as e:  # noqa: BLE001
                log.info("deezer id of %s: %s", a["name"], e)
    return [a for a in acts.values() if a.get("ref")]


def deezer_id(name: str) -> str | None:
    """Deezer's id for an act by exactly this name (the search is cached)."""
    data = discography._get("/search/artist", {"q": discography._quotable(name), "limit": 8},
                            kind="search").get("data") or []
    want = discography.norm(name)
    exact = [a for a in data if discography.norm(a.get("name")) == want]
    pick = max(exact, key=lambda a: a.get("nb_fan") or 0, default=None)
    return str(pick["id"]) if pick else None


def prepare_new(budget: int = NEW_NIGHT_BUDGET, pause: float = NEW_PAUSE_S) -> dict:
    """The overnight round: related acts' best known songs written down, then songs not
    here looked for on YouTube Music, as many as [budget] searches."""
    wanted: list[tuple[str, str]] = []
    acts = 0
    for a in _wanted_acts(NEW_ACTS_PER_PERSON):
        try:
            top = discography.artist_top(a["ref"], limit=NEW_ACT_SONGS)
        except Exception as e:  # noqa: BLE001
            log.info("top of %s: %s", a.get("name"), e)
            continue
        songs = [{"title": t["title"], "artist": (t.get("artists") or [a["name"]])[0]}
                 for t in top if t.get("title")]
        brainz._store(TOP_KEY.format(a["act"]), songs)
        wanted += [(s["title"], s["artist"]) for s in songs]
        acts += 1
    known = {r["key"] for r in db.all_("select key from yt_names where key = any(%s)",
                                       ([name_key(ar, t) for t, ar in wanted],))}
    from .elsewhere import _find
    # Not looked for when already found, or already here (the kin signal has those).
    wanted = [(t, ar) for t, ar in wanted if name_key(ar, t) not in known and not _find(t, [ar])]
    wanted += _wanted_songs(max(0, budget - len(wanted)))
    found = missed = failed = 0
    for title, artist in wanted[:budget]:
        try:
            if find_name(title, artist):
                found += 1
            else:
                missed += 1
        except Exception as e:  # noqa: BLE001
            failed += 1
            log.info("youtube music for %s — %s: %s", artist, title, e)
            if failed >= 10:
                break
        if pause:
            time.sleep(pause)
    # What was looked for and is in the catalog now is that song.
    db.run("""update song_kin k set track_id = t.id
                from yt_names y join track_sources s on s.provider = 'ytmusic'
                                                    and s.provider_id = y.video_id
                join tracks t on t.id = s.track_id and t.state <> 'failed'
               where k.track_id is null and y.key = k.name_key""")
    out = {"acts": acts, "found": found, "not_found": missed, "failed": failed}
    log.info("kin new: %s", out)
    return out


def new_alike(seeds: dict[int, float]) -> list[tuple[int, dict, float]]:
    """(seed, meta with video_id, weight): similar songs not here, found on YouTube Music."""
    if not seeds:
        return []
    rows = db.all_("""select seed, name_key, score from song_kin
                       where seed = any(%s) and track_id is null and name_key is not null""",
                   (list(seeds),))
    found = found_names(r["name_key"] for r in rows)
    return [(r["seed"], found[r["name_key"]], float(r["score"]) * seeds[r["seed"]])
            for r in rows if r["name_key"] in found]


def new_kin(near: dict[str, tuple[float, str]], most: int = 20) -> list[tuple[str, dict, float]]:
    """(act it came from, meta, weight): the best known songs of related acts with
    nothing here, as written down overnight."""
    best = sorted(near.items(), key=lambda kv: -kv[1][0])[:most]
    if not best:
        return []
    tops = {r["key"][len(TOP_KEY.format("")):]: r["body"] for r in db.all_(
        "select key, body from remote_cache where key = any(%s)",
        ([TOP_KEY.format(a) for a, _ in best],))}
    pairs = []
    for act, (w, source_act) in best:
        for rank, s in enumerate(tops.get(act) or []):
            pairs.append((name_key(s.get("artist"), s.get("title")), source_act,
                          w / math.sqrt(1 + rank)))
    found = found_names(k for k, _, _ in pairs)
    return [(src, found[k], w) for k, src, w in pairs if k in found]
