"""Reading a Spotify list again leaves it one list: no second copy, the days songs were
added, nothing taken off on the word of a reading that did not see it all."""
from __future__ import annotations

import httpx
import pytest

from muse import db, jobs, routes_spotify, spotify, sync


def _track(name: str) -> int:
    return db.one("""insert into tracks(title,artists,source,state,discovered_via)
                     values(%s,'{}','youtube','pending','sync') returning id""", (name,))["id"]


@pytest.fixture()
def liked(client, monkeypatch):
    """Liked Songs over there, as a list of names a test can change; two to a run."""
    there: list[str] = []
    ids: dict[str, int] = {}
    size = {"run": 2, "total": None}

    def saved(cfg, user_id, offset=0, pages=None):
        page = there[offset:offset + size["run"]]
        end = offset + len(page)
        return ([{"remote_id": n, "title": n, "artists": ["A"],
                  "added_at": f"2020-01-{int(n[1:]) % 28 + 1:02d}T00:00:00Z"} for n in page],
                end if end < len(there) else None)

    def resolve(kind, item, **_):
        if item["title"].startswith("x"):
            return {"track_id": None, "confidence": 0.0, "method": "no-candidates"}
        if item["title"] not in ids:
            ids[item["title"]] = _track(item["title"])
        return {"track_id": ids[item["title"]]}

    monkeypatch.setattr(spotify, "saved_tracks", saved)
    monkeypatch.setattr(spotify, "liked_head", lambda cfg, u: (
        len(there) if size["total"] is None else size["total"](), there[0] if there else None))
    monkeypatch.setattr(sync, "resolve_item", resolve)

    def read(**more):
        db.run("delete from jobs where kind='mirror'")
        out = routes_spotify.run_mirror_job(
            {"user_id": 1, "remote_id": spotify.LIKED, **more})
        while out.get("resumes_at"):
            job = db.one("select id, payload from jobs where kind='mirror' order by id desc limit 1")
            db.run("delete from jobs where id=%s", (job["id"],))
            out = routes_spotify.run_mirror_job(job["payload"])
        return out

    def here() -> list[str]:
        return [r["title"] for r in db.all_(
            """select t.title from playlist_items i join tracks t on t.id=i.track_id
                 join playlists p on p.id=i.playlist_id
                where p.remote_id=%s order by i.pos""", (spotify.LIKED,))]

    read.there, read.here, read.size = there, here, size
    return read


def test_reading_it_again_does_not_add_it_again(liked):
    liked.there[:] = ["s1", "s2", "s3", "s4", "s5"]
    liked()
    liked()
    assert liked.here() == ["s1", "s2", "s3", "s4", "s5"]


def test_a_new_like_goes_to_the_top_and_an_unliked_song_goes(liked):
    liked.there[:] = ["s1", "s2", "s3"]
    liked()
    liked.there[:] = ["s9", "s1", "s3"]
    assert liked()["removed"] == 1
    assert liked.here() == ["s9", "s1", "s3"]


def test_the_day_it_was_liked_is_kept(liked):
    liked.there[:] = ["s4"]
    liked()
    at = db.one("select added_at from playlist_items")["added_at"]
    assert at.date().isoformat() == "2020-01-05"


def test_a_song_that_is_not_found_is_said(liked):
    liked.there[:] = ["s1", "x2", "s3"]
    liked()
    assert liked.here() == ["s1", "s3"]
    row = db.one("select pos, title, reason from playlist_unmatched")
    assert (row["pos"], row["title"]) == (1, "x2") and row["reason"]


def test_a_list_that_moved_while_it_was_read_takes_nothing_off(liked):
    liked.there[:] = ["s1", "s2", "s3"]
    liked()
    counts = iter([3, 2])
    liked.size["total"] = lambda: next(counts)
    liked.there[:] = ["s1", "s3"]
    assert liked()["removed"] == 0
    assert sorted(liked.here()) == ["s1", "s2", "s3"]


def test_many_gone_at_once_waits_for_a_person(liked):
    liked.size["run"] = 100
    liked.there[:] = [f"s{n}" for n in range(1, 61)]
    liked()
    liked.there[:] = liked.there[:30]
    assert liked()["held"] == 30
    assert len(liked.here()) == 60
    assert "30 songs" in db.one("select last_error from playlists where kind='spotify'")["last_error"]
    assert liked(force=True)["removed"] == 30
    assert len(liked.here()) == 30
    assert db.one("select last_error from playlists where kind='spotify'")["last_error"] is None


def test_a_run_from_the_middle_takes_nothing_off(liked):
    """One queued before runs had names, met by the new code."""
    liked.there[:] = ["s1", "s2", "s3", "s4"]
    liked()
    liked(offset=2)
    assert sorted(liked.here()) == ["s1", "s2", "s3", "s4"]


