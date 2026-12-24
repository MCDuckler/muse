"""What somebody keeps on the services they linked, and whether it has changed.

Spotify tells nobody when a list changes, so it is asked: every half hour, and when an
app is opened. Asking is cheap because every playlist carries a version (`snapshot_id`):
one listing, fifty lists to a page, says which of them are worth reading again. Liked
Songs has no version; its length and its newest song stand in for one, and a few new
likes are put on top without reading ten thousand old ones.

What is over there is written down here (service_lists, service_albums,
service_follows), so an app can show it without asking Spotify, and a list only becomes
a playlist of this library, its songs looked for, once somebody opens it.

Reading only: what is changed over there is outbox.py's.
"""
from __future__ import annotations

import logging

from . import db, jobs, outbox, spotify

log = logging.getLogger("muse.services")

CHECK_SECONDS = 30 * 60
# An app being opened asks too, but not again this soon after the last time.
ASK_AGAIN_SECONDS = 120
# Liked Songs is read whole this often however little seems to have changed: a like taken
# back and another given leaves the length as it was.
WHOLE_DAYS = 7
# How far down the list new likes are looked for before it is read whole instead.
TOP_PAGES = 4

LABELS = {"spotify": "Spotify", "deezer": "Deezer", "soundcloud": "SoundCloud",
          "bandcamp": "Bandcamp", "youtube": "YouTube Music", "ytmusic": "YouTube Music"}


GONE = "This playlist is no longer on Spotify."


# ------------------------------------------------------------------ the check
def check(cfg, user_id: int) -> dict:
    """Ask Spotify what this person has there, write it down, and queue the reading of
    whatever changed. What goes wrong is kept, so an app can say it."""
    try:
        liked = spotify.liked_head(cfg, user_id)
        out = {"lists": _check_lists(cfg, user_id, liked[0]),
               "liked": _check_liked(cfg, user_id, *liked)}
    except Exception as e:  # noqa: BLE001 — said to the person, and tried again later
        _state(user_id, error=str(e))
        log.info("could not check spotify for %s: %s", user_id, e)
        return {"error": str(e)}
    # The shelves beside the playlists. One that will not answer is not worth the rest.
    trouble = None
    for name, fn in (("albums", _check_albums), ("follows", _check_follows)):
        try:
            out[name] = fn(cfg, user_id)
        except Exception as e:  # noqa: BLE001
            trouble = str(e)
            log.info("could not read spotify %s for %s: %s", name, user_id, e)
    _state(user_id, error=trouble)
    if outbox.on(user_id) and outbox._waiting(user_id):
        outbox.ask(user_id)                             # left over from when it would not
    return out


def _state(user_id: int, *, error: str | None) -> None:
    db.run("""insert into service_state(user_id, provider, checked_at, error)
              values(%s,'spotify',now(),%s)
              on conflict (user_id, provider) do update
                set checked_at=now(), error=excluded.error""", (user_id, error))


def _reading(user_id: int, remote_id: str) -> bool:
    return db.one("""select 1 from jobs where kind='mirror' and state in ('pending','leased')
                        and payload->>'user_id'=%s and payload->>'remote_id'=%s
                        and payload->>'provider' is null""",
                  (str(user_id), remote_id)) is not None


