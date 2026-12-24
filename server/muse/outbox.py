"""What somebody changed here, changed on Spotify too.

Off until its owner turns it on. From then on a heart, a follow or an edit to one of
their own Spotify playlists is written down as a step (service_ops) next to being done
here, and sent a moment later. Three states are kept apart that way: what is here, what
is over there, and the steps between them.

    sending   looks at the list as it is over there *now* and sends only what differs. A
              step already true there is done; sending the same one twice changes nothing.
    reading   lays the steps not sent yet over what was read (`laid_over`), so a reading
              cannot undo a change that is still on its way.

Nothing ever replaces a list over there. Many songs going at once are held until a person
says yes. A song Spotify has not got stays here and is marked so. Every step stays in the
log afterwards, and can be taken back.
"""
from __future__ import annotations

import logging

import httpx

from . import db, jobs, match, spotify, sync

log = logging.getLogger("muse.outbox")

# Presses come in runs, and a heart is often taken straight back.
SEND_AFTER = 5
BUSY_WAIT = 300
# Songs looked for on Spotify in one go, a request or two each.
FIND_MOST = 150
# More than this many songs, and more than this share of the list, going at once is asked
# about first.
MANY = 20
SHARE = 0.05

OPPOSITE = {"like": "unlike", "unlike": "like", "follow": "unfollow", "unfollow": "follow",
            "add": "remove", "remove": "add"}


# --------------------------------------------------------------------- whether
def on(user_id: int) -> bool:
    return bool(db.one("""select 1 from service_state where user_id=%s
                             and provider='spotify' and write_on""", (user_id,)))


def turn(user_id: int, to: bool) -> None:
    db.run("""insert into service_state(user_id, provider, write_on) values(%s,'spotify',%s)
              on conflict (user_id, provider) do update
                set write_on=excluded.write_on, write_error=null""", (user_id, to))
    if to:
        ask(user_id)


def writable(row: dict) -> bool:
    """Whether this list here, a copy of one on Spotify, can be changed: its owner's own
    over there, and changing things there is allowed."""
    if row["kind"] != "spotify" or not row.get("remote_id") or row["remote_id"] == spotify.LIKED:
        return False
    return bool(db.one(
        """select 1 from service_state t join service_lists s
                  on s.user_id=t.user_id and s.provider=t.provider
            where t.user_id=%s and t.provider='spotify' and t.write_on
              and s.remote_id=%s and (s.mine or s.collaborative) and not s.gone""",
        (row["owner_id"], row["remote_id"])))


def writable_lists(user_id: int) -> set[str]:
    """The ids over there of all the lists `writable` says yes to."""
    return {r["remote_id"] for r in db.all_(
        """select s.remote_id from service_state t join service_lists s
                  on s.user_id=t.user_id and s.provider=t.provider
            where t.user_id=%s and t.provider='spotify' and t.write_on
              and (s.mine or s.collaborative) and not s.gone and s.remote_id <> %s""",
        (user_id, spotify.LIKED))}


def state(user_id: int) -> dict:
    """For the Services page."""
    s = db.one("""select write_on, write_error from service_state
                   where user_id=%s and provider='spotify'""", (user_id,)) or {}
    n = {r["state"]: r["n"] for r in db.all_(
        "select state, count(*) n from service_ops where user_id=%s group by 1", (user_id,))}
    return {"on": bool(s.get("write_on")), "allowed": spotify.can_write(user_id),
            "error": s.get("write_error"), "waiting": n.get("waiting", 0),
            "held": n.get("held", 0), "failed": n.get("failed", 0),
            "hearts_unsent": len(hearts_unsent(user_id))}


# ------------------------------------------------------------------ writing down
def note(user_id: int, kind: str, *, playlist_id: int | None = None,
         track_id: int | None = None, remote_id: str | None = None, name: str | None = None,
         was: str | None = None, after_id: int | None = None) -> None:
    """One step to be sent. One that undoes a step still waiting takes that one back
    instead: nobody over there needs to hear of either."""
    back = OPPOSITE.get(kind)
    if back:
        gone = db.all_(
            """delete from service_ops where user_id=%s and kind=%s and state in ('waiting','held')
                  and playlist_id is not distinct from %s and track_id is not distinct from %s
                  and (track_id is not null or lower(name)=lower(%s)) returning id""",
            (user_id, back, playlist_id, track_id, name or ""))
        if gone:
            return
        if db.one("""select 1 from service_ops where user_id=%s and kind=%s
                        and state in ('waiting','held')
                        and playlist_id is not distinct from %s
                        and track_id is not distinct from %s
                        and (track_id is not null or lower(name)=lower(%s))""",
                  (user_id, kind, playlist_id, track_id, name or "")):
            return
    db.run("""insert into service_ops(user_id, kind, playlist_id, track_id, remote_id, name,
                                      was, after_id)
              values(%s,%s,%s,%s,%s,coalesce(%s,(select title from tracks where id=%s)),%s,%s)""",
           (user_id, kind, playlist_id, track_id, remote_id, name, track_id, was, after_id))
    ask(user_id)


