"""Spotify playlists inside muse.

They are mirrored, not owned: listed alongside your own playlists with a tag, playable,
and deliberately not editable — editing a copy of someone else's list is a lie about
where it lives. Cloning makes a real muse playlist you can do anything to.

A song that cannot be translated is recorded rather than dropped. A mirrored playlist
that quietly comes back three tracks shorter is worse than one that says which three.
"""
from __future__ import annotations

import html
import logging
import secrets

from fastapi import APIRouter, Body, Depends, HTTPException
from fastapi.responses import HTMLResponse

from . import catalog, db, jobs, match, outbox, playlist_covers, services, spotify, sync, ytm
from .deps import cfg, current_user

log = logging.getLogger("muse.spotify")
router = APIRouter(prefix="/spotify")

# Above this many songs, a mirror records the list and leaves the audio until it is
# wanted. Chosen so an album or a normal playlist still arrives whole, and a liked-songs
# library does not fill the disk on the way past.
BIG_MIRROR = 400


def _fail(e: Exception) -> HTTPException:
    if isinstance(e, spotify.NotConfigured):
        return HTTPException(501, str(e))
    if isinstance(e, spotify.NotLinked):
        return HTTPException(409, str(e))
    if isinstance(e, spotify.NotAllowed):
        # Not a gateway failure: Spotify answered, and the answer was no.
        return HTTPException(403, str(e))
    return HTTPException(502, str(e))


@router.get("/account")
def linked_account(user: dict = Depends(current_user)):
    configured = True
    reason = None
    try:
        spotify._app(cfg())
    except spotify.NotConfigured as e:
        configured, reason = False, str(e)
    return {
        "configured": configured,
        "reason": reason,
        "account": spotify.account(user["id"]),
    }


@router.get("/authorize")
def authorize(write: bool = False, user: dict = Depends(current_user)):
    """`write`: to have hearts, follows and playlists changed there as well; that is on
    once the person comes back having allowed it."""
    try:
        return {"url": spotify.authorize_url(cfg(), user["id"], write)}
    except Exception as e:
        raise _fail(e)


@router.get("/callback", include_in_schema=False)
def callback(code: str | None = None, state: str | None = None,
             error: str | None = None):
    """Spotify sends the person's browser here, so it answers in HTML — this is the
    one endpoint a human looks at directly.

    Everything put into the page is escaped. `error` is whatever the query string says,
    and this page is served from the same origin as the web app, which keeps its sign-in
    token in that origin's storage: a link carrying a script in `error` would have run
    it there, and the script could have read the token.
    """
    def page(title: str, body: str, ok: bool = True) -> HTMLResponse:
        title, body = html.escape(title), html.escape(body)
        colour = "#1f7a4d" if ok else "#b3261e"
        return HTMLResponse(f"""<!doctype html><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>{title}</title>
<style>
 body{{background:#171310;color:#f2ece4;font:16px/1.6 system-ui,sans-serif;
       display:grid;place-items:center;height:100vh;margin:0;text-align:center}}
 .card{{max-width:34ch;padding:28px}} h1{{font-size:22px;margin:0 0 8px;color:{colour}}}
 p{{color:#b6a99b;margin:0}}
</style>
<div class=card><h1>{title}</h1><p>{body}</p></div>""", status_code=200 if ok else 400)

    if error:
        return page("Not connected", f"Spotify said: {error}. You can close this tab.",
                    ok=False)
    if not code or not state:
        return page("Not connected", "That link was incomplete.", ok=False)
    try:
        user_id, write = spotify.consume_state(state)
        info = spotify.exchange_code(cfg(), user_id, code)
        if write and spotify.can_write(user_id):
            outbox.turn(user_id, True)
    except Exception as e:
        return page("Not connected", str(e), ok=False)
    return page("Spotify connected",
                f"Linked as {info['display_name']}. You can close this tab and go back "
                f"to muse.")


