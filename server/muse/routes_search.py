"""One search, one list, whatever it is and wherever it lives.

The old /search stays: it is what an older app asks, and it answers in the shape that
app expects. These are the new ones — the merged list, and the two things a row in it
needs to be able to open: what is on a record, and what an artist has.
"""
from __future__ import annotations

import json
import re

from fastapi import APIRouter, Depends, HTTPException

from . import catalog, db, jobs, match, recommend, search, spotify, ytm
from .deps import cfg, current_user

# As many songs at a time as one record or list holds.
LINE_UP = 200

router = APIRouter(prefix="/search")


@router.get("/everything")
def everything(q: str, where: str = "all", kind: str = "all", lyrics: bool = False,
               limit: int = 30, user: dict = Depends(current_user)):
    """Songs, records and artists from every service at once, ranked together.

    `where` narrows it to one service, `kind` to one sort of thing, and `lyrics` asks
    the question the other way round: not what is this called, but what are the words.
    """
    if where not in ("all",) + search.PLACES:
        raise HTTPException(400, f"{where} is not somewhere this can look")
    if kind not in ("all",) + search.KINDS:
        raise HTTPException(400, f"{kind} is not a kind of thing this can find")
    return search.everything(cfg(), user["id"], q, where=where, kind=kind,
                             lyrics=lyrics, limit=min(limit, 60))


@router.get("/album")
def album(place: str, id: str, kind: str = "album", user: dict = Depends(current_user)):
    """What is on a record or a public playlist, each song with what this house has of it."""
    found = _album(place, id, kind, user)
    search.ours(user["id"], found["tracks"])
    return found


@router.get("/tube")
def tube(user: dict = Depends(current_user)):
    """Which of YouTube's own apps a player here should ask it as, when what the player
    was built with no longer works: a file on the box rather than a new build of the app.
    Empty: what it was built with is fine."""
    path = cfg().data_dir / "tube-client.json"
    try:
        client = json.loads(path.read_text())
    except (OSError, ValueError):
        return {"client": None}
    return {"client": client if isinstance(client, dict) else None}


@router.get("/videos")
def videos(tracks: str, user: dict = Depends(current_user)):
    """Which YouTube video each of these songs would be fetched from, for a player that can
    play one straight from there while the house does not have it yet. Songs the house has,
    and ones that come from somewhere else, are left out."""
    ids = [int(x) for x in tracks.split(",") if x.strip().isdigit()][:LINE_UP]
    rows = db.all_("select id from tracks where id = any(%s) and state = 'pending'", (ids,))
    out = {}
    for r in rows:
        src = jobs.best_source(r["id"])
        if src and src["provider"] == "ytmusic":
            out[str(r["id"])] = src["provider_id"]
    return {"videos": out}