def ask(user_id: int, delay: float = SEND_AFTER) -> None:
    if not db.one("""select 1 from jobs where kind='services_send' and state='pending'
                        and payload->>'user_id'=%s""", (str(user_id),)):
        jobs.enqueue("services_send", {"user_id": user_id}, priority=jobs.PRIORITY_NOW,
                     delay_seconds=delay)


def added(row: dict, track_ids: list[int]) -> None:
    if writable(row):
        for t in track_ids:
            note(row["owner_id"], "add", playlist_id=row["id"], track_id=t)


def removed(row: dict, track_ids: list[int]) -> None:
    if writable(row):
        for t in dict.fromkeys(track_ids):
            note(row["owner_id"], "remove", playlist_id=row["id"], track_id=t)


def moved(row: dict, track_id: int, after_id: int | None) -> None:
    if writable(row):
        note(row["owner_id"], "move", playlist_id=row["id"], track_id=track_id,
             after_id=after_id)


# ---------------------------------------------------------------------- hearts
def liked_list(user_id: int) -> int | None:
    """The copy of Liked Songs here, if it was opened."""
    row = db.one("""select id from playlists where owner_id=%s and kind='spotify'
                       and remote_id=%s""", (user_id, spotify.LIKED))
    return row["id"] if row else None


def hearted(user_id: int, track_id: int, to: bool) -> None:
    """A heart was given or taken here."""
    if not on(user_id):
        return
    if not to and (pid := liked_list(user_id)):
        db.run("delete from playlist_items where playlist_id=%s and track_id=%s",
               (pid, track_id))
    note(user_id, "like" if to else "unlike", track_id=track_id)


def hearts_unsent(user_id: int) -> list[int]:
    """The songs hearted here that are not liked over there, and were never sent; the
    first hearted first. Those Spotify has not got are not among them."""
    pid = liked_list(user_id)
    return [r["track_id"] for r in db.all_(
        """select i.track_id from playlist_items i join playlists p on p.id=i.playlist_id
            where p.owner_id=%s and p.kind='favourites'
              and not exists (select 1 from playlist_items l
                               where l.playlist_id=%s and l.track_id=i.track_id)
              and not exists (select 1 from service_ops o
                               where o.user_id=p.owner_id and o.track_id=i.track_id
                                 and o.kind='like' and o.state <> 'undone')
            order by i.added_at, i.pos""", (user_id, pid))]


def unliked_there(user_id: int, track_ids: list[int]) -> None:
    """Likes taken back on Spotify. The heart here goes with it only where the two were
    the same one: this house sent the like."""
    if not track_ids or not on(user_id):
        return
    for r in db.all_(
            """select distinct i.track_id, i.playlist_id from playlist_items i
                 join playlists p on p.id=i.playlist_id
                 join service_ops o on o.user_id=p.owner_id and o.track_id=i.track_id
                where p.owner_id=%s and p.kind='favourites' and i.track_id = any(%s)
                  and o.kind='like' and o.state in ('sent','same')""", (user_id, track_ids)):
        db.run("delete from playlist_items where playlist_id=%s and track_id=%s",
               (r["playlist_id"], r["track_id"]))
        db.run("""insert into service_ops(user_id, kind, state, track_id, name, origin, sent_at)
                  values(%s,'unlike','sent',%s,(select title from tracks where id=%s),'there',now())""",
               (user_id, r["track_id"], r["track_id"]))


def going(user_id: int, since) -> set[int]:
    """The songs whose like is being taken back, or was since a reading began."""
    return {r["track_id"] for r in db.all_(
        """select track_id from service_ops where user_id=%s and kind='unlike'
              and origin='here' and track_id is not null
              and (state in ('waiting','held') or (state='sent' and sent_at > %s))""",
        (user_id, since))}


