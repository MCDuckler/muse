"""Linking a Spotify account to a muse user.

Tokens belong to a person, not to a config file: they expire, they are refreshed, and
each muse user links their own. What stays in the config is the app registration —
the client id and secret that identify *this* installation to Spotify.

Development mode is the permanent state of affairs here (extended quota needs 250k
monthly users), which decides the whole shape: read-only, and only playlists the
authenticated person owns or collaborates on.
"""
from __future__ import annotations

import base64
import logging
import secrets
import time
from urllib.parse import urlencode

import httpx

from . import db

log = logging.getLogger("muse.spotify")

AUTH_URL = "https://accounts.spotify.com/authorize"
TOKEN_URL = "https://accounts.spotify.com/api/token"
API = "https://api.spotify.com/v1"

# Reading is all a link asks for: asking for less is the difference between a scary
# consent screen and a boring one. WRITE_SCOPES are asked for as well only from somebody
# who wants their hearts and playlists kept in step both ways (outbox.py). The top and recently played ones
# are for Discover (elsewhere.py): what somebody plays there, not only what they kept.
SCOPES = ("playlist-read-private playlist-read-collaborative user-library-read "
          "user-follow-read user-top-read user-read-recently-played")

WRITE_SCOPES = ("user-library-modify user-follow-modify playlist-modify-private "
                "playlist-modify-public")

_states: dict[str, tuple[int, float, bool]] = {}
STATE_TTL = 600


class NotLinked(RuntimeError):
    pass


class SpotifyBusy(RuntimeError):
    """Rate-limited. Not a failure of ours, and not permanent."""


class NotAllowed(RuntimeError):
    """Spotify accepted the sign-in and then refused the data.

    In Development mode this nearly always means one thing: the Spotify account is not
    listed under User Management in the app's dashboard. Spotify authorises anyone and
    only refuses at the API, which makes it look like a muse bug.
    """


class NotConfigured(RuntimeError):
    pass


def _app(cfg) -> tuple[str, str, str]:
    s = cfg.spotify or {}
    client_id, secret, redirect = (
        s.get("client_id", ""), s.get("client_secret", ""), s.get("redirect_uri", ""))
    if not (client_id and secret and redirect):
        raise NotConfigured(
            "Spotify is not set up on this server. Create an app at "
            "developer.spotify.com, then put client_id, client_secret and "
            "redirect_uri in muse.toml under [spotify]."
        )
    return client_id, secret, redirect


def authorize_url(cfg, user_id: int, write: bool = False) -> str:
    """`write`: also ask to change things there. Somebody who allowed that before is asked
    for it again, or linking again would quietly take it back."""
    client_id, _, redirect = _app(cfg)
    state = secrets.token_urlsafe(24)
    _states[state] = (user_id, time.time() + STATE_TTL, write)
    ask = write or can_write(user_id)
    return f"{AUTH_URL}?" + urlencode({
        "client_id": client_id,
        "response_type": "code",
        "redirect_uri": redirect,
        "scope": f"{SCOPES} {WRITE_SCOPES}" if ask else SCOPES,
        "state": state,
        # Asked every time: with the dialog skipped, a link someone else made linked a
        # signed-in victim's Spotify to the other person's account without a word.
        "show_dialog": "true",
    })


def consume_state(state: str) -> tuple[int, bool]:
    """Who is linking, and whether they asked to have things changed there. One use, ten
    minutes. A replayed callback must not link someone else's account."""
    now = time.time()
    for key, (_, expires, _w) in list(_states.items()):
        if expires < now:
            _states.pop(key, None)
    entry = _states.pop(state, None)
    if entry is None:
        raise RuntimeError("that sign-in link has expired — start again from settings")
    return entry[0], entry[2]


def _basic(cfg) -> dict:
    client_id, secret, _ = _app(cfg)
    token = base64.b64encode(f"{client_id}:{secret}".encode()).decode()
    return {"Authorization": f"Basic {token}"}


def exchange_code(cfg, user_id: int, code: str) -> dict:
    _, _, redirect = _app(cfg)
    r = httpx.post(TOKEN_URL, headers=_basic(cfg), timeout=30, data={
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": redirect,
    })
    r.raise_for_status()
    payload = r.json()
    me = httpx.get(f"{API}/me", timeout=30,
                   headers={"Authorization": f"Bearer {payload['access_token']}"})
    profile = me.json() if me.status_code == 200 else {}
    _store(user_id, payload, profile)
    # A sign-in lasts from when the person gave it, however often it is refreshed.
    db.run("update provider_accounts set authorized_at=now(), broken=null "
           "where user_id=%s and provider='spotify'", (user_id,))
    return {"display_name": profile.get("display_name") or profile.get("id")}


