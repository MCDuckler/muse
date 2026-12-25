"""The linked services as one: what each is, how it goes, and what is kept there.

Under /linked because the proxy in front passes paths it knows, and this is one of them.
"""
from __future__ import annotations

from fastapi import APIRouter, Body, Depends, HTTPException

from . import (db, follows as house_follows, outbox, routes_follows, routes_linked,
               routes_spotify, services, spotify)
from .deps import cfg, current_user

router = APIRouter(prefix="/linked/all", tags=["services"])


@router.get("")
def everything(user: dict = Depends(current_user)):
    """One row to a service, linked or not: the Services page, from one request."""
    me = user["id"]
    here = {r["kind"]: r for r in db.all_(
        """select kind, count(*) as lists, max(last_synced_at) as synced_at,
                  count(last_error) as troubled
             from playlists where owner_id=%s and remote_id is not null group by kind""", (me,))}
    state = {r["provider"]: r for r in db.all_(
        "select provider, checked_at, error from service_state where user_id=%s", (me,))}
    try:
        spotify._app(cfg())
        configured = True
    except spotify.NotConfigured:
        configured = False

    def row(provider: str, label: str, account: dict | None, **more) -> dict:
        h, s = here.get(provider) or {}, state.get(provider) or {}
        return {"provider": provider, "label": label, "linked": account is not None,
                "name": (account or {}).get("display_name") or (account or {}).get("handle"),
                "lists_here": h.get("lists", 0), "troubled": h.get("troubled", 0),
                "checked_at": s.get("checked_at") or h.get("synced_at"),
                "error": s.get("error"), **more}

    sp = spotify.account(me)
    out = [row("spotify", "Spotify", sp, sign_in="browser", configured=configured,
               hint="Sign in with your browser",
               # Whether it keeps itself in step, or is read when somebody asks.
               keeps_up=True,
               needs_relink=bool(sp and sp["needs_relink"]),
               ends_at=(sp or {}).get("ends_at"),
               writing=outbox.state(me) if sp else None)]
    for a in routes_linked.list_accounts(user)["accounts"]:
        out.append(row(a["provider"], a["label"], a.get("linked"), sign_in=a.get("sign_in"),
                       configured=True, hint=a.get("hint"), keeps_up=True,
                       needs_relink=False, ends_at=None))
    return {"items": out}


@router.post("/check")
def check_now(user: dict = Depends(current_user)):
    """Look now. An app says this when it is opened; asked again at once, nothing."""
    return {"checking": services.ask(user["id"])}


@router.get("/lists")
def not_opened(user: dict = Depends(current_user)):
    """The playlists over there that are not one of this library's yet, to be shown among
    those that are. Opening one makes it so."""
    return {"items": [
        {**r, "label": services.LABELS[r["provider"]]} for r in db.all_(
            """select s.provider, s.remote_id, s.name, s.owner, s.mine, s.collaborative,
                      s.count, s.image
                 from service_lists s
                where s.user_id=%s and not s.gone
                  -- (every SoundCloud profile has its reposts, mostly none)
                  and (s.provider='spotify' or s.count is distinct from 0)
                  and not exists (select 1 from playlists p where p.owner_id=s.user_id
                                     and p.kind=s.provider and p.remote_id=s.remote_id)
                order by s.pos, lower(s.name)""", (user["id"],))]}


@router.post("/open")
def open_list(body: dict = Body(...), user: dict = Depends(current_user)):
    """Make a list over there one of this library's. Its songs are listed at once: the ones
    known here can be played, the rest are looked for."""
    remote_id = body.get("remote_id")
    row = db.one("""select * from service_lists where user_id=%s and provider=%s
                       and remote_id=%s and not gone""",
                 (user["id"], body.get("provider") or "spotify", remote_id))
    if not row:
        raise HTTPException(404, "no such list on that service")
    if row["provider"] != "spotify":
        return {"playlist_id": routes_linked.open_list(user["id"], dict(row))}
    try:
        return {"playlist_id": routes_spotify.open_list(user["id"], dict(row))}
    except Exception as e:  # noqa: BLE001
        raise routes_spotify._fail(e)


@router.get("/albums")
def albums(user: dict = Depends(current_user)):
    """The records saved over there, the last saved first."""
    return {"items": db.all_(
        """select a.provider, a.remote_id, a.title, a.artists, a.cover, a.release_date,
                  a.tracks, a.added_at,
                  exists (select 1 from library_items li join tracks t on t.id=li.track_id
                           where li.user_id=a.user_id and lower(t.album)=lower(a.title)
                             and lower(t.artists[1])=lower(a.artists[1])) as in_library
             from service_albums a where a.user_id=%s
            order by a.added_at desc nulls last, lower(a.title)""", (user["id"],))}


@router.get("/follows")
def follows(user: dict = Depends(current_user)):
    """Everybody this person follows, here or on a service, each once: by name, since that
    is all the services agree on. `on` says where."""
    by: dict[str, dict] = {}
    for r in db.all_(
            """select artist_key(name) as k, provider, remote_id, name, image, true as here
                 from artist_follows where user_id=%s
               union all
               select artist_key(name), provider, remote_id, name, image, false
                 from service_follows where user_id=%s
                order by here desc, name""", (user["id"], user["id"])):
        a = by.setdefault(r["k"] or r["name"], {"name": r["name"], "image": None,
                                                "here": False, "on": []})
        a["image"] = a["image"] or r["image"]
        a["here"] = a["here"] or r["here"]
        a["on"].append({"provider": r["provider"], "remote_id": r["remote_id"],
                        "here": r["here"]})
    return {"items": sorted(by.values(), key=lambda a: a["name"].lower())}