# --------------------------------------------------------------------- reading
def laid_over(playlist_id: int, read: list[tuple[int, object]], since) -> tuple[list, set[int]]:
    """A list as it was read, with what is on its way there laid over it: (its songs, those
    of them that are only here). `since`: when the reading began; a step sent after that is
    not in it yet."""
    steps = db.all_(
        """select kind, track_id, after_id, made_at from service_ops
            where playlist_id=%s and kind in ('add','remove','move') and track_id is not null
              and (state in ('waiting','held') or (state='sent' and sent_at > %s))
            order by id""", (playlist_id, since))
    out = list(read)
    for s in steps:
        t = s["track_id"]
        at = next((n for n, r in enumerate(out) if r[0] == t), None)
        if s["kind"] == "add" and at is None:
            out.append((t, s["made_at"]))
        elif s["kind"] == "remove":
            out = [r for r in out if r[0] != t]
        elif s["kind"] == "move" and at is not None:
            row = out.pop(at)
            out.insert(_after(out, s["after_id"]), row)
    # The songs the service has not got, each under the one it stood under.
    only: set[int] = set()
    above: int | None = None
    have = {r[0] for r in out}
    for r in db.all_("""select track_id, added_at, only_here from playlist_items
                         where playlist_id=%s order by pos""", (playlist_id,)):
        t = r["track_id"]
        if r["only_here"] and t not in have:
            out.insert(_after(out, above), (t, r["added_at"]))
            have.add(t)
            only.add(t)
        if t in have:
            above = t
    return out, only


def _after(rows: list, track_id: int | None) -> int:
    if track_id is None:
        return 0
    return next((n + 1 for n, r in enumerate(rows) if r[0] == track_id), len(rows))


# --------------------------------------------------------- a song's name over there
def known_there(track_id: int) -> list[str]:
    """What this song is on Spotify, as far as is known: the surest first."""
    return [r["remote_id"] for r in db.all_(
        """select remote_id from matches where remote_kind='spotify' and track_id=%s
              and (decided_by='human' or confidence >= %s) and remote_id not like 'spotify:local:%%'
            order by (decided_by='human') desc, confidence desc, remote_id""",
        (track_id, match.AUTO_ACCEPT))]


def find_there(cfg, user_id: int, track_id: int) -> str | None:
    """This song on Spotify, looked for if it has to be. Only one that is certain: a wrong
    song in somebody's likes is worse than one that stays here."""
    have = known_there(track_id)
    if have:
        return have[0]
    t = db.one("select title, artists, duration_ms, isrc from tracks where id=%s", (track_id,))
    if not t:
        return None
    asks = [f"isrc:{t['isrc']}"] if t["isrc"] else []
    first = (t["artists"] or [""])[0]
    plain = lambda s: (s or "").replace('"', " ").strip()
    asks.append(f'track:"{plain(t["title"])}" artist:"{plain(first)}"')
    for q in asks:
        try:
            page = spotify._get(cfg, user_id, "/search", q=q, type="track", limit=10)
        except httpx.HTTPStatusError as e:
            if e.response.status_code >= 500:
                raise
            continue                                   # a title it cannot be asked for
        found = [spotify._track(i) for i in ((page.get("tracks") or {}).get("items") or [])
                 if i and i.get("id") and i.get("name")]
        # The code of a recording, asked for by name, is the answer whatever it is called.
        # By title and artist only what is as long as this one: a song of unknown length
        # may be another edit.
        # (by name its code is set aside: a remaster has another one, and is that song)
        by_code = q.startswith("isrc:")
        best, sure, how = match.best(t if by_code else {**t, "isrc": None}, found)
        if best and sure >= match.AUTO_ACCEPT and (how == "isrc" or t["duration_ms"]):
            if not sync.existing_decision("spotify", best["remote_id"]):
                sync._record("spotify", best["remote_id"], track_id, sure, how, "auto", best)
            return best["remote_id"]
    return None


def _artist_there(cfg, user_id: int, name: str) -> str | None:
    page = spotify._get(cfg, user_id, "/search", q=name, type="artist", limit=10)
    want = match.normalise(name)
    for a in ((page.get("artists") or {}).get("items") or []):
        if a and a.get("id") and want and match.normalise(a.get("name")) == want:
            return a["id"]
    return None