def _store(user_id: int, payload: dict, profile: dict | None = None) -> None:
    db.run(
        """insert into provider_accounts(user_id, provider, display_name, account_id,
                                         access_token, refresh_token, expires_at, scope)
           values(%s,'spotify',%s,%s,%s,%s, now() + (%s || ' seconds')::interval, %s)
           on conflict (user_id, provider) do update
             set access_token=excluded.access_token,
                 scope=coalesce(excluded.scope, provider_accounts.scope),
                 refresh_token=coalesce(excluded.refresh_token,
                                        provider_accounts.refresh_token),
                 expires_at=excluded.expires_at,
                 display_name=coalesce(excluded.display_name,
                                       provider_accounts.display_name),
                 account_id=coalesce(excluded.account_id, provider_accounts.account_id)""",
        (user_id,
         (profile or {}).get("display_name") or (profile or {}).get("id"),
         (profile or {}).get("id"),
         payload["access_token"],
         payload.get("refresh_token"),
         int(payload.get("expires_in", 3600)),
         payload.get("scope")),
    )


def missing_scopes(granted: str | None) -> list[str] | None:
    """What of SCOPES a link was not granted; None while that is not known (a link from
    before the grant was kept, until its next token refresh says)."""
    if granted is None:
        return None
    have = set(granted.split())
    return [s for s in SCOPES.split() if s not in have]


def can_write(user_id: int) -> bool:
    row = db.one("""select scope from provider_accounts
                     where user_id=%s and provider='spotify'""", (user_id,))
    have = set(((row or {}).get("scope") or "").split())
    return all(s in have for s in WRITE_SCOPES.split())


def account(user_id: int) -> dict | None:
    row = db.one(
        """select display_name, account_id, linked_at, scope, broken,
                  expires_at < now() as expired,
                  coalesce(authorized_at, linked_at) + %s * interval '1 day' as ends_at,
                  coalesce(authorized_at, linked_at) + %s * interval '1 day' < now()
                    as ends_soon
             from provider_accounts where user_id=%s and provider='spotify'""",
        (SIGN_IN_DAYS, SIGN_IN_DAYS - WARN_DAYS, user_id),
    )
    if not row:
        return None
    out = dict(row)
    missing = missing_scopes(out.pop("scope"))
    out["missing_scopes"] = missing
    # Linked before Spotify was asked what somebody plays there: only linking again asks.
    # A link whose grant was never kept is one of those too: every link made since keeps it.
    # And one Spotify has ended, or is about to end: every sign-in does, by its age.
    out["needs_relink"] = (missing is None or bool(missing)
                           or bool(out["broken"]) or bool(out["ends_soon"]))
    return out


def unlink(user_id: int) -> None:
    db.run("delete from provider_accounts where user_id=%s and provider='spotify'",
           (user_id,))


# A sign-in ends this long after it was given; refreshing it does not extend it. People
# are told this long before, rather than finding their library quietly standing still.
SIGN_IN_DAYS = 180
WARN_DAYS = 14


def access_token(cfg, user_id: int, *, force: bool = False) -> str:
    """A valid token, refreshing it if the stored one has aged out (or `force`d, when
    Spotify refused one that should still have been good)."""
    row = db.one(
        """select access_token, refresh_token,
                  expires_at < now() + interval '60 seconds' as stale
             from provider_accounts where user_id=%s and provider='spotify'""",
        (user_id,),
    )
    if not row:
        raise NotLinked("no Spotify account is linked")
    if not row["stale"] and not force:
        return row["access_token"]

    try:
        r = httpx.post(TOKEN_URL, headers=_basic(cfg), timeout=30, data={
            "grant_type": "refresh_token",
            "refresh_token": row["refresh_token"],
        })
    except httpx.TransportError as e:
        raise SpotifyBusy(f"Spotify did not answer: {e}")
    if r.status_code >= 400:
        try:
            why = r.json().get("error")
        except Exception:  # noqa: BLE001 — an error page is not JSON
            why = None
        if why == "invalid_grant":
            # Ended, taken back, or already replaced: asking again gets the same answer.
            db.run("update provider_accounts set broken='expired' "
                   "where user_id=%s and provider='spotify'", (user_id,))
            raise NotLinked("Spotify sign-in has expired — link the account again")
        if why == "invalid_client":
            raise NotConfigured("Spotify does not accept this server's client id and secret")
        # Anything else is Spotify's trouble, not the sign-in's: it is still good.
        raise SpotifyBusy(f"Spotify could not renew the sign-in just now ({r.status_code})")
    payload = r.json()
    _store(user_id, payload)
    return payload["access_token"]