def test_a_playlist_read_again_keeps_the_days(client, monkeypatch):
    a, b = _track("a"), _track("b")
    items = [{"remote_id": "a", "title": "a", "added_at": "2019-05-01T00:00:00Z"},
             {"remote_id": "b", "title": "b"}]
    monkeypatch.setattr(spotify, "playlist", lambda *_: {})
    monkeypatch.setattr(spotify, "playlist_items", lambda *_: items)
    monkeypatch.setattr(sync, "resolve_item",
                        lambda k, i, **_: {"track_id": {"a": a, "b": b}[i["title"]]})
    remote = {"remote_id": "PL", "name": "Trip"}
    routes_spotify._mirror(1, remote)
    db.run("update playlist_items set added_at='2021-01-01' where track_id=%s", (b,))
    routes_spotify._mirror(1, remote)
    days = {r["track_id"]: r["added_at"].year for r in db.all_("select * from playlist_items")}
    assert days == {a: 2019, b: 2021}


# ---------------------------------------------------------------- the sign-in
CFG = type("C", (), {"spotify": {"client_id": "a", "client_secret": "b", "redirect_uri": "c"}})


def _link(stale: bool = True) -> None:
    db.run("""insert into provider_accounts(user_id, provider, display_name, access_token,
                                            refresh_token, expires_at, scope, authorized_at)
              values(1,'spotify','Chris','old','r', now() + %s * interval '1 hour', %s, now())""",
           (-1 if stale else 1, spotify.SCOPES))


def _answers(monkeypatch, status: int, body: dict) -> None:
    monkeypatch.setattr(httpx, "post", lambda *a, **k: httpx.Response(status, json=body))


def test_spotify_having_a_bad_day_is_not_an_ended_sign_in(client, monkeypatch):
    _link()
    _answers(monkeypatch, 503, {})
    with pytest.raises(spotify.SpotifyBusy):
        spotify.access_token(CFG, 1)
    assert spotify.account(1)["needs_relink"] is False


def test_an_ended_sign_in_says_so(client, monkeypatch):
    _link()
    _answers(monkeypatch, 400, {"error": "invalid_grant"})
    with pytest.raises(spotify.NotLinked):
        spotify.access_token(CFG, 1)
    got = spotify.account(1)
    assert got["needs_relink"] and got["broken"] == "expired"


def test_it_is_said_before_it_ends(client):
    _link()
    assert spotify.account(1)["needs_relink"] is False
    db.run("update provider_accounts set authorized_at = now() - interval '170 days'")
    got = spotify.account(1)
    assert got["ends_soon"] and got["needs_relink"] and not got["broken"]


def test_a_refused_token_is_renewed_once(client, monkeypatch):
    _link(stale=False)
    _answers(monkeypatch, 200, {"access_token": "new", "expires_in": 3600})
    used = []

    def get(url, headers, **_):
        used.append(headers["Authorization"])
        ok = headers["Authorization"] == "Bearer new"
        return httpx.Response(200 if ok else 401, json={"ok": ok},
                              request=httpx.Request("GET", url))
    monkeypatch.setattr(httpx, "get", get)
    assert spotify._get(CFG, 1, "/me") == {"ok": True}
    assert used == ["Bearer old", "Bearer new"]


def test_a_spent_quota_is_not_asked_again(client, monkeypatch):
    _link(stale=False)
    asked = []
    monkeypatch.setattr(httpx, "get", lambda *a, **k: asked.append(1) or httpx.Response(
        429, json={"reason": "QUOTA_EXCEEDED"}))
    with pytest.raises(spotify.SpotifyBusy):
        spotify._get(CFG, 1, "/me")
    assert len(asked) == 1


def test_pull_reads_a_spotify_list_with_the_persons_own_sign_in(client, hdr):
    pid = db.one("""insert into playlists(owner_id,name,kind,remote_id,sync_mode)
                    values(1,'Trip','spotify','PL','pull') returning id""")["id"]
    assert client.post(f"/sync/playlists/{pid}/pull", headers=hdr).json()["queued"]
    assert db.one("select payload from jobs where kind='mirror'")["payload"]["remote_id"] == "PL"


def test_the_copies_already_made_are_taken_out(client, monkeypatch, capsys):
    from muse import cli, config
    pid = db.one("""insert into playlists(owner_id,name,kind,remote_id)
                    values(1,'Liked Songs','spotify',%s) returning id""", (spotify.LIKED,))["id"]
    a, b = _track("a"), _track("b")
    for pos, t in enumerate([a, b, a, b, a]):
        db.run("insert into playlist_items(playlist_id,pos,track_id) values(%s,%s,%s)", (pid, pos, t))
    dsn = db.pool().conninfo
    monkeypatch.setattr(config, "load", lambda: type("C", (), {"dsn": dsn}))
    cli.likedtwice()
    db.init(dsn)
    assert db.one("select count(*) n from playlist_items")["n"] == 5, "a dry run changes nothing"
    cli.likedtwice(apply=True)
    db.init(dsn)
    assert [(r["pos"], r["track_id"]) for r in db.all_(
        "select pos, track_id from playlist_items order by pos")] == [(0, a), (1, b)]
    assert db.one("select count(*) n from playlist_items_likedtwice")["n"] == 5
    db.run("drop table playlist_items_likedtwice")