# --------------------------------------------------------------------- sending
def send(cfg, user_id: int) -> dict:
    """Everything one person has waiting. What cannot be sent now stays waiting, and why is
    kept for the Services page."""
    if not on(user_id):
        return {"off": True}
    error = None
    out = {}
    try:
        _hold(user_id)
        out = {"follows": _send_follows(cfg, user_id), "likes": _send_likes(cfg, user_id),
               "lists": _send_lists(cfg, user_id)}
        if _waiting(user_id):
            ask(user_id, delay=1)                      # more than one go of them
    except spotify.SpotifyBusy as e:
        error = str(e)
        ask(user_id, delay=BUSY_WAIT)
    except (spotify.NotLinked, spotify.NotAllowed, spotify.NotConfigured) as e:
        error = str(e)                                 # until the person does something
    except httpx.HTTPError as e:
        error = f"Spotify did not answer: {e}"
        ask(user_id, delay=BUSY_WAIT)
    db.run("update service_state set write_error=%s where user_id=%s and provider='spotify'",
           (error, user_id))
    return {**out, **({"error": error} if error else {})}


def _waiting(user_id: int, *kinds: str) -> list[dict]:
    return db.all_("""select * from service_ops where user_id=%s and state='waiting'
                         and (%s or kind = any(%s)) order by id""",
                   (user_id, not kinds, list(kinds)))


def _hold(user_id: int) -> None:
    """Many songs leaving one list at once wait for a yes."""
    for r in db.all_("""select kind, playlist_id, count(*) n from service_ops
                         where user_id=%s and state='waiting' and not agreed
                           and kind in ('remove','unlike')
                         group by 1, 2 having count(*) > %s""", (user_id, MANY)):
        pid = r["playlist_id"] or liked_list(user_id)
        left = db.one("select count(*) n from playlist_items where playlist_id=%s", (pid,))["n"]
        if r["n"] > SHARE * (left + r["n"]):
            db.run("""update service_ops set state='held' where user_id=%s and state='waiting'
                         and not agreed and kind=%s and playlist_id is not distinct from %s""",
                   (user_id, r["kind"], r["playlist_id"]))


def _done(ops: list[dict], to: str, error: str | None = None) -> None:
    if ops:
        db.run("update service_ops set state=%s, error=%s, sent_at=now() where id = any(%s)",
               (to, error, [o["id"] for o in ops]))


def _try(ops: list[dict], fn) -> bool:
    """Send these; one Spotify turns down is written off with what it said, and does not
    stand in the way of the rest."""
    try:
        fn()
    except httpx.HTTPStatusError as e:
        if e.response.status_code >= 500:
            raise spotify.SpotifyBusy(f"Spotify has trouble just now ({e.response.status_code})")
        _done(ops, "failed", f"Spotify turned it down ({e.response.status_code})")
        return False
    _done(ops, "sent")
    return True


def _send_follows(cfg, user_id: int) -> int:
    n = 0
    for o in _waiting(user_id, "follow", "unfollow"):
        rid = o["remote_id"] or _artist_there(cfg, user_id, o["name"])
        if not rid:
            _done([o], "lacking")
            continue
        db.run("update service_ops set remote_id=%s where id=%s", (rid, o["id"]))
        to = o["kind"] == "follow"
        who = spotify.uri("artist", rid)
        if spotify.in_library(cfg, user_id, [who])[0] == to:
            _done([o], "same")
        elif not _try([o], lambda: spotify.set_library(cfg, user_id, [who], to)):
            continue
        if to:
            db.run("""insert into service_follows(user_id, provider, remote_id, name)
                      values(%s,'spotify',%s,%s) on conflict do nothing""",
                   (user_id, rid, o["name"]))
        else:
            db.run("""delete from service_follows where user_id=%s and provider='spotify'
                         and remote_id=%s""", (user_id, rid))
        n += 1
    return n