def _check_lists(cfg, user_id: int, liked: int | None) -> int:
    me = (spotify.account(user_id) or {}).get("account_id")
    # Liked Songs is not in the listing, and is the list most people mean. It has no
    # version either: _check_liked says when to read it.
    found = [{"remote_id": spotify.LIKED, "name": "Liked Songs", "count": liked,
              "owner": "you", "owner_id": me}, *spotify.my_playlists(cfg, user_id)]
    with db.pool().connection() as c:
        with c.cursor() as cur:
            cur.executemany(
                """insert into service_lists(user_id, provider, remote_id, name, owner, mine,
                                             collaborative, count, image, snapshot, pos)
                   values(%s,'spotify',%s,%s,%s,%s,%s,%s,%s,%s,%s)
                   on conflict (user_id, provider, remote_id) do update
                     set name=excluded.name, owner=excluded.owner, mine=excluded.mine,
                         collaborative=excluded.collaborative,
                         count=coalesce(excluded.count, service_lists.count),
                         image=coalesce(excluded.image, service_lists.image),
                         snapshot=excluded.snapshot, pos=excluded.pos, gone=false""",
                [(user_id, p["remote_id"], p["name"], p.get("owner"),
                  bool(me and p.get("owner_id") == me), bool(p.get("collaborative")),
                  p.get("count"), p.get("image"), p.get("snapshot"), n)
                 for n, p in enumerate(found)])
        # The listing was read to its end, or it would have raised: what is not in it has
        # been deleted there, or is not followed any more. A list here stays, and says so.
        c.execute("""update service_lists set gone=true
                      where user_id=%s and provider='spotify' and not (remote_id = any(%s))""",
                  (user_id, [p["remote_id"] for p in found]))
        c.execute("""update playlists p set last_error=case when s.gone then %s end
                       from service_lists s
                      where p.owner_id=%s and p.kind='spotify'
                        and s.user_id=p.owner_id and s.provider='spotify'
                        and s.remote_id=p.remote_id and (s.gone or p.last_error=%s)""",
                  (GONE, user_id, GONE))
    changed = db.all_(
        """select s.remote_id, s.name, s.owner, s.image, s.snapshot
             from service_lists s
             join playlists p on p.owner_id=s.user_id and p.kind='spotify'
                             and p.remote_id=s.remote_id
            where s.user_id=%s and s.provider='spotify' and not s.gone
              and (s.snapshot is distinct from s.read_snapshot)""", (user_id,))
    asked = 0
    for r in changed:
        if _reading(user_id, r["remote_id"]):
            continue
        jobs.enqueue("mirror", {"user_id": user_id, "remote_id": r["remote_id"],
                                "name": r["name"], "owner": r["owner"], "image": r["image"],
                                "snapshot": r["snapshot"]}, priority=jobs.PRIORITY_NORMAL)
        asked += 1
    return asked


def read_done(user_id: int, remote_id: str, snapshot: str | None) -> None:
    """A list was read as it stood at this version."""
    db.run("""update service_lists set read_snapshot=%s
               where user_id=%s and provider='spotify' and remote_id=%s""",
           (snapshot, user_id, remote_id))