def _album(place: str, id: str, kind: str, user: dict) -> dict:
    """What is on a record (or a public playlist) somebody found, before any of it is
    added.

    A row for an album that cannot be opened is a row that does nothing, and adding a
    whole record one song at a time out of a song search is the thing this is for.
    `kind=playlist` opens a list instead: a YouTube Music playlist, a SoundCloud set;
    a Bandcamp record is opened by its page's address.
    """
    if place == "ytmusic" and kind == "playlist":
        try:
            items = ytm.playlist_tracks(id, limit=500)
            name = ytm.playlist_name(id)
        except (ytm.Unavailable, ytm.NotAllowed) as e:
            raise HTTPException(502, str(e))
        have = {t["provider_id"] for t in _known("ytmusic")}
        return {"title": name, "artist": None, "year": None, "cover_url": None,
                "tracks": [{
                    "kind": "song", "place": "ytmusic", "id": t["video_id"],
                    "title": t["title"], "subtitle": ", ".join(t["artists"]) or "",
                    "album": t.get("album"), "duration_ms": t.get("duration_ms"),
                    "known": t["video_id"] in have,
                    "track": _house_track(t["video_id"], have),
                } for t in items]}
    if place == "soundcloud":
        from . import linked
        try:
            items = linked._soundcloud_items(id, limit=500)
        except linked.LinkError as e:
            raise HTTPException(502, str(e))
        return {"title": id.rsplit("/", 1)[-1].replace("-", " "),
                "artist": id.split("/", 1)[0], "year": None, "cover_url": None,
                "tracks": [_source_row("soundcloud", t["source"]["provider_id"], t,
                                       t["source"].get("url")) for t in items]}
    if place == "bandcamp":
        from . import sources
        if sources.provider_for_url(id) != "bandcamp":
            raise HTTPException(400, "a Bandcamp album's address")
        try:
            tracks = sources.bandcamp_tracks(id)
        except sources.SourceError as e:
            raise HTTPException(502, str(e))
        rows = []
        for t in tracks:
            row = _source_row("bandcamp", t["provider_id"], t, t["url"])
            if not t["streamable"]:
                row["unavailable"] = "only if bought"
            rows.append(row)
        return {"title": tracks[0]["album"] if tracks else "",
                "artist": (tracks[0]["artists"] or [None])[0] if tracks else None,
                "year": None, "cover_url": None, "tracks": rows}
    if place == "ytmusic":
        try:
            found = ytm.album_tracks(id)
        except ytm.Unavailable as e:
            raise HTTPException(502, str(e))
        have = {t["provider_id"] for t in _known("ytmusic")}
        return {
            "title": found["title"], "artist": found["artist"], "year": found["year"],
            "cover_url": search._art(found["thumbnail"]),
            "tracks": [{
                "kind": "song", "place": "ytmusic", "id": t["video_id"],
                "title": t["title"],
                "subtitle": ", ".join(t["artists"]) or found["artist"] or "",
                "duration_ms": t["duration_ms"],
                "cover_url": search._art(found["thumbnail"]),
                "known": t["video_id"] in have,
                "track": _house_track(t["video_id"], have),
            } for t in found["tracks"]],
        }
    if place == "spotify":
        if not spotify.account(user["id"]):
            raise HTTPException(409, "Spotify is not linked to this account")
        data = spotify._get(cfg(), user["id"], f"/albums/{id}")
        images = data.get("images") or []
        cover = search._art(images[0]["url"] if images else None)
        return {
            "title": data.get("name"), "year": (data.get("release_date") or "")[:4],
            "artist": ", ".join(a["name"] for a in (data.get("artists") or [])),
            "cover_url": cover,
            "tracks": [{
                "kind": "song", "place": "spotify", "id": t["id"],
                "title": t.get("name") or "",
                "subtitle": ", ".join(a["name"] for a in (t.get("artists") or [])),
                "duration_ms": t.get("duration_ms"),
                "cover_url": cover,
                "known": False,
            } for t in ((data.get("tracks") or {}).get("items") or [])],
        }
    raise HTTPException(400, f"{place} albums cannot be opened yet")


def _house_track(video_id: str, have: set[str]) -> dict | None:
    """The house's own row for a song on a found list, when the house has it: the app
    draws it as the library's song — fetched or not, and how far along — rather than as
    a stranger's search hit that says nothing about whether it is here. Looked up only
    for the ones known to be here, so a long list of new songs costs nothing."""
    if video_id not in have:
        return None
    found = catalog.find_by_video_id(video_id)
    return catalog.public(found) if found else None


def _source_row(place: str, provider_id: str, t: dict, url: str | None) -> dict:
    """One song of a SoundCloud set or a Bandcamp record, as a search row."""
    found = catalog.find_by_provider(place, provider_id)
    return {
        "kind": "song", "place": place, "id": provider_id,
        "title": t.get("title") or "", "subtitle": ", ".join(t.get("artists") or []),
        "album": t.get("album"), "duration_ms": t.get("duration_ms"), "url": url,
        "track": catalog.public(found) if found else None, "known": found is not None,
    }


@router.post("/take")
def take(body: dict, user: dict = Depends(current_user)):
    """A whole list somebody found, as a playlist of this person's: mirrored the way a
    linked service's playlists are (the house's mirror job lists it and queues its
    songs), so a big set does not hold the request open. Public lists only — none of
    these needs an account linked.
    """
    place, ident = body.get("place"), str(body.get("id") or "")
    kind = body.get("kind") or "playlist"
    name = (body.get("title") or "").strip() or None
    if not place or not ident:
        raise HTTPException(400, "place and id required")
    from . import jobs, sources

    if place == "soundcloud":
        provider, remote = "soundcloud", ident.strip("/")
    elif place == "bandcamp":
        if sources.provider_for_url(ident) != "bandcamp":
            raise HTTPException(400, "a Bandcamp album's address")
        provider, remote = "bandcamp", ident
    elif place == "ytmusic" and kind == "playlist":
        provider, remote = "youtube", ytm.playlist_id(ident)
    elif place == "ytmusic" and kind == "album":
        try:
            found = ytm.album_tracks(ident)
        except ytm.Unavailable as e:
            raise HTTPException(502, str(e))
        if not found.get("playlist_id"):
            raise HTTPException(404, "YouTube Music has no playlist for that record")
        provider, remote = "youtube", found["playlist_id"]
        name = name or found.get("title")
    else:
        raise HTTPException(400, f"{place} lists cannot be taken")
    jobs.enqueue("mirror", {"provider": provider, "user_id": user["id"],
                            "remote_id": remote, "name": name or remote,
                            "image": body.get("image")})
    return {"queued": True, "provider": provider, "remote_id": remote, "name": name or remote}


