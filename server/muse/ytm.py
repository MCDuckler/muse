"""YouTube Music lookups. Search needs no auth; the audio never comes from here."""
from __future__ import annotations

import hashlib
import logging
import re
from functools import lru_cache

from . import db

log = logging.getLogger("muse.ytm")


class Unavailable(RuntimeError):
    """YouTube did not answer with an answer.

    It serves this address a challenge page from time to time — the same reason the
    audio has to be fetched from a machine at home — and the library parses that page
    as JSON and throws. Callers can carry on without it; searching what is already here
    must not stop working because somebody else's server is in a mood.
    """


@lru_cache(maxsize=1)
def _client():
    from ytmusicapi import YTMusic

    return YTMusic()


def _ask(what, *args, **kwargs):
    """One retry with a fresh session, then say so plainly.

    The client keeps a context it fetched once; when that goes stale every call comes
    back as a page instead of JSON, and only rebuilding it helps.
    """
    try:
        return what(_client(), *args, **kwargs)
    except Exception as first:
        _client.cache_clear()
        try:
            return what(_client(), *args, **kwargs)
        except Exception as second:
            log.warning("youtube music refused: %s / %s", first, second)
            raise Unavailable(str(second)) from second


def _flatten(item: dict) -> dict:
    dur = item.get("duration_seconds")
    return {
        "video_id": item.get("videoId"),
        "title": item.get("title"),
        "artists": [a["name"] for a in (item.get("artists") or []) if a.get("name")],
        "album": (item.get("album") or {}).get("name") if isinstance(item.get("album"), dict) else None,
        "duration_ms": int(dur) * 1000 if dur else None,
        "raw": item,
    }


def search_songs(query: str, limit: int = 10) -> list[dict]:
    """Songs, not videos: songs carry a real album and artist credit."""
    res = _ask(lambda c: c.search(query, filter="songs", limit=limit))
    return [_flatten(r) for r in res if r.get("videoId")]


def search_videos(query: str, limit: int = 10) -> list[dict]:
    """Videos: everything on YouTube that is not filed as a song.

    Live sets, bootlegs, a DJ's hour-long mix, somebody's upload of a record that was
    never released anywhere else, a session filmed in a kitchen. None of it is on a
    streaming service and none of it turns up in a search for songs, which is most of
    the reason to want it. The channel stands in for the artist, because that is all
    a video says about who made it.
    """
    res = _ask(lambda c: c.search(query, filter="videos", limit=limit))
    out = []
    for r in res:
        if not r.get("videoId"):
            continue
        flat = _flatten(r)
        flat["views"] = r.get("views")
        out.append(flat)
    return out


_VIDEO_ID = re.compile(r"^[A-Za-z0-9_-]{11}$")
_LINK = re.compile(
    r"(?:youtube\.com/(?:watch\?(?:.*&)?v=|shorts/|live/|embed/)|youtu\.be/)"
    r"([A-Za-z0-9_-]{11})")


def video_id_in(text: str) -> str | None:
    """The video a pasted YouTube link points at, if that is what was pasted."""
    m = _LINK.search(text or "")
    return m.group(1) if m else None


def video(video_id: str) -> dict | None:
    """One video by its id, whatever kind of video it is.

    [song] only finds what YouTube Music files as a song; a link somebody pasted is as
    likely to be anything else.
    """
    if not _VIDEO_ID.match(video_id or ""):
        return None
    data = _ask(lambda c: c.get_song(video_id))
    d = (data or {}).get("videoDetails") or {}
    if not d.get("videoId"):
        return None
    if not (d.get("title") or "").strip():
        # A video id is not a name. Answering with it made song() believe YouTube had
        # named the record, and the record kept its id for a title for good.
        return None
    secs = d.get("lengthSeconds")
    return {
        "video_id": d["videoId"],
        "title": d["title"],
        "artists": [d["author"]] if d.get("author") else [],
        "album": None,
        "duration_ms": int(secs) * 1000 if secs and str(secs).isdigit() else None,
        "raw": {"thumbnails": ((d.get("thumbnail") or {}).get("thumbnails") or [])},
    }


def search_albums(query: str, limit: int = 6) -> list[dict]:
    """Records, so a search for one can be answered with the record itself."""
    res = _ask(lambda c: c.search(query, filter="albums", limit=limit))
    out = []
    for r in res:
        if not r.get("browseId"):
            continue
        out.append({
            "browse_id": r["browseId"],
            "title": r.get("title") or "",
            "artist": ", ".join(a.get("name", "") for a in (r.get("artists") or []))
                      or None,
            "year": r.get("year"),
            "thumbnail": thumbnail_url(r),
        })
    return out