# ---------------------------------------------------------------- Liked Songs
def _check_liked(cfg, user_id: int, total: int | None, head: str | None) -> str:
    """Whether Liked Songs changed, and the least that has to be read for it."""
    here = db.one("""select id from playlists where owner_id=%s and kind='spotify'
                        and remote_id=%s""", (user_id, spotify.LIKED))
    if not here or _reading(user_id, spotify.LIKED):
        return "not kept here" if not here else "being read"
    was = db.one("""select liked_total, liked_head,
                           liked_whole_at < now() - %s * interval '1 day' as old
                      from service_state where user_id=%s and provider='spotify'""",
                 (WHOLE_DAYS, user_id)) or {}
    if was.get("liked_total") is None or was.get("old") in (None, True):
        return _read_liked(user_id)
    if (total, head) == (was["liked_total"], was["liked_head"]):
        return "same"
    more = (total or 0) - was["liked_total"]
    if was["liked_head"] and 0 < more <= TOP_PAGES * 50:
        items, _ = spotify.saved_tracks(cfg, user_id, pages=(more - 1) // 50 + 1)
        fresh = items[:more]
        # The song that was newest last time is right under the new ones: nothing below it
        # has changed, or the length would not fit.
        under = items[more]["remote_id"] if len(items) > more else None
        if under is None and len(items) == more:
            page, _ = spotify.saved_tracks(cfg, user_id, offset=more, pages=1)
            under = page[0]["remote_id"] if page else None
        if under == was["liked_head"]:
            from . import routes_spotify
            routes_spotify.liked_on_top(here["id"], fresh)
            liked_read(user_id, total, head)
            return f"{len(fresh)} new"
    return _read_liked(user_id)


def _read_liked(user_id: int) -> str:
    jobs.enqueue("mirror", {"user_id": user_id, "remote_id": spotify.LIKED,
                            "name": "Liked Songs"}, priority=jobs.PRIORITY_NORMAL)
    return "reading"


def liked_read(user_id: int, total: int | None, head: str | None, *,
               whole: bool = False) -> None:
    db.run("""insert into service_state(user_id, provider, liked_total, liked_head, liked_whole_at)
              values(%s,'spotify',%s,%s, case when %s then now() end)
              on conflict (user_id, provider) do update
                set liked_total=excluded.liked_total, liked_head=excluded.liked_head,
                    liked_whole_at=coalesce(excluded.liked_whole_at,
                                            service_state.liked_whole_at)""",
           (user_id, total, head, whole))


# ------------------------------------------------------------ albums and follows
def _check_albums(cfg, user_id: int) -> int:
    found = spotify.saved_albums(cfg, user_id)
    with db.pool().connection() as c:
        c.execute("delete from service_albums where user_id=%s and provider='spotify'", (user_id,))
        with c.cursor() as cur:
            cur.executemany(
                """insert into service_albums(user_id, provider, remote_id, title, artists,
                                              cover, release_date, tracks, added_at)
                   values(%s,'spotify',%s,%s,%s,%s,%s,%s,%s) on conflict do nothing""",
                [(user_id, a["remote_id"], a["title"], a["artists"], a["cover"],
                  a["release_date"], a["tracks"], a["added_at"]) for a in found])
    return len(found)


def _check_follows(cfg, user_id: int) -> int:
    found = [a for a in spotify.followed_artists(cfg, user_id) if a.get("remote_id")]
    with db.pool().connection() as c:
        c.execute("delete from service_follows where user_id=%s and provider='spotify'", (user_id,))
        with c.cursor() as cur:
            cur.executemany(
                """insert into service_follows(user_id, provider, remote_id, name, image)
                   values(%s,'spotify',%s,%s,%s) on conflict do nothing""",
                [(user_id, a["remote_id"], a["name"], a.get("image")) for a in found])
    return len(found)


# -------------------------------------------------------------- who and when
def ask(user_id: int) -> bool:
    """A check for one person soon, unless there was one just now. Whether one is coming."""
    if not db.one("""select 1 from provider_accounts
                      where user_id=%s and provider='spotify'""", (user_id,)):
        return False
    if db.one("""select 1 from service_state where user_id=%s and provider='spotify'
                    and checked_at > now() - %s * interval '1 second'""",
              (user_id, ASK_AGAIN_SECONDS)):
        return False
    if not db.one("""select 1 from jobs where kind='services_check'
                        and state in ('pending','leased') and payload->>'user_id'=%s""",
                  (str(user_id),)):
        jobs.enqueue("services_check", {"user_id": user_id}, priority=jobs.PRIORITY_NOW)
    return True


def run_job(cfg, payload: dict) -> list[int]:
    """One person's check, or (the round, every half hour) everybody's. Who was checked."""
    if payload.get("user_id"):
        who = [int(payload["user_id"])]
    else:
        who = [r["user_id"] for r in db.all_(
            """select user_id from provider_accounts
                where provider='spotify' and broken is null order by user_id""")]
    for user_id in who:
        check(cfg, user_id)
    return who


def ensure_scheduled(delay: float = CHECK_SECONDS) -> None:
    """One round outstanding at a time. See follows.ensure_scheduled."""
    if db.one("""select 1 from jobs where kind='services_check'
                    and state in ('pending','leased') and payload->>'user_id' is null"""):
        return
    jobs.enqueue("services_check", {}, priority=jobs.PRIORITY_BULK, delay_seconds=delay)


def forget(user_id: int) -> None:
    """Everything written down about somebody's Spotify, once they unlink it."""
    for t in ("service_lists", "service_albums", "service_follows", "service_state", "service_ops"):
        db.run(f"delete from {t} where user_id=%s and provider='spotify'", (user_id,))


def source_of(p: dict) -> dict | None:
    """Where a playlist here comes from, for the mark beside its name; None for one made
    here."""
    if p.get("kind") not in LABELS or not p.get("remote_id"):
        return None
    return {"provider": p["kind"], "label": LABELS[p["kind"]],
            "owner": p.get("source_name"), "remote_id": p["remote_id"],
            "liked": p["remote_id"] == spotify.LIKED,
            "born_here": bool(p.get("born_here")),
            "synced_at": p.get("last_synced_at"), "trouble": p.get("last_error"),
            "url": (f"https://open.spotify.com/playlist/{p['remote_id']}"
                    if p["kind"] == "spotify" and p["remote_id"] != spotify.LIKED
                    else "https://open.spotify.com/collection/tracks"
                    if p["kind"] == "spotify" else None)}