def _known(provider: str) -> list[dict]:
    from . import db

    return db.all_("select provider_id from track_sources where provider=%s",
                   (provider,))


@router.post("/add")
def add(body: dict, user: dict = Depends(current_user)):
    """Take a row from the list, whatever service it is from.

    One way in for all of them. A YouTube id is queued as itself; a Spotify one is
    looked for by name, because a Spotify track id is not something this server can
    ever download — the same matching a mirrored Spotify playlist already uses.
    """
    place, ident = body.get("place"), str(body.get("id") or "")
    title, artist = body.get("title") or "", body.get("subtitle") or ""
    if not place or not ident:
        raise HTTPException(400, "place and id required")

    if place == "library":
        track = catalog.track_row(int(ident))
        if not track:
            raise HTTPException(404, "no such track")
        catalog.remember(user["id"], track["id"])
        return catalog.public(track)

    if place in ("soundcloud", "bandcamp"):
        from .routes_sources import resolve as resolve_source

        return resolve_source(
            {"provider": place, "provider_id": ident, "title": title,
             "artists": [a.strip() for a in artist.split(",") if a.strip()],
             "album": body.get("album"), "duration_ms": body.get("duration_ms"),
             "url": body.get("url")},
            user)

    if place == "spotify":
        # Spotify cannot be downloaded from, so what is actually added is the same song
        # found on YouTube Music — and *found* is the word that matters. It used to
        # take the first hit for "title artist" and queue it, which for anything the
        # search is bad at is a stranger's song with the right row on the screen: a
        # German punk record came back as an American folk song of nearly the same
        # name, and nothing anywhere said so. So the hit has to be recognisably the
        # song that was asked for, judged the same way an imported playlist's tracks
        # are, and when nothing clears that bar the honest answer is that it was not
        # found.
        artists = [a.strip() for a in artist.split(",") if a.strip()]
        try:
            hits = ytm.search_songs(f"{title} {artists[0] if artists else ''}".strip(),
                                    limit=8)
        except ytm.Unavailable as e:
            raise HTTPException(503, f"YouTube would not answer just now: {e}")
        want = {"title": title, "artists": artists,
                "duration_ms": body.get("duration_ms")}
        found, confidence, how = match.best(want, hits)
        if not found or confidence < match.AUTO_ACCEPT:
            # Named whatever it was, even when it scored too low to be handed back by
            # best(): "nothing was added" is an answer, and "nothing was added, the
            # closest thing was this" is one somebody can act on.
            closest = max(hits, key=lambda h: match.score(want, h)[0], default=None)
            near = (f" The closest was “{closest['title']}” by "
                    f"{', '.join(closest['artists']) or 'somebody else'}."
                    if closest else "")
            raise HTTPException(
                404,
                f"“{title}” by {artists[0] if artists else 'that artist'} is not on "
                f"YouTube Music under a name this could recognise, so nothing was "
                f"added rather than the wrong thing.{near}")
        return _take(user, found["video_id"], found)

    if place == "ytmusic":
        return _take(user, ident, None)

    if place == "youtube":
        # An ordinary video, kept as its sound. It is fetched exactly as a song is —
        # the id is a YouTube id either way — but it has no song's metadata to look up,
        # so what it is called is what the video is called and who it is by is the
        # channel, until somebody edits it.
        try:
            meta = ytm.video(ident)
        except ytm.Unavailable:
            meta = None
        meta = meta or {
            "video_id": ident, "title": title or ident,
            "artists": [a for a in [artist.split(" · ")[0].strip()] if a],
            "album": None, "duration_ms": body.get("duration_ms"), "raw": {}}
        return _take(user, ident, meta)

    raise HTTPException(400, f"{place} is not somewhere a song can be taken from")