def search_artists(query: str, limit: int = 4) -> list[dict]:
    res = _ask(lambda c: c.search(query, filter="artists", limit=limit))
    out = []
    for r in res:
        if not r.get("browseId"):
            continue
        out.append({
            "browse_id": r["browseId"],
            "title": r.get("artist") or r.get("title") or "",
            "subscribers": (f"{r['subscribers']} subscribers"
                            if r.get("subscribers") else None),
            "thumbnail": thumbnail_url(r),
        })
    return out


def search_playlists(query: str, limit: int = 6) -> list[dict]:
    """Public playlists: what people made (community) and what YouTube Music keeps
    (featured). Either can be opened and mirrored without signing in to anything."""
    out, seen = [], set()
    for flt in ("community_playlists", "featured_playlists"):
        try:
            res = _ask(lambda c: c.search(query, filter=flt, limit=limit))
        except Unavailable:
            if out:
                break
            raise
        for r in res:
            pid = playlist_id(r.get("browseId") or r.get("playlistId") or "")
            if not pid or pid in seen:
                continue
            seen.add(pid)
            count = r.get("itemCount")
            out.append({
                "playlist_id": pid,
                "title": r.get("title") or "",
                "author": r.get("author") or ("YouTube Music" if flt == "featured_playlists" else None),
                "count": int(re.sub(r"\D", "", str(count))) if count and re.sub(r"\D", "", str(count)) else None,
                "thumbnail": thumbnail_url(r),
            })
    return out[:limit]


def artist(browse_id: str) -> dict:
    """What YouTube Music knows about an act: its blurb and its related acts."""
    a = _ask(lambda c: c.get_artist(browse_id))
    return {"name": a.get("name"), "description": a.get("description"),
            "related": [r.get("title") for r in (a.get("related") or {}).get("results") or []
                        if r.get("title")]}


def album_tracks(browse_id: str) -> dict:
    """What is on a record, so one found in a search can be opened rather than guessed.

    Answers with the album's own details and its songs in the shape everything else
    here uses, so the same row draws a search hit and a track on a record.
    """
    data = _ask(lambda c: c.get_album(browse_id)) or {}
    tracks = []
    for t in data.get("tracks") or []:
        if not t.get("videoId"):
            continue
        tracks.append({
            "video_id": t["videoId"],
            "title": t.get("title") or "",
            "artists": [a.get("name") for a in (t.get("artists") or [])
                        if a.get("name")] or
                       [a.get("name") for a in (data.get("artists") or [])
                        if a.get("name")],
            "album": data.get("title"),
            "duration_ms": (t.get("duration_seconds") or 0) * 1000 or None,
            "raw": t,
        })
    return {
        "title": data.get("title") or "",
        "artist": ", ".join(a.get("name", "") for a in (data.get("artists") or []))
                  or None,
        "year": data.get("year"),
        "thumbnail": thumbnail_url(data),
        "tracks": tracks,
        # The record as a public playlist (OLAK5uy_…): what a mirror of it follows.
        "playlist_id": data.get("audioPlaylistId"),
    }


def oembed(video_id: str) -> dict | None:
    """A video's title and channel from YouTube's public oEmbed endpoint.

    The player API answers this server's datacenter address with "Sign in to confirm
    you're not a bot" for plenty of videos, and a search filed by songs never finds a
    plain upload, so both of song()'s ways in can come back empty for a video anybody
    can watch. oEmbed is a different door that the address is not turned away from.
    A "<artist> - Topic" channel is YouTube's own page for an artist: the artist is the
    name before the dash.
    """
    if not _VIDEO_ID.match(video_id or ""):
        return None
    import httpx

    try:
        r = httpx.get("https://www.youtube.com/oembed",
                      params={"format": "json",
                              "url": f"https://www.youtube.com/watch?v={video_id}"},
                      timeout=10, follow_redirects=True)
        if r.status_code != 200:
            return None
        d = r.json()
    except (httpx.HTTPError, ValueError):
        return None
    title = (d.get("title") or "").strip() if isinstance(d, dict) else ""
    if not title or title == video_id:
        return None
    author = (d.get("author_name") or "").strip()
    if author.endswith(" - Topic"):
        author = author[: -len(" - Topic")].strip()
    return {"video_id": video_id, "title": title, "artists": [author] if author else [],
            "album": None, "duration_ms": None,
            "raw": {"thumbnails": [{"url": d["thumbnail_url"]}] if d.get("thumbnail_url") else []}}