# ----------------------------------------------------------------- changing things there
@router.get("/writing/preview")
def writing_preview(user: dict = Depends(current_user)):
    """What allowing changes on Spotify means for this person, before they do."""
    me = user["id"]
    n = db.one("""select count(*) filter (where s.mine or s.collaborative) as lists,
                         count(*) filter (where p.id is not null
                                            and (s.mine or s.collaborative)) as opened
                    from service_lists s
                    left join playlists p on p.owner_id=s.user_id and p.kind='spotify'
                                         and p.remote_id=s.remote_id
                   where s.user_id=%s and s.provider='spotify' and not s.gone
                     and s.remote_id <> %s""", (me, spotify.LIKED))
    return {**outbox.state(me), "lists": n["lists"], "lists_here": n["opened"],
            # Nothing is sent by turning it on: only what is changed from then on.
            "changes_now": 0}


@router.post("/writing")
def set_writing(body: dict = Body(...), user: dict = Depends(current_user)):
    """`{"on": true}`. Allowing it needs Spotify's own yes first: without it, 409, and the
    way there is /spotify/authorize?write=1."""
    to = bool(body.get("on"))
    if to and not spotify.can_write(user["id"]):
        raise HTTPException(409, "Spotify has to allow changes first: link it again.")
    outbox.turn(user["id"], to)
    return outbox.state(user["id"])


@router.post("/writing/held")
def held(body: dict = Body(...), user: dict = Depends(current_user)):
    """Many songs taken off at once wait for this: `{"send": true}`, or false to put them
    back here."""
    n = outbox.release(user["id"], bool(body.get("send")))
    return {"steps": n, **outbox.state(user["id"])}


@router.post("/writing/hearts")
def send_hearts(user: dict = Depends(current_user)):
    """The hearts given here before changes were allowed, liked over there too."""
    if not outbox.on(user["id"]):
        raise HTTPException(409, "Changes on Spotify are not allowed yet.")
    ids = outbox.hearts_unsent(user["id"])
    for t in ids:
        outbox.note(user["id"], "like", track_id=t)
    return {"queued": len(ids)}


@router.get("/writing/log")
def writing_log(limit: int = 100, user: dict = Depends(current_user)):
    return {"items": outbox.log_of(user["id"], max(1, limit))}


@router.post("/writing/log/{op_id}/undo")
def undo(op_id: int, user: dict = Depends(current_user)):
    if not outbox.undo(user["id"], op_id):
        raise HTTPException(409, "That one cannot be taken back.")
    return {"undone": op_id}


def _mine(playlist_id: int, user: dict) -> dict:
    row = db.one("select * from playlists where id=%s and owner_id=%s",
                 (playlist_id, user["id"]))
    if not row:
        raise HTTPException(404, "no such playlist")
    return row


@router.get("/keep/{playlist_id}")
def keep_plan(playlist_id: int, user: dict = Depends(current_user)):
    _mine(playlist_id, user)
    return outbox.keep_plan(user["id"], playlist_id)


@router.post("/keep/{playlist_id}")
def keep(playlist_id: int, user: dict = Depends(current_user)):
    """Keep a list made here on Spotify as well, as a private playlist there."""
    if _mine(playlist_id, user)["kind"] != "local":
        raise HTTPException(409, "Only a playlist made here can be kept on Spotify as well.")
    if not outbox.on(user["id"]):
        raise HTTPException(409, "Changes on Spotify are not allowed yet.")
    outbox.keep(user["id"], playlist_id)
    return {"keeping": True}


@router.delete("/keep/{playlist_id}")
def let_go(playlist_id: int, there: bool = False, user: dict = Depends(current_user)):
    """The two go their own ways. `there` deletes the one on Spotify."""
    row = _mine(playlist_id, user)
    if not row.get("born_here"):
        raise HTTPException(409, "That playlist was not made here.")
    outbox.let_go(user["id"], row, delete=there)
    return {"keeping": False}


@router.post("/follow")
def follow(body: dict = Body(...), user: dict = Depends(current_user)):
    """Follow an artist by name, or stop: `{"name": …, "following": bool}`. Stopping is
    everywhere it can be; `still_there` says it could not be somewhere, `still_on` where."""
    name = (body.get("name") or "").strip()
    if not name:
        raise HTTPException(400, "name required")
    if body.get("following", True):
        routes_follows.add_follow({"name": name}, user)
        return {"following": True, "still_there": False}
    for r in db.all_("""select provider, remote_id from artist_follows
                         where user_id=%s and artist_key(name)=artist_key(%s)""",
                     (user["id"], name)):
        house_follows.unfollow(user["id"], r["provider"], r["remote_id"])
    routes_follows.unfollowed(user["id"], name)
    routes_follows._rebuild(user["id"])
    there = [services.LABELS[r["provider"]] for r in db.all_(
        """select distinct provider from service_follows where user_id=%s
              and artist_key(name)=artist_key(%s) order by 1""", (user["id"], name))]
    return {"following": bool(there), "still_there": bool(there), "still_on": there}
