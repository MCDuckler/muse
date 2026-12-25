"""Linking the services that do not need a consent screen, and mirroring their lists.

Spotify keeps its own module: it has OAuth, tokens to refresh and a dashboard that
decides who is allowed. These three are public reads, so they share one shape — a name,
a list of lists, and the same mirroring the Spotify side already does.
"""
from __future__ import annotations

import hashlib
import logging
import secrets

from fastapi import APIRouter, Body, Depends, HTTPException

from . import (catalog, db, jobs, linked, playlist_covers, routes_spotify, services, sync,
               ytm)
from .deps import cfg, current_user
from .routes_accounts import is_admin

log = logging.getLogger("muse.linked")
router = APIRouter(prefix="/linked")

# Same rule as a Spotify mirror: past this many songs a list is a library, and the audio
# waits until something is played.
BIG_MIRROR = 400
RATE_LIMIT_WAIT = 900                                # a quarter of an hour, then resume


def _known(provider: str) -> None:
    if provider not in linked.PROVIDERS:
        raise HTTPException(404, f"{provider} is not one of the services muse can link")


@router.get("")
def list_accounts(user: dict = Depends(current_user)):
    """Every service, linked or not, so the screen can be built from one request."""
    have = {a["provider"]: a for a in linked.accounts(user["id"])}
    return {"accounts": [
        {"provider": p,
         "label": {"deezer": "Deezer", "soundcloud": "SoundCloud",
                   "bandcamp": "Bandcamp", "youtube": "YouTube Music"}[p],
         "hint": {
             "deezer": "The numeric id from your profile URL",
             # Say that pasting the link works, because that is what people do.
             "soundcloud": "Paste your profile link, or the name in it",
             "bandcamp": "Paste your fan page link, or the name in it",
             # The only one that needs a credential rather than a name: nothing about
             # a YouTube account is public, including the list of your own playlists.
             "youtube": "Sign in with a code, or paste the headers from a browser",
         }[p],
         "plays": p not in ("deezer", "youtube"),
         # How signing in works here. "code" is Google's device flow — the app shows a
         # short code and the person types it into a browser they already trust, which
         # is the only way in Google supports for something without a browser of its
         # own; an embedded one is refused as "not secure" whatever it claims to be.
         "sign_in": ("code" if p == "youtube" and ytm.oauth_configured(cfg())
                     else "name" if p != "youtube" else "paste"),
         "linked": have.get(p)}
        for p in linked.PROVIDERS]}


@router.post("/{provider}")
def link_account(provider: str, body: dict = Body(...), user: dict = Depends(current_user)):
    _known(provider)
    handle = (body.get("handle") or "").strip()
    if not handle:
        raise HTTPException(400, "handle required")
    try:
        profile = linked.check(provider, handle)
    except linked.LinkError as e:
        raise HTTPException(400, str(e))
    except Exception as e:
        raise HTTPException(502, f"{provider} did not answer: {e}")
    return _linked(user["id"], provider, profile)


def _linked(user_id: int, provider: str, profile: dict) -> dict:
    """Kept, and looked at straight away: its lists show as soon as they are known."""
    out = linked.link(user_id, provider, profile)
    services.ask_linked(provider, user_id, jobs.PRIORITY_NOW)
    return out


@router.get("/youtube/oauth/client")
def youtube_oauth_client(user: dict = Depends(current_user)):
    """Whether this server can sign people in with a code, and where that came from.

    Readable by anybody — it decides which of the two sign-in screens they are shown —
    but only ever says whether a client is set, never what it is.
    """
    client_id, _, where = ytm.oauth_client(cfg())
    return {
        "configured": bool(client_id),
        "from": where,
        # Whether this person can do anything about it. For everybody else the answer
        # to "why can I not sign in" is "ask whoever runs this".
        "may_set": is_admin(user["id"]),
        # The tail of it, so an admin can tell one client from another without the
        # server ever handing back a credential.
        "ends_with": client_id[-12:] if client_id else None,
    }