def song(video_id: str) -> dict | None:
    """What YouTube Music calls this video: a song, with its artists and album, or —
    where it is not filed as a song (a label's upload, a live set, a bootleg) — the
    video's own title and channel, which is all it says about itself. None only when
    YouTube says nothing at all. (It used to answer None for every video that is not a
    song, and the record was then named by its id, for good.)

    Raises Unavailable only when YouTube Music refused and oEmbed had nothing either."""
    refused: Unavailable | None = None
    try:
        res = _ask(lambda c: c.search(video_id, filter="songs", limit=1))
    except Unavailable as e:
        refused, res = e, []
    for r in res:
        if r.get("videoId") == video_id:
            return _flatten(r)
    try:
        v = video(video_id)
    except Unavailable as e:
        refused, v = refused or e, None
    if v and v.get("title"):
        return {"video_id": video_id, "title": v["title"], "artists": v.get("artists") or [],
                "album": None, "duration_ms": v.get("duration_ms"), "raw": v.get("raw") or {}}
    if o := oembed(video_id):
        return o
    if refused:
        raise refused
    return None


def watch_playlist(video_id: str, limit: int = 25) -> list[dict]:
    """The radio tail for a seed track. Unauthenticated; returns ~50 candidates."""
    data = _ask(lambda c: c.get_watch_playlist(video_id, limit=limit))
    out = []
    for t in data.get("tracks", []):
        if not t.get("videoId"):
            continue
        length = t.get("length")  # "4:09"
        ms = None
        if isinstance(length, str) and ":" in length:
            parts = [int(p) for p in length.split(":")]
            ms = (parts[0] * 60 + parts[1]) * 1000 if len(parts) == 2 else \
                 (parts[0] * 3600 + parts[1] * 60 + parts[2]) * 1000
        out.append({
            "video_id": t["videoId"],
            "title": t.get("title"),
            "artists": [a["name"] for a in (t.get("artists") or []) if a.get("name")],
            "album": (t.get("album") or {}).get("name") if isinstance(t.get("album"), dict) else None,
            "duration_ms": ms,
            "raw": {"radio_seed": video_id, "thumbnails": t.get("thumbnail") or []},
        })
    return out


_GOOGLE_SIZE = re.compile(r"=w\d+-h\d+")


def thumbnail_url(raw: dict, px: int = 300) -> str | None:
    """Album art from a search payload, asked for at a useful size.

    The stored URLs are 60 or 120px because that is what YouTube Music's own list
    needs; the dimensions live in the URL, so a bigger one costs nothing.
    """
    thumbs = (raw or {}).get("thumbnails") or []
    if not thumbs:
        return None
    best = max(thumbs, key=lambda t: (t.get("width") or 0))
    url = best.get("url")
    return _GOOGLE_SIZE.sub(f"=w{px}-h{px}", url) if url else None


def cover_for(raw: dict, video_id: str | None) -> str | None:
    """A picture for a hit, whatever came back with it: its own album art, else the
    video's still, which YouTube serves for every video there is. A search answer
    without thumbnails was a song drawn as a blank square in the crate."""
    return thumbnail_url(raw) or (f"https://i.ytimg.com/vi/{video_id}/hqdefault.jpg" if video_id else None)


# ---------------------------------------------------------------- one person's library
#
# Search needs nobody's permission; "my playlists" and "songs I liked" are the opposite.
# ytmusicapi takes the same headers a signed-in browser sends, which is what the app
# asks for and what is stored — so this is the one linked service where what is kept is
# a credential rather than a public name.
class NotAllowed(RuntimeError):
    """The stored sign-in no longer works — usually expired, sometimes revoked."""


_authed_clients: dict[str, object] = {}


# What a signed-in browser sends, for a sign-in that arrives as a bare cookie.
_HEADER_BLOCK = (
    "cookie: {cookie}\n"
    "user-agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/120.0 Safari/537.36\n"
    "origin: https://music.youtube.com\n"
    "x-goog-authuser: 0\n"
    "accept-language: en-US,en;q=0.9"
)