def _send_likes(cfg, user_id: int) -> int:
    from . import routes_spotify, services

    ops = _waiting(user_id, "like", "unlike")[:FIND_MOST]
    if not ops:
        return 0
    before = spotify.liked_head(cfg, user_id)
    was = db.one("""select liked_total, liked_head from service_state
                     where user_id=%s and provider='spotify'""", (user_id,)) or {}
    likes: list[tuple[dict, str]] = []
    for o in ops:
        if o["kind"] == "like":
            rid = find_there(cfg, user_id, o["track_id"]) if o["track_id"] else None
            if rid:
                likes.append((o, rid))
            else:
                _done([o], "lacking")
    more = less = 0
    fresh: list[dict] = []
    # A song can be over there under several names; liked under any of them, it is liked.
    for o, rid in likes:
        names = [spotify.uri("track", r) for r in
                 dict.fromkeys([rid, *known_there(o["track_id"])])][:spotify.LIBRARY_MOST]
        if any(spotify.in_library(cfg, user_id, names)):
            _done([o], "same")
        elif _try([o], lambda: spotify.set_library(cfg, user_id, [names[0]], True)):
            more += 1
            fresh.insert(0, {"remote_id": rid, "title": o["name"], "track_id": o["track_id"]})
    for o in (o for o in ops if o["kind"] == "unlike"):
        names = [spotify.uri("track", r) for r in known_there(o["track_id"])] \
            if o["track_id"] else []
        there = [u for u, yes in zip(names, spotify.in_library(cfg, user_id, names)) if yes] \
            if names else []
        if not there:
            _done([o], "same")
        elif _try([o], lambda: spotify.set_library(cfg, user_id, there, False)):
            less += len(there)
    pid = liked_list(user_id)
    if pid and fresh:
        routes_spotify.on_top(pid, [f["track_id"] for f in fresh])
    if more or less:
        # Its length and newest song after this, if nothing but this changed them: then
        # the list here is right as it is, and is not read again for it.
        after = spotify.liked_head(cfg, user_id)
        if pid and before == (was.get("liked_total"), was.get("liked_head")) \
                and after[0] == (before[0] or 0) + more - less:
            services.liked_read(user_id, *after)
    return more + less


def _send_lists(cfg, user_id: int) -> int:
    n = 0
    room = FIND_MOST
    for o in _waiting(user_id, "delete", "undelete"):
        back = o["kind"] == "undelete"
        if _try([o], lambda: spotify.set_library(
                cfg, user_id, [spotify.uri("playlist", o["remote_id"])], back)):
            db.run("""update service_lists set gone=%s where user_id=%s
                         and provider='spotify' and remote_id=%s""",
                   (not back, user_id, o["remote_id"]))
            n += 1
    for o in _waiting(user_id, "create"):
        n += _create(cfg, user_id, o)
    for pid in dict.fromkeys(o["playlist_id"] for o in
                             _waiting(user_id, "add", "remove", "move", "rename")):
        ops = [o for o in _waiting(user_id, "add", "remove", "move", "rename")
               if o["playlist_id"] == pid]
        p = db.one("select * from playlists where id=%s", (pid,)) if pid else None
        if not p or not writable(p):
            _done(ops, "failed", "That playlist can no longer be changed from here")
            continue
        if room <= 0:
            break
        sent, looked = _send_list(cfg, user_id, p, ops, room)
        n += sent
        room -= looked
    return n


def _create(cfg, user_id: int, o: dict) -> int:
    p = db.one("select * from playlists where id=%s", (o["playlist_id"],))
    if not p or p["kind"] != "local":
        _done([o], "same")
        return 0
    made: dict = {}
    if not _try([o], lambda: made.update(spotify.create_playlist(cfg, user_id, p["name"]))):
        return 0
    rid = made["id"]
    me = (spotify.account(user_id) or {}).get("display_name")
    with db.pool().connection() as c:
        c.execute("""insert into service_lists(user_id, provider, remote_id, name, owner, mine,
                                               snapshot, read_snapshot, count)
                     values(%s,'spotify',%s,%s,%s,true,%s,%s,0)
                     on conflict (user_id, provider, remote_id) do nothing""",
                  (user_id, rid, p["name"], me, made.get("snapshot_id"), made.get("snapshot_id")))
        c.execute("""update playlists set kind='spotify', remote_id=%s, source_name=%s,
                                          sync_mode='both', born_here=true, last_synced_at=now()
                      where id=%s""", (rid, me, p["id"]))
        c.execute("update service_ops set remote_id=%s where id=%s", (rid, o["id"]))
        c.execute("""insert into service_ops(user_id, kind, playlist_id, track_id, name)
                     select %s,'add',i.playlist_id,i.track_id,t.title
                       from playlist_items i join tracks t on t.id=i.track_id
                      where i.playlist_id=%s order by i.pos""", (user_id, p["id"]))
    return 1