@router.put("/youtube/oauth/client")
def set_youtube_oauth_client(body: dict = Body(...),
                             user: dict = Depends(current_user)):
    """Give this server an OAuth client, from a screen rather than a file on the box.

    Checked with Google before it is kept: a client id with a typo in it would
    otherwise turn into a sign-in screen that fails for everybody a week later, with
    nothing to say why.
    """
    if not is_admin(user["id"]):
        raise HTTPException(403, "only an admin can set this")
    client_id = (body.get("client_id") or "").strip()
    client_secret = (body.get("client_secret") or "").strip()
    if not client_id or not client_secret:
        raise HTTPException(400, "client_id and client_secret required")
    try:
        ytm.check_oauth_client(client_id, client_secret)
    except ytm.NotAllowed as e:
        raise HTTPException(400, f"Google would not take that client: {e}")
    except Exception as e:                        # noqa: BLE001
        raise HTTPException(502, f"Google did not answer: {e}")
    ytm.remember_oauth_client(client_id, client_secret)
    return {"configured": True, "from": "settings", "ends_with": client_id[-12:]}


@router.delete("/youtube/oauth/client")
def clear_youtube_oauth_client(user: dict = Depends(current_user)):
    if not is_admin(user["id"]):
        raise HTTPException(403, "only an admin can clear this")
    ytm.forget_oauth_client()
    client_id, _, where = ytm.oauth_client(cfg())
    return {"configured": bool(client_id), "from": where}


@router.post("/youtube/oauth")
def youtube_oauth_start(user: dict = Depends(current_user)):
    """Begin signing in to YouTube Music: a code to read out, and where to type it."""
    try:
        return ytm.oauth_start(cfg())
    except ytm.NotConfigured as e:
        raise HTTPException(409, str(e))
    except Exception as e:                        # noqa: BLE001
        raise HTTPException(502, f"Google would not start a sign-in: {e}")


@router.post("/youtube/oauth/finish")
def youtube_oauth_finish(body: dict = Body(...), user: dict = Depends(current_user)):
    """Finish it, once the code has been typed in over there.

    A 409 means "not yet" rather than "no": the app asks again while somebody is still
    working through the pages on the other device.
    """
    device_code = (body.get("device_code") or "").strip()
    if not device_code:
        raise HTTPException(400, "device_code required")
    try:
        secret = ytm.oauth_finish(cfg(), device_code)
    except ytm.NotAllowed as e:
        # "access_denied" from Google is almost never somebody pressing cancel: it is
        # a consent screen still in Testing, which only serves the accounts listed on
        # it. Say that, because the message Google sends says nothing at all.
        if "access_denied" in str(e):
            raise HTTPException(
                403,
                "Google turned that account away. The sign-in this server uses is "
                "still in Testing, which only works for accounts listed on its "
                "consent screen — whoever set it up needs to publish the consent "
                "screen (Google Cloud console → Google Auth Platform → Audience → "
                "Publish app), or add this account under Test users.")
        raise HTTPException(409, str(e))
    except ytm.NotConfigured as e:
        raise HTTPException(409, str(e))
    except Exception as e:                        # noqa: BLE001
        raise HTTPException(502, f"Google would not finish the sign-in: {e}")

    # Before it is kept: a sign-in that cannot read a library is not a sign-in, and
    # storing it turns every screen after this into "internal server error".
    try:
        ytm.check_library_access(secret, cfg())
    except (ytm.CannotReadLibrary, ytm.NotAllowed) as e:
        raise HTTPException(400, str(e))
    except ytm.Unavailable as e:
        raise HTTPException(502, str(e))

    name = ytm.account_name(secret)
    return _linked(user["id"], "youtube",
                   {"handle": name, "display_name": name, "secret": secret})


@router.delete("/{provider}")
def unlink_account(provider: str, lists: str | None = None,
                   user: dict = Depends(current_user)):
    """`lists=keep` makes its playlists here ordinary ones, `lists=remove` takes them away.
    Without it they stay the copies they are, and are not read again."""
    _known(provider)
    if lists not in (None, "keep", "remove"):
        raise HTTPException(400, "lists: keep or remove")
    linked.unlink(user["id"], provider)
    services.forget(user["id"], provider)
    if lists:
        services.let_lists_go(user["id"], provider, keep=lists == "keep")
    return {"unlinked": provider}