def normalise_paste(blob: str) -> str:
    """Take whatever somebody pasted and make it something ytmusicapi will accept.

    Three things end up in that box: a token from the device flow, the whole block of
    request headers copied out of the developer tools, and — far more often, because it
    is the only part anybody can find — the cookie on its own. The last one used to be
    rejected as malformed, which is a sign-in refused for being the wrong shape rather
    than for being wrong.
    """
    text = (blob or "").strip()
    if not text or '"refresh_token"' in text or "cookie:" in text.lower():
        return text
    # A cookie is name=value pairs separated by semicolons, and a YouTube one always
    # carries one of these. Anything else is left alone to fail on its own terms.
    if "=" in text and any(k in text for k in
                           ("SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID")):
        return _HEADER_BLOCK.format(cookie=" ".join(text.split()))
    return text


def _authed(auth: str):
    """A ytmusicapi client for one person's library, from pasted browser headers.

    A code sign-in never comes here: YouTube Music's internal API refuses those tokens,
    so they go to YouTube's public one instead (see `_data`).
    """
    key = hashlib.sha256(auth.encode()).hexdigest()
    client = _authed_clients.get(key)
    if client is None:
        from ytmusicapi import YTMusic
        try:
            client = YTMusic(auth)
        except Exception as e:
            raise NotAllowed(f"YouTube Music would not take that sign-in: {e}") from e
        _authed_clients[key] = client
    return client


class _Missing(Unavailable):
    """YouTube's public API does not know that playlist."""


def _data(what, auth: str, *args, cfg=None, **kwargs):
    """One call to YouTube's public API with a code sign-in, failing the way the rest
    of this module fails, so nothing above has to know which API answered."""
    from . import deps, ytdata

    client_id, client_secret, _ = oauth_client(cfg or deps.cfg())
    if not client_id or not client_secret:
        raise NotAllowed("This YouTube sign-in was made with a Google client the server "
                         "no longer has. Link YouTube again.")
    try:
        return what(auth, (client_id, client_secret), *args, **kwargs)
    except ytdata.Refused as e:
        raise NotAllowed(str(e)) from e
    except ytdata.Failed as e:
        if e.status == 404:
            raise _Missing(str(e)) from e
        raise Unavailable(str(e)) from e


def _is_token(auth: str | None) -> bool:
    from . import ytdata

    return ytdata.is_token(auth)


def forget_auth(auth: str) -> None:
    from . import ytdata

    _authed_clients.pop(hashlib.sha256(auth.encode()).hexdigest(), None)
    ytdata.forget(auth)


def playlist_id(text: str) -> str:
    """The id, from whatever somebody pasted — a link, a browse id, or the id itself."""
    value = (text or "").strip()
    if "list=" in value:
        value = value.split("list=", 1)[1].split("&", 1)[0]
    value = value.rstrip("/").rsplit("/", 1)[-1]
    return value[2:] if value.startswith("VL") else value


def _playlist_track(t: dict) -> dict | None:
    """One track from a playlist listing, in the shape a mirror expects.

    A YouTube Music item carries the video id, which is exactly what the library keys
    on — so nothing here has to be matched or guessed at.
    """
    video_id = t.get("videoId")
    if not video_id:
        return None                          # unavailable where you are, or taken down
    album = t.get("album")
    seconds = t.get("duration_seconds")
    return {
        "remote_id": video_id,
        "video_id": video_id,
        "title": (t.get("title") or "").strip(),
        "artists": [a["name"] for a in (t.get("artists") or []) if a.get("name")],
        "album": album.get("name") if isinstance(album, dict) else album,
        "duration_ms": int(seconds) * 1000 if seconds else None,
        "raw": {"videoId": video_id},
    }


def account_name(auth: str) -> str:
    """Whose library this is, for the screen that lists linked accounts."""
    if _is_token(auth):
        from . import ytdata
        try:
            return _data(ytdata.account_name, auth)
        except NotAllowed:
            raise
        except Exception:
            return "YouTube Music"
    try:
        info = _authed(auth).get_account_info()
        return (info or {}).get("accountName") or "YouTube Music"
    except NotAllowed:
        raise
    except Exception:
        # Not every sign-in exposes the account card; being able to read the library is
        # the thing that matters, and that is checked separately.
        return "YouTube Music"


class CannotReadLibrary(RuntimeError):
    """The sign-in is real and YouTube Music will not serve a library to it.

    A code sign-in sent to YouTube Music's internal API gets "Request contains an
    invalid argument" on every library call: that API serves libraries only to its own
    apps' sign-ins. Code sign-ins now go to YouTube's public API instead, so this is
    only ever a pasted sign-in that YouTube Music took and then refused.
    """


CANNOT_READ = (
    "This YouTube sign-in cannot read your library. Link YouTube again — signing "
    "in with a code is the way that lasts."
)