# A library of twelve thousand songs is 240 pages, and Spotify starts saying no partway
# through. It tells us how long to wait; the only mistake would be not listening.
RATE_LIMIT_TRIES = 5
MAX_BACKOFF = 60.0


def _quota_spent(r) -> bool:
    """A 429 that says the day's quota is gone, rather than to slow down: asking again in
    a moment only digs deeper."""
    try:
        body = r.json()
        said = body.get("reason") or (body.get("error") or {}).get("reason")
    except Exception:  # noqa: BLE001
        return False
    return said == "QUOTA_EXCEEDED"


def _get(cfg, user_id: int, url: str, **params) -> dict:
    r = _asked(cfg, user_id, lambda head: httpx.get(
        url if url.startswith("http") else f"{API}{url}", headers=head,
        params=params or None, timeout=30))
    if r.status_code == 403:
        raise NotAllowed(
            "Spotify signed you in but will not share your library. In Development "
            "mode it only serves accounts added under User Management in the app's "
            "dashboard — ask whoever set up this server to add your Spotify account "
            "there. (It can also mean the playlist belongs to someone else: only "
            "playlists you own or collaborate on are readable.)"
        )
    r.raise_for_status()
    return r.json()


def _send(cfg, user_id: int, method: str, url: str, params: dict | None = None,
          json: dict | None = None) -> dict:
    """Change something there. What Spotify answers, if anything."""
    r = _asked(cfg, user_id, lambda head: httpx.request(
        method, f"{API}{url}", headers=head, params=params, json=json, timeout=30))
    if r.status_code == 403:
        raise NotAllowed("Spotify did not allow that change. Link the account again and "
                         "allow changes.")
    r.raise_for_status()
    try:
        return r.json() or {}
    except ValueError:                                 # nothing to say: it is done
        return {}


def _asked(cfg, user_id: int, ask):
    renewed = False
    for attempt in range(RATE_LIMIT_TRIES):
        r = ask({"Authorization": f"Bearer {access_token(cfg, user_id)}"})
        if r.status_code == 401 and not renewed:
            renewed = True
            access_token(cfg, user_id, force=True)
            continue
        if r.status_code != 429 or _quota_spent(r):
            break
        wait = min(float(r.headers.get("Retry-After") or 2 ** attempt), MAX_BACKOFF)
        log.info("spotify asked us to wait %.0fs (attempt %d)", wait, attempt + 1)
        time.sleep(wait)
    if r.status_code == 429:
        raise SpotifyBusy(
            "Spotify is rate-limiting this account. The import will pick up where it "
            "left off — try again in a few minutes.")
    if r.status_code == 401:
        raise NotLinked("Spotify sign-in has expired — link the account again")
    return r


# ------------------------------------------------------------------- changing it
# How many a request takes.
LIBRARY_MOST = 40
ITEMS_MOST = 100


def uri(kind: str, remote_id: str) -> str:
    return remote_id if remote_id.startswith("spotify:") else f"spotify:{kind}:{remote_id}"


def in_library(cfg, user_id: int, uris: list[str]) -> list[bool]:
    """Which of these are liked, followed or saved."""
    out: list[bool] = []
    for n in range(0, len(uris), LIBRARY_MOST):
        out += _get(cfg, user_id, "/me/library/contains",
                    uris=",".join(uris[n:n + LIBRARY_MOST]))
    return out


def set_library(cfg, user_id: int, uris: list[str], on: bool) -> None:
    """Like, follow or save these, or take that back."""
    for n in range(0, len(uris), LIBRARY_MOST):
        _send(cfg, user_id, "PUT" if on else "DELETE", "/me/library",
              params={"uris": ",".join(uris[n:n + LIBRARY_MOST])})


def snapshot(cfg, user_id: int, remote_id: str) -> str | None:
    return _get(cfg, user_id, f"/playlists/{remote_id}", fields="snapshot_id").get("snapshot_id")


def add_items(cfg, user_id: int, remote_id: str, uris: list[str]) -> str | None:
    """Put these at the end, in this order. The list's version after it."""
    snap = None
    for n in range(0, len(uris), ITEMS_MOST):
        snap = _send(cfg, user_id, "POST", f"/playlists/{remote_id}/items",
                     json={"uris": uris[n:n + ITEMS_MOST]}).get("snapshot_id")
    return snap