@router.delete("/account")
def unlink(lists: str = "remove", user: dict = Depends(current_user)):
    """`lists=keep` leaves its playlists here as ordinary ones, with no way back to where
    they came from; otherwise they go with the account."""
    if lists not in ("keep", "remove"):
        raise HTTPException(400, "lists: keep or remove")
    spotify.unlink(user["id"])
    services.forget(user["id"])
    db.run("""update playlists set kind='local', remote_id=null, sync_mode='off',
                     source_name=null, last_error=null, born_here=false
               where owner_id=%s and kind='spotify' and (born_here or %s)""",
           (user["id"], lists == "keep"))
    if lists == "remove":
        db.run("delete from playlists where owner_id=%s and kind='spotify'", (user["id"],))
    return {"unlinked": True, "lists": lists}


@router.get("/playlists")
def remote_playlists(user: dict = Depends(current_user)):
    """Everything on the Spotify side, marked with whether it is already mirrored.

    An account can hold hundreds of these — this one has 460 — so the app lists them
    and you choose. Mirroring is not free: every song costs a YouTube Music lookup.
    """
    try:
        remote = spotify.playlists(cfg(), user["id"])
    except Exception as e:
        raise _fail(e)

    mirrored = {
        r["remote_id"]: r for r in db.all_(
            """select p.remote_id, p.id as playlist_id, p.last_synced_at,
                      count(distinct i.track_id) as tracks,
                      count(distinct u.pos) as unmatched
                 from playlists p
                 left join playlist_items i on i.playlist_id=p.id
                 left join playlist_unmatched u on u.playlist_id=p.id
                where p.owner_id=%s and p.kind='spotify'
                group by p.id""",
            (user["id"],),
        )
    }
    return {"items": [{**p, "mirror": mirrored.get(p["remote_id"])} for p in remote],
            "mirrored": len(mirrored)}


@router.post("/sync")
def sync_playlists(body: dict = Body(default={}), user: dict = Depends(current_user)):
    """Mirror chosen playlists, or refresh the ones already mirrored.

    Deliberately never "all of them": an account with hundreds of playlists would mean
    thousands of lookups, and almost none of it wanted.
    """
    wanted = body.get("remote_ids") or ([body["remote_id"]] if body.get("remote_id")
                                        else None)
    if wanted:
        # Naming what you want needs nothing from Spotify: queue it and let the worker
        # do the asking. Listing first meant a rate-limited account could not even
        # start the import that would have waited the limit out.
        return {"queued": [{"name": body.get("name") or r, "remote_id": r}
                           for r in wanted],
                "playlists": [{"name": body.get("name") or r, "remote_id": r}
                              for r in _queue_mirrors(user, wanted,
                                                      force=bool(body.get("force")))]}

    try:
        remote = spotify.playlists(cfg(), user["id"])
    except Exception as e:
        raise _fail(e)

    # Nothing named: refresh what is already mirrored, and nothing else. An account
    # with hundreds of playlists would otherwise mean thousands of lookups.
    already = {r["remote_id"] for r in db.all_(
        "select remote_id from playlists where owner_id=%s and kind='spotify'",
        (user["id"],))}
    remote = [p for p in remote if p["remote_id"] in already]

    queued = []
    for p in remote:
        # Mirroring is not something to do inside a request. A playlist of twelve
        # thousand songs is twelve thousand lookups; the caller would sit there for an
        # hour and get a timeout for it. The worker does it and the app watches.
        jobs.enqueue("mirror",
                     {"user_id": user["id"], "remote_id": p["remote_id"],
                      "name": p["name"], "owner": p.get("owner"),
                      "count": p.get("count")},
                     priority=jobs.PRIORITY_NORMAL)
        queued.append({"name": p["name"], "remote_id": p["remote_id"],
                       "count": p.get("count")})
    return {"queued": queued, "playlists": queued}


# How much of a very large library to take in one go. Bounded so a run always finishes,
# and so being cut off costs a page-run rather than an hour.
PAGES_PER_RUN = 20                                   # 1,000 songs
RATE_LIMIT_WAIT = 900                                # a quarter of an hour, then resume


def _queue_mirrors(user: dict, remote_ids: list[str], names: dict | None = None,
                   force: bool = False) -> list[str]:
    for remote_id in remote_ids:
        jobs.enqueue("mirror", {"user_id": user["id"], "remote_id": remote_id,
                                "name": (names or {}).get(remote_id),
                                **({"force": True} if force else {})},
                     priority=jobs.PRIORITY_NORMAL)
    return list(remote_ids)