def check_library_access(auth: str, cfg=None) -> None:
    """Ask for one playlist, to find out whether this sign-in can read anything.

    Done at the moment somebody links rather than the first time they tap the list: a
    credential that cannot work is worse stored than refused, because every screen
    after it says "internal server error" and none of them say why.
    """
    if _is_token(auth):
        from . import ytdata
        _data(ytdata.check, auth, cfg=cfg)
        return
    try:
        _authed(auth).get_library_playlists(limit=1)
    except NotAllowed:
        raise
    except Exception as e:                        # noqa: BLE001
        if "invalid argument" in str(e).lower() or "400" in str(e):
            raise CannotReadLibrary(CANNOT_READ) from e
        raise Unavailable(f"YouTube Music would not answer: {e}") from e


def library_playlists(auth: str, limit: int = 200) -> list[dict]:
    """The playlists in somebody's library, with Liked Songs first."""
    liked = {"remote_id": LIKED, "name": "Liked Songs", "count": None, "owner": "you",
             "image": None}
    if _is_token(auth):
        from . import ytdata
        return [liked, *_data(ytdata.playlists, auth, limit=limit)]
    try:
        rows = _authed(auth).get_library_playlists(limit=limit) or []
    except NotAllowed:
        raise
    except Exception as e:
        if "invalid argument" in str(e).lower() or "400" in str(e):
            raise CannotReadLibrary(CANNOT_READ) from e
        raise Unavailable(f"YouTube Music would not list your playlists: {e}") from e

    out = [liked]
    for row in rows:
        pid = row.get("playlistId")
        if not pid or pid == "LM":
            continue                          # Liked Songs is already at the top
        thumbs = row.get("thumbnails") or []
        out.append({
            "remote_id": pid,
            "name": (row.get("title") or "Untitled").strip(),
            "count": row.get("count"),
            "owner": (row.get("author") or [{}])[0].get("name")
            if isinstance(row.get("author"), list) else row.get("author"),
            "image": thumbs[-1]["url"] if thumbs else None,
        })
    return out


LIKED = "liked-songs"


def liked_songs(auth: str, limit: int = 5000) -> list[dict]:
    if _is_token(auth):
        from . import ytdata
        return _data(ytdata.liked_songs, auth, limit=limit)
    try:
        data = _authed(auth).get_liked_songs(limit=limit) or {}
    except NotAllowed:
        raise
    except Exception as e:
        raise Unavailable(f"YouTube Music would not list your liked songs: {e}") from e
    return [t for t in (_playlist_track(x) for x in data.get("tracks") or []) if t]


def playlist_tracks(remote_id: str, auth: str | None = None,
                    limit: int = 2000) -> list[dict]:
    """Everything in one playlist. Public ones need no sign-in at all."""
    if remote_id == LIKED:
        if not auth:
            raise NotAllowed("Liked Songs is private: link YouTube Music first.")
        return liked_songs(auth, limit=limit)

    pid = playlist_id(remote_id)
    if _is_token(auth):
        from . import ytdata
        try:
            return _data(ytdata.playlist_tracks, auth, pid, limit=limit)
        except _Missing:
            # A mix or a chart only YouTube Music knows: public, so ask it without
            # the sign-in rather than give up.
            auth = None
    client = _authed(auth) if auth else None
    try:
        data = (client.get_playlist(pid, limit=limit) if client
                else _ask(lambda c: c.get_playlist(pid, limit=limit))) or {}
    except NotAllowed:
        raise
    except Unavailable:
        raise
    except Exception as e:
        raise Unavailable(f"YouTube Music would not open that playlist: {e}") from e
    return [t for t in (_playlist_track(x) for x in data.get("tracks") or []) if t]


def playlist_name(remote_id: str, auth: str | None = None) -> str:
    if remote_id == LIKED:
        return "Liked Songs"
    pid = playlist_id(remote_id)
    if _is_token(auth):
        from . import ytdata
        try:
            name = _data(ytdata.playlist_name, auth, pid)
            if name:
                return name.strip()
        except Exception:                         # noqa: BLE001 — the public way may know
            pass
        auth = None
    try:
        client = _authed(auth) if auth else None
        data = (client.get_playlist(pid, limit=1) if client
                else _ask(lambda c: c.get_playlist(pid, limit=1))) or {}
        return (data.get("title") or "").strip() or pid
    except Exception:
        return pid