def remove_items(cfg, user_id: int, remote_id: str, uris: list[str]) -> str | None:
    snap = None
    for n in range(0, len(uris), ITEMS_MOST):
        snap = _send(cfg, user_id, "DELETE", f"/playlists/{remote_id}/items",
                     json={"items": [{"uri": u} for u in uris[n:n + ITEMS_MOST]]}
                     ).get("snapshot_id")
    return snap


def move_item(cfg, user_id: int, remote_id: str, at: int, before: int) -> str | None:
    """The song at `at` put before the one at `before`, both as they stand now."""
    return _send(cfg, user_id, "PUT", f"/playlists/{remote_id}/items",
                 json={"range_start": at, "insert_before": before}).get("snapshot_id")


def rename(cfg, user_id: int, remote_id: str, name: str) -> None:
    _send(cfg, user_id, "PUT", f"/playlists/{remote_id}", json={"name": name})


def create_playlist(cfg, user_id: int, name: str) -> dict:
    """A new, private playlist."""
    return _send(cfg, user_id, "POST", "/me/playlists", json={"name": name, "public": False})


def playlists(cfg, user_id: int) -> list[dict]:
    """Everything mirrorable, with the two worth finding at the top.

    Liked Songs first — it is the list most people mean when they say "my music", and
    it is not in /me/playlists at all. Then whatever Shazam keeps here, because that is
    the other list somebody actually wants and it is otherwise a needle in a haystack:
    Shazam cannot be asked what has been tagged, but connect it to Spotify and it
    maintains a playlist for ever, which makes mirroring that playlist the whole of
    "sync my Shazams" — and one account here has four hundred and fifty-six playlists
    to find it among.
    """
    liked = _get(cfg, user_id, "/me/tracks", limit=1)
    out: list[dict] = [{
        "remote_id": LIKED,
        "name": "Liked Songs",
        "count": liked.get("total"),
        "owner": "you",
        "image": None,
    }]
    out += my_playlists(cfg, user_id)

    # Shazam's own list, straight after Liked Songs.
    #
    # Matched on the word rather than on the exact title: Spotify names it in the
    # account's own language — this one has both "My Shazam Tracks" and "Meine
    # Shazam-Titel" — and the brand is the one part that is never translated.
    liked_first, shazam, rest = out[:1], [], []
    for entry in out[1:]:
        if "shazam" in entry["name"].lower():
            entry["shazam"] = True
            shazam.append(entry)
        else:
            rest.append(entry)
    return liked_first + shazam + rest


def my_playlists(cfg, user_id: int) -> list[dict]:
    """The playlists this person has there, theirs and those they follow, in their order.
    `snapshot` is a list's version: the same one, the same songs."""
    out: list[dict] = []
    url, params = "/me/playlists", {"limit": 50}
    while url:
        page = _get(cfg, user_id, url, **params)
        for p in page.get("items", []):
            if not p:
                continue
            images = p.get("images") or []
            # Development mode returns a stripped object: no `tracks` and no `images`.
            # Reporting "0 songs" for a full playlist is worse than reporting nothing,
            # so the count stays null until the playlist is actually read.
            # (`items` since February 2026, `tracks` before.)
            total = (p.get("items") or p.get("tracks") or {}).get("total")
            out.append({
                "remote_id": p["id"],
                "name": (p.get("name") or "Untitled").strip(),
                "count": total,
                "owner": (p.get("owner") or {}).get("display_name"),
                "image": images[0]["url"] if images else None,
                "owner_id": (p.get("owner") or {}).get("id"),
                "collaborative": bool(p.get("collaborative")),
                "snapshot": p.get("snapshot_id"),
            })
        url, params = page.get("next"), {}
    return out


def playlist(cfg, user_id: int, remote_id: str) -> dict:
    """One playlist's own description of itself.

    A mirror queued from a name the app already knew carries it along; one queued from
    an id alone does not, and a playlist row cannot be nameless — so it used to be
    named after the id, which is how a library filled up with 3J2c5PZcDg3ciEqtMfddGB.
    """
    p = _get(cfg, user_id, f"/playlists/{remote_id}",
             fields="name,owner(display_name),items(total),tracks(total),images")
    images = p.get("images") or []
    return {
        "remote_id": remote_id,
        "name": (p.get("name") or "").strip() or "Untitled",
        "owner": (p.get("owner") or {}).get("display_name"),
        "count": (p.get("items") or p.get("tracks") or {}).get("total"),
        # Spotify's own art for the list — a mosaic it made, or a picture somebody
        # uploaded. Either way it is what that playlist looks like to its owner.
        "image": images[0]["url"] if images else None,
    }


# Liked Songs is not a playlist as far as the API is concerned — it lives behind
# /me/tracks and has no id. It is one to a person, so a fixed sentinel stands in for the
# id everywhere a playlist id would go.
LIKED = "liked-songs"