def _send_list(cfg, user_id: int, p: dict, ops: list[dict], room: int) -> tuple[int, int]:
    """The steps of one list, against the list as it is there now: (sent, looked for)."""
    rid = p["remote_id"]
    n = looked = 0
    for o in (o for o in ops if o["kind"] == "rename"):
        if _try([o], lambda: spotify.rename(cfg, user_id, rid, o["name"])):
            db.run("""update service_lists set name=%s where user_id=%s and provider='spotify'
                         and remote_id=%s""", (o["name"], user_id, rid))
            n += 1
    ops = [o for o in ops if o["kind"] != "rename"]
    if not ops:
        return n, looked
    before = spotify.snapshot(cfg, user_id, rid)
    now = [i["remote_id"] for i in spotify.playlist_items(cfg, user_id, rid)]
    songs = {r["remote_id"]: r["track_id"] for r in db.all_(
        """select remote_id, track_id from matches where remote_kind='spotify'
              and remote_id = any(%s)""", (now,))}
    there: list[tuple[str, int | None]] = [(r, songs.get(r)) for r in now]
    last = None

    # In the order they were made; songs put on one after the other go in one request.
    batch: list[tuple[dict, str]] = []

    def flush() -> None:
        nonlocal last, n, batch
        run, batch = batch, []
        if not run:
            return

        def put():
            nonlocal last
            last = spotify.add_items(cfg, user_id, rid,
                                     [spotify.uri("track", r) for _, r in run])
        if _try([o for o, _ in run], put):
            there.extend((r, o["track_id"]) for o, r in run)
            n += len(run)

    for o in ops:
        t = o["track_id"]
        if t is None:                                  # the song itself has gone from here
            _done([o], "same")
            continue
        if o["kind"] == "add":
            if any(x == t for _, x in there) or any(b["track_id"] == t for b, _ in batch):
                _done([o], "same")
                continue
            if not known_there(t):
                if looked >= room:
                    break                              # the next go carries on from here
                looked += 1
            r = find_there(cfg, user_id, t)
            if not r:
                _done([o], "lacking")
                db.run("""update playlist_items set only_here=true
                           where playlist_id=%s and track_id=%s""", (p["id"], t))
            elif any(x == r for x, _ in there):
                _done([o], "same")
            else:
                batch.append((o, r))
                if len(batch) == spotify.ITEMS_MOST:
                    flush()
            continue
        flush()
        if o["kind"] == "remove":
            uris = [spotify.uri("track", r) for r, x in there if x == t]
            if not uris:
                _done([o], "same")
                continue

            def take():
                nonlocal last
                last = spotify.remove_items(cfg, user_id, rid, list(dict.fromkeys(uris)))
            if _try([o], take):
                there = [(r, x) for r, x in there if x != t]
                n += 1
        elif o["kind"] == "move":
            at = next((i for i, (_, x) in enumerate(there) if x == t), None)
            to = 0 if o["after_id"] is None else next(
                (i + 1 for i, (_, x) in enumerate(there) if x == o["after_id"]), None)
            if at is None or to is None or to in (at, at + 1):
                _done([o], "same")
                continue

            def shift():
                nonlocal last
                last = spotify.move_item(cfg, user_id, rid, at, to)
            if _try([o], shift):
                row = there.pop(at)
                there.insert(to - 1 if to > at else to, row)
                n += 1
    flush()
    if last:
        # Nobody else changed it since it was read here: this is the version here, then.
        db.run("""update service_lists set snapshot=%s, count=%s,
                         read_snapshot=case when read_snapshot=%s then %s else read_snapshot end
                   where user_id=%s and provider='spotify' and remote_id=%s""",
               (last, len(there), before, last, user_id, rid))
    return n, looked


# ------------------------------------------------------------- a list kept there too
def keep_plan(user_id: int, playlist_id: int) -> dict:
    """What keeping this list on Spotify as well would do."""
    r = db.one("""select count(distinct i.track_id) as songs,
                         count(distinct i.track_id) filter (where exists (
                           select 1 from matches m where m.remote_kind='spotify'
                              and m.track_id=i.track_id
                              and (m.decided_by='human' or m.confidence >= %s))) as known
                    from playlist_items i where i.playlist_id=%s""",
               (match.AUTO_ACCEPT, playlist_id))
    return {"songs": r["songs"], "known": r["known"], "to_find": r["songs"] - r["known"],
            "on": on(user_id)}