@router.get("/{provider}/playlists")
def list_playlists(provider: str, user: dict = Depends(current_user)):
    _known(provider)
    acc = linked.account(user["id"], provider)
    if not acc:
        raise HTTPException(409, f"No {provider} account is linked here yet.")
    try:
        remote = linked.playlists(provider, acc["handle"], user_id=user["id"])
    except linked.LinkError as e:
        raise HTTPException(400, str(e))
    except (ytm.CannotReadLibrary, ytm.NotAllowed) as e:
        # A sign-in that stopped working, or one stored before it was checked. Say what
        # it is and what to do, rather than the 500 this used to be.
        raise HTTPException(409, str(e))
    except ytm.Unavailable as e:
        raise HTTPException(502, str(e))

    mirrored = {r["remote_id"]: r for r in db.all_(
        """select remote_id, id as playlist_id, last_synced_at,
                  (select count(*) from playlist_items i where i.playlist_id=p.id) items
             from playlists p where owner_id=%s and kind=%s""",
        (user["id"], provider))}
    return {"items": [{**p, "mirror": mirrored.get(p["remote_id"])} for p in remote]}


@router.post("/{provider}/sync")
def sync_playlists(provider: str, body: dict = Body(default={}),
                   user: dict = Depends(current_user)):
    """Queue a mirror. The worker does the work — a collection can be hundreds of
    records, and that is not something to hold a request open for."""
    _known(provider)
    acc = linked.account(user["id"], provider)
    # A YouTube playlist somebody sent you is public: it can be mirrored without
    # linking anything. Your own library cannot, and says so.
    if not acc and not (provider == "youtube" and body.get("remote_id")):
        raise HTTPException(409, f"No {provider} account is linked here yet.")

    wanted = body.get("remote_ids") or ([body["remote_id"]] if body.get("remote_id")
                                        else None)
    if not wanted:
        raise HTTPException(400, "remote_id or remote_ids required")

    if provider == "youtube":
        # People paste links, not ids.
        from . import ytm
        wanted = [ytm.playlist_id(r) or r for r in wanted]

    for remote_id in wanted:
        jobs.enqueue("mirror", {"provider": provider, "user_id": user["id"],
                                "remote_id": remote_id,
                                "name": body.get("name") or remote_id,
                                # The list's own picture, when the app saw one in the
                                # listing: the worker has no listing to look it up in.
                                "image": body.get("image"),
                                # Asked for by a person: what is gone there may go here.
                                "force": True})
    return {"queued": wanted}


def run_mirror_job(payload: dict) -> dict:
    """What the worker runs for one of these. A list that may not be read says so."""
    try:
        return _run_mirror(payload)
    except (linked.LinkError, ytm.NotAllowed, ytm.CannotReadLibrary) as e:
        db.run("""update playlists set last_error=%s
                   where owner_id=%s and kind=%s and remote_id=%s""",
               (str(e), int(payload["user_id"]), payload["provider"], payload["remote_id"]))
        return {"refused": str(e)}