def saved_tracks(cfg, user_id: int, offset: int = 0,
                 pages: int | None = None) -> tuple[list[dict], int | None]:
    """Hearted songs, newest first — Spotify's own order.

    Returns a page-run and where to carry on from, because twelve thousand of them is
    240 requests and Spotify starts saying no partway through. Stopping and resuming
    beats starting again.
    """
    out: list[dict] = []
    url, params = "/me/tracks", {"limit": 50, "offset": offset}
    fetched = 0
    # Where to carry on from is counted in *entries seen*, not entries kept. A local
    # file or a podcast in the middle of somebody's liked songs is skipped, and resuming
    # at "offset + how many we kept" then starts again short of where it stopped — the
    # next run re-reads ground it has already read, writes over the same positions, and
    # the import sits at twelve hundred songs for ever while every job reports success.
    seen = 0
    while url:
        page = _get(cfg, user_id, url, **params)
        for entry in page.get("items", []):
            seen += 1
            item = (entry or {}).get("track") or {}
            if not item.get("name") or item.get("type") not in (None, "track"):
                continue
            out.append(_track(item, entry))
        url, params = page.get("next"), {}
        fetched += 1
        if pages is not None and fetched >= pages:
            return out, (offset + seen) if url else None
    return out, None


def liked_head(cfg, user_id: int) -> tuple[int | None, str | None]:
    """How many songs are hearted there, and the newest of them: together, whether the
    list is still the one read last."""
    page = _get(cfg, user_id, "/me/tracks", limit=1)
    entry = (page.get("items") or [None])[0] or {}
    item = entry.get("track") or {}
    return page.get("total"), item.get("id") or item.get("uri")


def saved_albums(cfg, user_id: int) -> list[dict]:
    """The records saved there, the last saved first."""
    out: list[dict] = []
    url, params = "/me/albums", {"limit": 50}
    while url:
        page = _get(cfg, user_id, url, **params)
        for entry in page.get("items", []):
            a = (entry or {}).get("album") or {}
            if not a.get("id") or not a.get("name"):
                continue
            out.append({"remote_id": a["id"], "title": a["name"],
                        "artists": [x["name"] for x in a.get("artists") or [] if x.get("name")],
                        "cover": ((a.get("images") or [{}])[0] or {}).get("url"),
                        "release_date": a.get("release_date"),
                        "tracks": a.get("total_tracks"), "added_at": entry.get("added_at")})
        url, params = page.get("next"), {}
    return out


def followed_artists(cfg, user_id: int, limit: int = 50) -> list[dict]:
    """The artists this account follows on Spotify.

    Needs the user-follow-read scope, which older links were not asked for — an account
    linked before this returns nothing until it is linked again, and says so rather
    than looking empty.
    """
    out: list[dict] = []
    after = None
    while True:
        params = {"type": "artist", "limit": min(limit, 50)}
        if after:
            params["after"] = after
        page = (_get(cfg, user_id, "/me/following", **params) or {}).get("artists") or {}
        for a in page.get("items") or []:
            if a.get("name"):
                out.append({"remote_id": a.get("id"), "name": a["name"], "image": (a.get("images") or [{}])[0].get("url")})
        after = (page.get("cursors") or {}).get("after")
        if not after or not page.get("items"):
            return out


def _track(item: dict, entry: dict | None = None) -> dict:
    return {
        # When it went on the list over there, which is what "date added" means.
        "added_at": (entry or {}).get("added_at"),
        "remote_id": item.get("id") or item.get("uri"),
        "title": item["name"],
        "artists": [a["name"] for a in item.get("artists", []) if a.get("name")],
        "album": (item.get("album") or {}).get("name"),
        "duration_ms": item.get("duration_ms"),
        "isrc": (item.get("external_ids") or {}).get("isrc"),
    }


def playlist_items(cfg, user_id: int, remote_id: str) -> list[dict]:
    """`/tracks` has been 403 since March 2026; `/items` is the replacement, and it
    renames the payload's fields as well as the path."""
    if remote_id == LIKED:
        return saved_tracks(cfg, user_id)[0]
    out, url, params = [], f"/playlists/{remote_id}/items", {"limit": 50}
    while url:
        page = _get(cfg, user_id, url, **params)
        for entry in page.get("items", []):
            item = (entry or {}).get("item") or (entry or {}).get("track") or {}
            if not item or item.get("type") not in (None, "track"):
                continue
            if not item.get("name"):
                continue
            out.append(_track(item, entry))
        url, params = page.get("next"), {}
    return out