def keep(user_id: int, playlist_id: int) -> None:
    if not db.one("""select 1 from service_ops where playlist_id=%s and kind='create'
                        and state='waiting'""", (playlist_id,)):
        name = db.one("select name from playlists where id=%s", (playlist_id,))["name"]
        note(user_id, "create", playlist_id=playlist_id, name=name)


def let_go(user_id: int, row: dict, *, delete: bool) -> None:
    """The list stays here as an ordinary one; over there it stays too, unless `delete`."""
    db.run("""update service_ops set state='undone' where playlist_id=%s
                 and state in ('waiting','held')""", (row["id"],))
    db.run("""update playlists set kind='local', remote_id=null, source_name=null,
                     sync_mode='off', last_error=null, born_here=false where id=%s""", (row["id"],))
    db.run("update playlist_items set only_here=false where playlist_id=%s", (row["id"],))
    if delete:
        note(user_id, "delete", remote_id=row["remote_id"], name=row["name"])


# ------------------------------------------------------------------------ the log
def log_of(user_id: int, limit: int = 100) -> list[dict]:
    return db.all_(
        """select o.id, o.kind, o.state, o.name, o.was, o.origin, o.error, o.made_at, o.sent_at,
                  o.playlist_id, o.track_id, p.name as playlist, t.artists,
                  (o.state='sent' and o.kind <> 'move' and o.kind <> 'create') as can_undo
             from service_ops o
             left join playlists p on p.id=o.playlist_id
             left join tracks t on t.id=o.track_id
            where o.user_id=%s and o.state <> 'same'
            order by o.id desc limit %s""", (user_id, min(limit, 500)))


def release(user_id: int, yes: bool) -> int:
    """The steps held back: sent after all, or dropped and put back as they were here."""
    ops = db.all_("select * from service_ops where user_id=%s and state='held' order by id",
                  (user_id,))
    if yes:
        db.run("""update service_ops set state='waiting', agreed=true
                   where user_id=%s and state='held'""", (user_id,))
        ask(user_id, delay=0)
        return len(ops)
    for o in ops:
        db.run("update service_ops set state='undone' where id=%s", (o["id"],))
        _back(o)
    return len(ops)


def undo(user_id: int, op_id: int) -> bool:
    """Take back one step that was sent: here, and over there by a step of its own."""
    o = db.one("""update service_ops set state='undone' where id=%s and user_id=%s
                     and state='sent' and kind not in ('move','create') returning *""",
               (op_id, user_id))
    if not o:
        return False
    _back(o)
    if o["kind"] == "delete":                          # Spotify keeps what was deleted
        db.run("""insert into service_ops(user_id, kind, remote_id, name)
                  values(%s,'undelete',%s,%s)""", (user_id, o["remote_id"], o["name"]))
    elif o["kind"] == "rename":
        p = db.one("select * from playlists where id=%s", (o["playlist_id"],))
        if p:
            db.run("update playlists set name=%s where id=%s", (o["was"], p["id"]))
            note(user_id, "rename", playlist_id=p["id"], name=o["was"], was=o["name"])
    else:
        note(user_id, OPPOSITE[o["kind"]], playlist_id=o["playlist_id"], track_id=o["track_id"],
             remote_id=o["remote_id"], name=o["name"])
    ask(user_id)
    return True


def _back(o: dict) -> None:
    """The opposite of a step, here."""
    from . import routes_library

    t, kind = o["track_id"], o["kind"]
    if kind in ("like", "unlike") and t:
        pid = routes_library.favourites_id(o["user_id"])
        if kind == "like":
            db.run("delete from playlist_items where playlist_id=%s and track_id=%s", (pid, t))
            if liked := liked_list(o["user_id"]):
                db.run("delete from playlist_items where playlist_id=%s and track_id=%s",
                       (liked, t))
        else:
            _put(pid, t)
    elif kind == "add" and t and o["playlist_id"]:
        db.run("delete from playlist_items where playlist_id=%s and track_id=%s",
               (o["playlist_id"], t))
    elif kind == "remove" and t and o["playlist_id"]:
        _put(o["playlist_id"], t)


def _put(playlist_id: int, track_id: int) -> None:
    if not db.one("select 1 from playlist_items where playlist_id=%s and track_id=%s",
                  (playlist_id, track_id)):
        db.run("""insert into playlist_items(playlist_id, pos, track_id)
                  select %s, coalesce(max(pos),-1)+1, %s from playlist_items
                   where playlist_id=%s""", (playlist_id, track_id, playlist_id))