def run_mirror_job(payload: dict) -> dict:
    """A `mirror` job, and what to do when the answer is no: a sign-in that has ended or a
    list that may not be read says so on the list, and is not asked for twice more."""
    try:
        return _run_mirror(payload)
    except (spotify.NotLinked, spotify.NotAllowed, spotify.NotConfigured) as e:
        db.run("""update playlists set last_error=%s
                   where owner_id=%s and kind='spotify' and remote_id=%s""",
               (str(e), int(payload["user_id"]), payload["remote_id"]))
        # Not tried at every check either, until the list changes again.
        if payload.get("snapshot") and isinstance(e, spotify.NotAllowed):
            services.read_done(int(payload["user_id"]), payload["remote_id"],
                               payload["snapshot"])
        return {"refused": str(e)}


def _run_mirror(payload: dict) -> dict:
    """What the worker runs for a `mirror` job.

    Liked Songs can be twelve thousand tracks, which Spotify will not serve in one
    sitting: it rate-limits partway through. So that one is taken in runs, each picking
    up where the last stopped, and each keeping what it got.
    """
    user_id = int(payload["user_id"])
    remote_id = payload["remote_id"]
    if remote_id != spotify.LIKED:
        try:
            out = _mirror(user_id, {
                "remote_id": remote_id,
                "image": payload.get("image"),
                # A playlist row cannot have no name, and a queued mirror does not
                # always carry one — a request that only had the id would fail on the
                # insert, three times, and be written off as broken.
                "name": (payload.get("name") or "").strip() or remote_id,
                "owner": payload.get("owner"),
                "count": payload.get("count")})
            if payload.get("snapshot"):
                services.read_done(user_id, remote_id, payload["snapshot"])
            return out
        except spotify.SpotifyBusy:
            jobs.enqueue("mirror", payload, priority=jobs.PRIORITY_BULK,
                         delay_seconds=RATE_LIMIT_WAIT)
            log.info("spotify busy on %s; trying again in %s minutes",
                     remote_id, RATE_LIMIT_WAIT // 60)
            return {"waiting": "spotify is rate-limiting; will resume"}

    offset = int(payload.get("offset") or 0)
    try:
        items, next_offset = spotify.saved_tracks(cfg(), user_id, offset=offset,
                                                  pages=PAGES_PER_RUN)
    except spotify.SpotifyBusy:
        # Being told to slow down is not this job failing. Ask again later, from where
        # we got to, and do not spend an attempt on it.
        jobs.enqueue("mirror", {**payload, "offset": offset},
                     priority=jobs.PRIORITY_BULK, delay_seconds=RATE_LIMIT_WAIT)
        log.info("spotify busy at offset %s; trying again in %s minutes",
                 offset, RATE_LIMIT_WAIT // 60)
        return {"waiting": "spotify is rate-limiting; will resume", "from": offset}
    playlist_id = _liked_playlist(user_id)
    if offset == 0 or not payload.get("run"):
        # (one carrying on from before runs had names has not seen the start of the list:
        # no total, and so nothing is taken off by it)
        total, head = _liked_head(user_id) if offset == 0 else (None, None)
        payload = {**payload, "run": secrets.token_hex(8), "total": total, "head": head}
    added = _take_run(playlist_id, payload["run"], offset, items,
                      batch_id=f"spotify:{spotify.LIKED}",
                      batch_label="Spotify · Liked Songs")

    out = {"playlist_id": playlist_id, "from": offset, "added": added,
           "resumes_at": next_offset}
    if next_offset:
        jobs.enqueue("mirror", {**payload, "offset": next_offset},
                     priority=jobs.PRIORITY_BULK)
        return out
    return {**out, **_finish_liked(user_id, playlist_id, payload)}


def _liked_head(user_id: int) -> tuple[int | None, str | None]:
    try:
        return spotify.liked_head(cfg(), user_id)
    except Exception as e:  # noqa: BLE001 — not known, and then nothing is taken off
        log.info("could not count the liked songs of %s: %s", user_id, e)
        return None, None


def on_top(playlist_id: int, track_ids: list[int]) -> None:
    """Songs put above the ones already on the list."""
    new = list(dict.fromkeys(track_ids))
    rest = db.all_("""select track_id from playlist_items where playlist_id=%s
                         and not (track_id = any(%s)) order by pos""", (playlist_id, new))
    with db.pool().connection() as c:
        c.execute("delete from playlist_items where playlist_id=%s and track_id = any(%s)",
                  (playlist_id, new))
        # (by way of the negatives: two rows may not share a place even for a moment)
        c.execute("update playlist_items set pos=-pos-1 where playlist_id=%s", (playlist_id,))
        c.execute("""update playlist_items i set pos=r.n + %s
                       from (select pos, row_number() over (order by pos desc) - 1 as n
                               from playlist_items where playlist_id=%s) r
                      where i.playlist_id=%s and i.pos=r.pos""",
                  (len(new), playlist_id, playlist_id))
        for n, t in enumerate(new):
            c.execute("insert into playlist_items(playlist_id,pos,track_id) values(%s,%s,%s)",
                      (playlist_id, n, t))
        c.execute("update playlist_unmatched set pos=-pos-1 where playlist_id=%s", (playlist_id,))
        c.execute("update playlist_unmatched set pos=-pos-1+%s where playlist_id=%s",
                  (len(new), playlist_id))


def liked_on_top(playlist_id: int, items: list[dict]) -> None:
    """New likes, newest first, put above the ones already here."""
    new: list[tuple[int, object]] = []
    lost: list[dict] = []
    for n, item in enumerate(items):
        try:
            outcome = sync.resolve_item("spotify", item, download=False)
        except Exception as e:  # noqa: BLE001 — the weekly reading of it all says what is missing
            log.warning("liked item failed: %s", e)
            outcome = {"track_id": None, "confidence": 0.0, "method": f"error: {e}"}
        if outcome.get("track_id"):
            new.append((outcome["track_id"], item.get("added_at")))
        else:
            lost.append({"pos": n, "remote_id": item.get("remote_id"),
                         "title": item.get("title"), "artists": item.get("artists") or [],
                         "reason": _reason(outcome)})
    on = {t for t, _ in new}
    rest = [(r["track_id"], r["added_at"]) for r in db.all_(
        """select track_id, added_at from playlist_items where playlist_id=%s order by pos""",
        (playlist_id,)) if r["track_id"] not in on]
    missing = db.all_("""select pos + %s as pos, remote_id, title, artists, reason
                           from playlist_unmatched where playlist_id=%s""",
                      (len(items), playlist_id))
    kept = db.one("select last_error from playlists where id=%s", (playlist_id,))
    once = list(dict(reversed(new)).items())[::-1]
    _write_list(playlist_id, once + rest, lost + missing, (kept or {}).get("last_error"))


LOOKING = "Looking for this song…"
# A list opened is read while somebody waits, up to this many songs of it.
OPEN_MOST = 500


def open_list(user_id: int, row: dict) -> int:
    """A list on Spotify made one of this library's, with somebody waiting to see it: every
    song is named straight away, those matched before are playable, and the rest are looked
    for by the job queued behind it."""
    have = db.one("""select id from playlists where owner_id=%s and kind='spotify'
                        and remote_id=%s""", (user_id, row["remote_id"]))
    if have:
        return have["id"]
    remote_id = row["remote_id"]
    items = [] if (row.get("count") or 0) > OPEN_MOST \
        else spotify.playlist_items(cfg(), user_id, remote_id)
    known = {r["remote_id"]: r["track_id"] for r in db.all_(
        """select remote_id, track_id from matches
            where remote_kind='spotify' and remote_id = any(%s)
              and track_id is not null""", ([i["remote_id"] for i in items],))}
    playlist_id = db.one(
        """insert into playlists(owner_id, name, kind, remote_id, sync_mode, source_name,
                                 download_mode)
           values(%s,%s,'spotify',%s,'pull',%s,'on_play') returning id""",
        (user_id, row["name"], remote_id, row.get("owner")))["id"]
    playlist_covers.take(playlist_id, row.get("image"))
    _write_list(playlist_id,
                [(known[i["remote_id"]], i.get("added_at")) for i in items
                 if i["remote_id"] in known],
                [{"pos": n, "remote_id": i["remote_id"], "title": i["title"],
                  "artists": i["artists"], "reason": LOOKING}
                 for n, i in enumerate(items) if i["remote_id"] not in known])
    jobs.enqueue("mirror", {"user_id": user_id, "remote_id": remote_id, "name": row["name"],
                            "owner": row.get("owner"), "image": row.get("image"),
                            "snapshot": row.get("snapshot")}, priority=jobs.PRIORITY_NOW)
    return playlist_id


def _liked_playlist(user_id: int) -> int:
    row = db.one("""select id from playlists
                     where owner_id=%s and kind='spotify' and remote_id=%s""",
                 (user_id, spotify.LIKED))
    if row:
        return row["id"]
    return db.one(
        """insert into playlists(owner_id, name, kind, remote_id, sync_mode,
                                 source_name, download_mode)
           values(%s,'Liked Songs','spotify',%s,'pull','you','on_play') returning id""",
        (user_id, spotify.LIKED),
    )["id"]


def _take_run(playlist_id: int, run: str, start: int, items: list[dict],
              batch_id: str, batch_label: str) -> int:
    """Write down a run of liked songs, and put the ones not on the list yet at its end.

    What the run saw is kept (mirror_seen) until the last run is in: only then is it
    known what the whole list is, and _finish_liked puts it in Spotify's order. Until
    then a song already here stays where it is. It used to be added again, so every
    reading of the list made it a list longer.

    Whatever arrives is kept: an import that is cut off has still imported something.
    """
    have = {r["track_id"] for r in db.all_(
        "select track_id from playlist_items where playlist_id=%s", (playlist_id,))}
    at = (db.one("select coalesce(max(pos), -1) p from playlist_items where playlist_id=%s",
                 (playlist_id,))["p"]) + 1
    added = 0
    for n, item in enumerate(items):
        try:
            outcome = sync.resolve_item("spotify", item, priority=jobs.PRIORITY_BULK,
                                        batch_id=batch_id, batch_label=batch_label,
                                        download=False)
        except Exception as e:
            log.warning("liked item failed: %s", e)
            outcome = {"track_id": None, "confidence": 0.0, "method": f"error: {e}"}
        track_id = outcome.get("track_id")
        db.run("""insert into mirror_seen(playlist_id, run, n, remote_id, track_id, title,
                                          artists, added_at, reason)
                  values(%s,%s,%s,%s,%s,%s,%s,%s,%s)
                  on conflict (playlist_id, run, n) do update
                  set remote_id=excluded.remote_id, track_id=excluded.track_id,
                      title=excluded.title, artists=excluded.artists,
                      added_at=excluded.added_at, reason=excluded.reason""",
               (playlist_id, run, start + n, item.get("remote_id"), track_id,
                item.get("title"), item.get("artists") or [], item.get("added_at"),
                None if track_id else _reason(outcome)))
        if not track_id or track_id in have:
            continue
        db.run("""insert into playlist_items(playlist_id,pos,track_id,added_at)
                  values(%s,%s,%s,coalesce(%s::timestamptz, now()))""",
               (playlist_id, at + added, track_id, item.get("added_at")))
        have.add(track_id)
        added += 1
    return added


# More than this many songs gone at once, and more than this share of the list, is not
# somebody tidying up: it is a reading that went wrong, until a person says otherwise.
MANY_GONE = 20
SHARE_GONE = 0.05


def _finish_liked(user_id: int, playlist_id: int, payload: dict) -> dict:
    """The whole of Liked Songs has been read: make the list here be it."""
    run = payload["run"]
    seen = db.all_("""select n, remote_id, track_id, title, artists, added_at, reason
                        from mirror_seen where playlist_id=%s and run=%s order by n""",
                   (playlist_id, run))
    before, head = (_liked_head(user_id) if payload.get("total") is not None
                    else (None, None))
    # The count moved while it was being read: a page may have slid past unread. What was
    # seen is right; what was not seen proves nothing.
    whole = (before is not None and before == payload.get("total")
             and head == payload.get("head"))

    keep: list[tuple[int, object]] = []
    on: set[int] = set()
    # Likes taken back here that Spotify had not heard of yet when this was read.
    since = db.one("select min(seen_at) s from mirror_seen where playlist_id=%s and run=%s",
                   (playlist_id, run))["s"]
    going = outbox.going(user_id, since)
    for r in seen:
        if r["track_id"] and r["track_id"] not in on and r["track_id"] not in going:
            on.add(r["track_id"])
            keep.append((r["track_id"], r["added_at"]))
    old: dict[int, object] = {}
    for r in db.all_("""select track_id, added_at from playlist_items
                         where playlist_id=%s order by pos""", (playlist_id,)):
        old.setdefault(r["track_id"], r["added_at"])
    gone = [t for t in old if t not in on]
    held = len(gone) > max(MANY_GONE, SHARE_GONE * len(old)) and not payload.get("force")
    error = None
    stay = bool(gone) and (held or not whole)
    if stay:
        keep += [(t, old[t]) for t in gone]
        if whole and held:
            error = (f"{len(gone)} songs are no longer liked on Spotify. They are still "
                     f"here until you say they should go.")
    _write_list(playlist_id, [(t, at or old.get(t)) for t, at in keep],
                [{**r, "pos": r["n"]} for r in seen if not r["track_id"]], error)
    # This run's notes, and those of any that never got to its end. Not another's still
    # going: without them it would take what it has not seen for gone.
    db.run("""delete from mirror_seen where playlist_id=%s
               and (run=%s or seen_at < now() - interval '3 days')""", (playlist_id, run))
    if whole:
        services.liked_read(user_id, before, head, whole=True)
    if gone and not stay:
        outbox.unliked_there(user_id, gone)
    return {"removed": 0 if stay else len(gone), "held": len(gone) if error else 0}


def _write_list(playlist_id: int, items: list[tuple[int, object]], missing: list[dict],
                error: str | None = None, only_here: set[int] = frozenset()) -> None:
    """The list as it now is, in one go: its songs with the day each was added, the ones
    that could not be found, and which of its songs the service has not got."""
    with db.pool().connection() as c:
        c.execute("delete from playlist_items where playlist_id=%s", (playlist_id,))
        with c.cursor() as cur:
            cur.executemany(
                """insert into playlist_items(playlist_id,pos,track_id,added_at,only_here)
                   values(%s,%s,%s,coalesce(%s::timestamptz, now()),%s)""",
                [(playlist_id, pos, t, at, t in only_here)
                 for pos, (t, at) in enumerate(items)])
            cur.execute("delete from playlist_unmatched where playlist_id=%s", (playlist_id,))
            cur.executemany(
                """insert into playlist_unmatched(playlist_id,pos,remote_id,title,
                                                  artists,reason)
                   values(%s,%s,%s,%s,%s,%s)""",
                [(playlist_id, m["pos"], m["remote_id"], m["title"], m["artists"],
                  m["reason"]) for m in missing])
        c.execute("update playlists set last_synced_at=now(), last_error=%s where id=%s",
                  (error, playlist_id))


def _mirror(user_id: int, remote: dict) -> dict:
    # A mirror queued from an id alone arrives with the id standing in for the name;
    # one queued from the list of playlists arrives with no picture, because Spotify's
    # development mode strips `images` off that list. Either way the playlist itself is
    # asked — one request — rather than writing down an id or drawing a cover for a
    # list that has one.
    if (remote.get("name") or "").strip() in ("", remote["remote_id"]) \
            or not remote.get("image"):
        try:
            asked = spotify.playlist(cfg(), user_id, remote["remote_id"])
            remote = {**remote, **{k: v for k, v in asked.items() if v is not None}}
        except Exception as e:                    # noqa: BLE001 - a name is not worth failing over
            log.info("could not read spotify playlist %s: %s", remote["remote_id"], e)

    row = db.one(
        """select id from playlists
            where owner_id=%s and kind='spotify' and remote_id=%s""",
        (user_id, remote["remote_id"]),
    )
    if row:
        playlist_id = row["id"]
        db.run("""update playlists set source_name=%s, name=case when exists (
                         select 1 from service_ops where playlist_id=%s and kind='rename'
                            and state='waiting') then name else %s end
                   where id=%s""",
               (remote.get("owner"), playlist_id, remote["name"], playlist_id))
    else:
        playlist_id = db.one(
            """insert into playlists(owner_id, name, kind, remote_id, sync_mode,
                                     source_name)
               values(%s,%s,'spotify',%s,'pull',%s) returning id""",
            (user_id, remote["name"], remote["remote_id"], remote.get("owner")),
        )["id"]

    playlist_covers.take(playlist_id, remote.get("image"))

    since = db.one("select now() as t")["t"]
    items = spotify.playlist_items(cfg(), user_id, remote["remote_id"])

    # Past a few hundred songs a mirror stops being an import and starts being a library.
    # Record what is in it; fetch the audio when somebody plays it. Pressing play queues
    # the track at the front, so "on play" costs seconds, not a place in a long line.
    download_mode = "all" if len(items) <= BIG_MIRROR else "on_play"
    db.run("update playlists set download_mode=%s where id=%s",
           (download_mode, playlist_id))
    resolved: list[tuple[int, object]] = []
    # A song keeps the day it was added: Spotify's, or failing that the one it has here.
    had: dict[int, object] = {}
    for r in db.all_("""select track_id, added_at from playlist_items
                         where playlist_id=%s order by pos""", (playlist_id,)):
        had.setdefault(r["track_id"], r["added_at"])
    missing: list[dict] = []

    # One batch per playlist, at bulk priority: an import fills in behind whatever
    # you are listening to rather than in front of it.
    batch_id = f"spotify:{remote['remote_id']}"
    batch_label = f"Spotify · {remote['name']}"
    for pos, item in enumerate(items):
        try:
            outcome = sync.resolve_item("spotify", item, priority=jobs.PRIORITY_BULK,
                                        batch_id=batch_id, batch_label=batch_label,
                                        download=download_mode == "all")
        except Exception as e:
            outcome = {"track_id": None, "confidence": 0.0, "method": f"error: {e}"}
        if outcome.get("track_id"):
            resolved.append((outcome["track_id"],
                             item.get("added_at") or had.get(outcome["track_id"])))
        else:
            missing.append({
                "pos": pos,
                "remote_id": item.get("remote_id"),
                "title": item.get("title"),
                "artists": item.get("artists") or [],
                "reason": _reason(outcome),
            })

    resolved, only = outbox.laid_over(playlist_id, resolved, since)
    _write_list(playlist_id, resolved, missing, only_here=only)

    return {"playlist_id": playlist_id, "name": remote["name"],
            "total": len(items), "matched": len(resolved), "missing": len(missing)}


def _reason(outcome: dict) -> str:
    """Why a song could not be translated, in words rather than a score."""
    method = outcome.get("method") or ""
    confidence = outcome.get("confidence") or 0.0
    if method.startswith("error"):
        return "Could not reach YouTube Music to look this up"
    if method == "no-candidates" or confidence == 0.0:
        return "Nothing on YouTube Music matched this song"
    if method == "duration-mismatch":
        return "Only a different-length version was found — probably another edit"
    return f"No confident match (best guess scored {confidence:.2f})"


@router.get("/playlists/{playlist_id}/unmatched")
def unmatched(playlist_id: int, user: dict = Depends(current_user)):
    owned = db.one("select id from playlists where id=%s and owner_id=%s",
                   (playlist_id, user["id"]))
    if not owned:
        raise HTTPException(404, "no such playlist")
    return {"items": db.all_(
        """select pos, remote_id, title, artists, reason
             from playlist_unmatched where playlist_id=%s order by pos""",
        (playlist_id,),
    )}


@router.post("/playlists/{playlist_id}/unmatched/{pos}/resolve")
def resolve_missing(playlist_id: int, pos: int, body: dict = Body(...),
                    user: dict = Depends(current_user)):
    """Pick the right song by hand. A human decision is permanent: a later sync reads
    it back rather than running the matcher over it again."""
    row = db.one(
        """select u.remote_id, u.title from playlist_unmatched u
             join playlists p on p.id=u.playlist_id
            where u.playlist_id=%s and u.pos=%s and p.owner_id=%s""",
        (playlist_id, pos, user["id"]),
    )
    if not row:
        raise HTTPException(404, "nothing unmatched at that position")

    video_id, track_id = body.get("video_id"), body.get("track_id")
    if not video_id and not track_id:
        raise HTTPException(400, "video_id or track_id required")
    decision = sync.override("spotify", row["remote_id"], track_id, video_id)

    with db.pool().connection() as c:
        c.execute("delete from playlist_unmatched where playlist_id=%s and pos=%s",
                  (playlist_id, pos))
        # Where it stands over there: `pos` counts the whole list, the songs here only
        # those found, so the ones still missing above it are taken off.
        above = c.execute("select count(*) as n from playlist_unmatched "
                          "where playlist_id=%s and pos<%s", (playlist_id, pos)).fetchone()["n"]
        end = c.execute("select coalesce(max(pos),-1)+1 as n from playlist_items "
                        "where playlist_id=%s", (playlist_id,)).fetchone()["n"]
        at = min(pos - above, end)
        # (by way of the negatives: two rows may not share a place even for a moment)
        c.execute("update playlist_items set pos=-pos-2 where playlist_id=%s and pos>=%s",
                  (playlist_id, at))
        c.execute("update playlist_items set pos=-pos-1 where playlist_id=%s and pos<0",
                  (playlist_id,))
        c.execute("insert into playlist_items(playlist_id,pos,track_id) values(%s,%s,%s)",
                  (playlist_id, at, decision["track_id"]))
    return {"track_id": decision["track_id"]}


@router.get("/playlists/{playlist_id}/suggestions")
def suggestions(playlist_id: int, pos: int, user: dict = Depends(current_user)):
    """Candidates for a song that did not match, so a person can choose."""
    row = db.one(
        """select u.title, u.artists from playlist_unmatched u
             join playlists p on p.id=u.playlist_id
            where u.playlist_id=%s and u.pos=%s and p.owner_id=%s""",
        (playlist_id, pos, user["id"]),
    )
    if not row:
        raise HTTPException(404, "nothing unmatched at that position")
    query = " ".join([row["title"] or "", (row["artists"] or [""])[0]]).strip()
    hits = ytm.search_songs(query, limit=6)
    target = {"title": row["title"], "artists": row["artists"] or []}
    return {"items": [
        {k: v for k, v in h.items() if k != "raw"} | {
            "confidence": match.score(target, h)[0],
        }
        for h in hits
    ]}


@router.post("/playlists/{playlist_id}/clone")
def clone(playlist_id: int, body: dict = Body(default={}),
          user: dict = Depends(current_user)):
    """Make it yours. The copy is an ordinary playlist with no link back — editing a
    mirror would be pretending you can change someone else's list."""
    source = db.one("select * from playlists where id=%s and owner_id=%s",
                    (playlist_id, user["id"]))
    if not source:
        raise HTTPException(404, "no such playlist")

    name = (body.get("name") or f"{source['name']} (copy)").strip()
    # The copy keeps the way the original was shown and fetched. What it does not keep
    # is the link back: that is the point of it.
    new_id = db.one(
        """insert into playlists(owner_id,name,kind,sort,download_mode)
           values(%s,%s,'local',%s,%s) returning id""",
        (user["id"], name, source.get("sort") or "added_desc",
         source.get("download_mode") or "all"),
    )["id"]
    playlist_covers.copy(playlist_id, new_id)
    with db.pool().connection() as c:
        c.execute(
            """insert into playlist_items(playlist_id,pos,track_id)
               select %s, pos, track_id from playlist_items where playlist_id=%s""",
            (new_id, playlist_id),
        )
    items = db.all_(
        """select i.pos, t.* from playlist_items i join tracks t on t.id=i.track_id
            where i.playlist_id=%s order by i.pos""",
        (new_id,),
    )
    return {"id": new_id, "name": name, "kind": "local",
            "items": [{**catalog.public(t), "pos": t["pos"]} for t in items]}