# ---------------------------------------------------------------- signing in properly
#
# Google will not let anybody sign in inside an embedded browser — a WebView that opens
# accounts.google.com is told "this browser or app may not be secure", and no user agent
# gets around it, because that is the point of the check. The way in that Google *does*
# support for something without a browser of its own is the device flow: the app shows a
# short code, the person types it into google.com/device in whatever browser they
# already trust, and the token comes back here. It also lasts, where a copied cookie
# expires. The token is read with YouTube's public API (ytdata.py), because YouTube
# Music's internal one refuses it.
#
# It needs an OAuth client of type "TV and Limited Input" from the Google Cloud console,
# in a project with "YouTube Data API v3" enabled, named in muse.toml:
#
#     [ytmusic]
#     client_id = "….apps.googleusercontent.com"
#     client_secret = "…"
class NotConfigured(RuntimeError):
    """No OAuth client is set up, so the device flow cannot be offered."""


# Where an admin's pasted client is kept. The file is the other way in and stays
# authoritative: a server whose muse.toml names a client does not have to be told again
# through a screen.
CLIENT_ID_KEY = "ytmusic.client_id"
CLIENT_SECRET_KEY = "ytmusic.client_secret"


def _stored(key: str) -> str | None:
    try:
        row = db.one("select value from settings where key=%s", (key,))
    except Exception:                             # noqa: BLE001 — no database, no value
        return None
    return (row or {}).get("value") or None


def oauth_client(cfg) -> tuple[str | None, str | None, str | None]:
    """The OAuth client this server signs people in with, and where it came from."""
    from_file = (cfg.ytmusic or {}) if cfg else {}
    if from_file.get("client_id") and from_file.get("client_secret"):
        return from_file["client_id"], from_file["client_secret"], "config"
    stored_id, stored_secret = _stored(CLIENT_ID_KEY), _stored(CLIENT_SECRET_KEY)
    if stored_id and stored_secret:
        return stored_id, stored_secret, "settings"
    return None, None, None


def remember_oauth_client(client_id: str, client_secret: str) -> None:
    """Keep an admin's client, so nobody has to edit a file on the box to sign in."""
    for key, value in ((CLIENT_ID_KEY, client_id), (CLIENT_SECRET_KEY, client_secret)):
        db.run(
            """insert into settings(key, value, set_at) values(%s, %s, now())
                 on conflict (key) do update set value=excluded.value, set_at=now()""",
            (key, value))


def forget_oauth_client() -> None:
    db.run("delete from settings where key in (%s, %s)",
           (CLIENT_ID_KEY, CLIENT_SECRET_KEY))


def _oauth(cfg) -> tuple[str, str]:
    client_id, client_secret, _ = oauth_client(cfg)
    if not client_id or not client_secret:
        raise NotConfigured(
            "This server has no YouTube OAuth client set up, so signing in has to be "
            "done by pasting the headers from a browser.")
    return client_id, client_secret


def check_oauth_client(client_id: str, client_secret: str) -> None:
    """Ask Google whether this client can start a device sign-in at all.

    The cheapest true test there is: getting a code is the first half of the flow, and
    a client Google will not issue a code for is a client nobody can sign in with. The
    code is thrown away — it expires on its own in half an hour.
    """
    from . import ytdata

    try:
        ytdata.start(client_id)
    except Exception as e:                        # noqa: BLE001
        raise NotAllowed(str(e))


def oauth_configured(cfg) -> bool:
    try:
        _oauth(cfg)
        return True
    except NotConfigured:
        return False


def oauth_start(cfg) -> dict:
    """Ask Google for a code to read out. First half of the device flow."""
    from . import ytdata

    client_id, _ = _oauth(cfg)
    try:
        code = ytdata.start(client_id)
    except ytdata.Refused as e:
        raise NotAllowed(str(e)) from e
    return {
        "device_code": code["device_code"],
        "user_code": code["user_code"],
        "url": code.get("verification_url") or "https://google.com/device",
        "interval": code.get("interval", 5),
        "expires_in": code.get("expires_in", 1800),
    }


def oauth_finish(cfg, device_code: str) -> str:
    """Turn the code into a sign-in, once the person has typed it in.

    Answers with the blob to store. Raises NotAllowed while they have not finished —
    which is not an error, just "not yet".
    """
    from . import ytdata

    client_id, client_secret = _oauth(cfg)
    try:
        return ytdata.stored(ytdata.finish(client_id, client_secret, device_code))
    except ytdata.Refused as e:
        raise NotAllowed(str(e)) from e