@router.post("/line-up")
def line_up(body: dict, user: dict = Depends(current_user)):
    """Songs found elsewhere about to be played or queued: the house's record of each, in
    the order asked, or why there is none.

    /add is somebody taking a song, so it is theirs from then on, and it is looked up on
    the way. This is a player that needs numbers for a queue, now: nothing is asked of
    anybody (the app sends what its search said of the song), and nothing joins the
    library. What is heard does that (schema.sql).
    """
    items = body.get("items")
    if not isinstance(items, list) or not items:
        raise HTTPException(400, "items required")
    if len(items) > LINE_UP:
        raise HTTPException(400, f"{LINE_UP} songs at a time")
    out = []
    for hit in items:
        try:
            out.append({"track": _line_up(user, hit), "why": None})
        except HTTPException as e:
            out.append({"track": None, "why": str(e.detail)})
    return {"items": out}


def _line_up(user: dict, hit) -> dict:
    hit = hit if isinstance(hit, dict) else {}
    place, ident = hit.get("place"), str(hit.get("id") or "")
    title = str(hit.get("title") or "").strip()
    if place not in ("ytmusic", "youtube"):
        # The rest have to be asked where the song is.
        return add(hit, user)
    if not re.fullmatch(r"[A-Za-z0-9_-]{11}", ident) or not title:
        raise HTTPException(400, "a video's id and its title")
    cached = catalog.find_by_video_id(ident)
    if cached:
        if cached["state"] == "failed":
            cached = catalog.retry(cached["id"], ident)
        return catalog.public(cached)
    who = str(hit.get("subtitle") or "").split(" · ")[0]
    ms = hit.get("duration_ms")
    made = catalog.create_from_ytm(
        {"video_id": ident, "title": title,
         "artists": [a.strip() for a in who.split(",") if a.strip()],
         "album": hit.get("album") or None,
         "duration_ms": int(ms) if isinstance(ms, (int, float)) else None, "raw": {}},
        discovered_via=catalog.VIA_USER)
    return catalog.public(made)


def _take(user: dict, video_id: str, meta: dict | None):
    """Queue a YouTube id, or hand back what is already here for it."""
    from . import jobs

    cached = catalog.find_by_video_id(video_id)
    if cached:
        if cached["state"] == "failed":
            cached = catalog.retry(cached["id"], video_id)
        elif cached["state"] != "ready":
            jobs.promote(cached["id"])
        catalog.remember(user["id"], cached["id"])
        return catalog.public(cached)

    if meta is None:
        try:
            meta = ytm.song(video_id)
        except ytm.Unavailable:
            meta = None
    meta = meta or {"video_id": video_id, "title": video_id, "artists": [],
                    "album": None, "duration_ms": None, "raw": {}}
    meta["video_id"] = video_id
    created = catalog.create_from_ytm(meta, discovered_via=catalog.VIA_USER)
    catalog.remember(user["id"], created["id"])
    return catalog.public(created)


@router.get("/similar")
def similar(tracks: str, limit: int = 12, user: dict = Depends(current_user)):
    """Songs not in the library that belong beside [tracks] — what an app from before
    /recommend asks. Answered by it now (only what is not already yours and here), in
    the shape of a search's remote hit with `seed` naming the song it came from; a song
    somebody else here has is offered by its YouTube Music id like any other."""
    ids = [int(x) for x in tracks.split(",") if x.strip().isdigit()][:12]
    if not ids:
        raise HTTPException(400, "tracks: a few track ids, comma-separated")
    picks = recommend.recommend(user["id"], {i: 1.0 for i in ids}, limit=max(1, min(limit, 40)),
                                only="new", exclude=set(ids))
    recommend.log_impressions(user["id"], "similar", picks)
    seeds = db.all_("select id, title from tracks where id = any(%s)", (ids,))
    named = {s["id"]: {"id": s["id"], "title": s["title"]} for s in seeds}
    out = []
    for p in picks:
        if p.where not in ("house", "new"):
            continue  # already in this person's library
        shown = recommend.public(p)
        if "hit" in shown:
            hit = shown["hit"]
        elif p.row.get("provider_id"):
            t = shown["track"]
            hit = {"video_id": p.row["provider_id"], "title": t["title"],
                   "artists": t["artists"], "album": t["album"],
                   "duration_ms": t["duration_ms"], "known": True,
                   "cover_url": t["cover_url"]}
        else:
            continue
        out.append({**hit, "seed": named.get(p.seed)})
    return {"similar": out, "seeds": [{"id": s["id"], "title": s["title"]} for s in seeds]}