def _run_mirror(payload: dict) -> dict:
    """Read a list, and make the copy here be it.

    Taken in runs, because a Bandcamp wishlist can be thirteen hundred records and each
    one is a page fetch. Each run keeps what it got and queues the next, so being cut
    off — by a rate limit, a restart, anything — costs a run rather than the lot. The
    songs already here stay until the last run is in and the whole of it is known.
    """
    provider = payload["provider"]
    user_id = int(payload["user_id"])
    remote_id = payload["remote_id"]
    offset = int(payload.get("offset") or 0)

    try:
        items, next_offset = linked.items(provider, remote_id, offset=offset,
                                          user_id=user_id)
    except linked.RateLimited:
        jobs.enqueue("mirror", {**payload, "offset": offset},
                     priority=jobs.PRIORITY_BULK, delay_seconds=RATE_LIMIT_WAIT)
        log.info("%s is rate-limiting; resuming at %s in %s minutes",
                 provider, offset, RATE_LIMIT_WAIT // 60)
        return {"waiting": f"{provider} is rate-limiting; will resume", "from": offset}
    unread = bool(payload.get("unread")) or any(i.get("unread") for i in items)
    items = [i for i in items if not i.get("unread")]

    # A mirror queued from a link alone carries no name, and a playlist row cannot be
    # nameless — which is how a library fills up with lists called PLxOdPtLRV6i.
    name = (payload.get("name") or "").strip()
    if name in ("", remote_id) and provider == "youtube":
        name = ytm.playlist_name(remote_id, linked._secret(user_id, provider))
    playlist_id = _playlist_for(user_id, provider, remote_id, name, payload.get("owner"))
    if offset == 0:
        playlist_covers.take(playlist_id, payload.get("image"))

    # The same songs in the same order as last time: nothing to look for or write.
    version = payload.get("snapshot") or "ids " + hashlib.sha1(
        "\n".join(str(i.get("remote_id")) for i in items).encode()).hexdigest()
    short = offset == 0 and next_offset is None
    if short and not unread and not payload.get("force") and db.one(
            """select 1 from service_lists where user_id=%s and provider=%s and remote_id=%s
                  and read_snapshot=%s""", (user_id, provider, remote_id, version)):
        db.run("update playlists set last_synced_at=now(), last_error=null where id=%s",
               (playlist_id,))
        return {"playlist_id": playlist_id, "same": True}

    # Past a few hundred songs a mirror is a library, and the audio waits until something
    # is played. The first run decides.
    if offset == 0:
        big = next_offset is not None or len(items) > BIG_MIRROR
        db.run("update playlists set download_mode=%s where id=%s",
               ("on_play" if big else "all", playlist_id))
    download = db.one("select download_mode from playlists where id=%s",
                      (playlist_id,))["download_mode"] == "all"

    batch_id = f"{provider}:{remote_id}"
    label = f"{services.LABELS[provider]} · {name or remote_id}"

    def resolve(item: dict) -> dict:
        return _resolve(provider, item, batch_id, label, download)

    if short:
        seen = []
        for n, item in enumerate(items):
            try:
                outcome = resolve(item)
            except Exception as e:                   # one bad row is not the playlist
                log.warning("%s item failed: %s", provider, e)
                outcome = {"track_id": None, "confidence": 0.0, "method": f"error: {e}"}
            seen.append({"pos": n, "remote_id": item.get("remote_id"),
                         "title": item.get("title"), "artists": item.get("artists") or [],
                         "track_id": outcome.get("track_id"),
                         "added_at": item.get("added_at"),
                         "reason": None if outcome.get("track_id")
                         else routes_spotify._reason(outcome)})
    else:
        run = payload.get("run")
        if offset == 0 or not run:
            # (one carrying on from before runs had names has not seen the start)
            unread = unread or offset > 0
            run = secrets.token_hex(8)
        at = db.one("""select coalesce(max(n), -1) + 1 as n from mirror_seen
                        where playlist_id=%s and run=%s""", (playlist_id, run))["n"]
        added = routes_spotify._take_run(playlist_id, run, at, items, batch_id, label,
                                         resolve=resolve)
        if next_offset is not None:
            jobs.enqueue("mirror", {**payload, "offset": next_offset, "run": run,
                                    "unread": unread}, priority=jobs.PRIORITY_BULK)
            return {"playlist_id": playlist_id, "from": offset, "matched": added,
                    "unmatched": 0, "resumes_at": next_offset}
        seen = db.all_("""select n as pos, remote_id, track_id, title, artists, added_at,
                                 reason from mirror_seen
                           where playlist_id=%s and run=%s order by n""", (playlist_id, run))
        db.run("""delete from mirror_seen where playlist_id=%s
                   and (run=%s or seen_at < now() - interval '3 days')""", (playlist_id, run))

    held = _make_it(playlist_id, provider, seen, whole=not unread,
                    force=bool(payload.get("force")))
    if short and not unread and not held:
        services.read_done(user_id, remote_id, version, provider)
    matched = sum(1 for r in seen if r["track_id"])
    return {"playlist_id": playlist_id, "from": offset, "matched": matched,
            "unmatched": len(seen) - matched, "held": held, "resumes_at": None}


def _make_it(playlist_id: int, provider: str, seen: list[dict], *, whole: bool,
             force: bool) -> int:
    """The copy here made what was read, each song keeping the day it was added. Songs that
    were not seen go, unless not all of it was read or too many went at once; how many
    were held back for that."""
    had: dict[int, object] = {}
    for r in db.all_("""select track_id, added_at from playlist_items
                         where playlist_id=%s order by pos""", (playlist_id,)):
        had.setdefault(r["track_id"], r["added_at"])
    on = {r["track_id"] for r in seen if r["track_id"]}
    gone = [t for t in had if t not in on]
    many = not force and len(gone) > max(routes_spotify.MANY_GONE,
                                         routes_spotify.SHARE_GONE * len(had))
    keep = [(r["track_id"], r["added_at"] or had.get(r["track_id"]))
            for r in seen if r["track_id"]]
    error, held = None, 0
    if gone and (many or not whole):
        keep += [(t, had[t]) for t in gone]
        if whole:
            held = len(gone)
            error = (f"{held} songs are no longer on it at {services.LABELS[provider]}. They "
                     f"are still here until you update it under Services.")
    routes_spotify._write_list(playlist_id, keep, [r for r in seen if not r["track_id"]], error)
    return held


def open_list(user_id: int, row: dict) -> int:
    """A list over there made one of this library's. Its songs follow as they are read: a
    page meant for people takes its time, and nobody should wait on a button for it."""
    provider, remote_id = row["provider"], row["remote_id"]
    have = db.one("select id from playlists where owner_id=%s and kind=%s and remote_id=%s",
                  (user_id, provider, remote_id))
    if have:
        return have["id"]
    playlist_id = _playlist_for(user_id, provider, remote_id, row["name"], row.get("owner"))
    playlist_covers.take(playlist_id, row.get("image"))
    jobs.enqueue("mirror", {"provider": provider, "user_id": user_id, "remote_id": remote_id,
                            "name": row["name"], "owner": row.get("owner"),
                            "image": row.get("image"), "snapshot": row.get("snapshot")},
                 priority=jobs.PRIORITY_NOW)
    return playlist_id


def _playlist_for(user_id: int, provider: str, remote_id: str, name: str,
                  owner: str | None) -> int:
    row = db.one("""select id from playlists
                     where owner_id=%s and kind=%s and remote_id=%s""",
                 (user_id, provider, remote_id))
    if row:
        if name and name != remote_id:
            db.run("update playlists set name=%s where id=%s", (name, row["id"]))
        return row["id"]
    return db.one(
        """insert into playlists(owner_id, name, kind, remote_id, sync_mode, source_name)
           values(%s,%s,%s,%s,'pull',%s) returning id""",
        (user_id, name or remote_id, provider, remote_id, owner),
    )["id"]


def _resolve(provider: str, item: dict, batch_id: str, label: str, download: bool) -> dict:
    """The song here that a song there is."""
    src = item.get("source")
    if not src:
        return sync.resolve_item(provider, item, priority=jobs.PRIORITY_BULK,
                                 batch_id=batch_id, batch_label=label, download=download)
    # SoundCloud and Bandcamp hand back the track itself, so there is nothing to match:
    # this is the recording, not a guess at it.
    track = catalog.find_by_provider(src["provider"], src["provider_id"]) \
        or catalog.find_by_isrc(item.get("isrc"))
    if not track:
        track = catalog.create_from_source(
            src["provider"], {**item, **src}, discovered_via=catalog.VIA_SYNC,
            priority=jobs.PRIORITY_BULK, batch_id=batch_id, batch_label=label,
            download=download)
    return {"track_id": track["id"], "confidence": 1.0, "method": "source"}
