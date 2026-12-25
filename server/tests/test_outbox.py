"""Changing things on Spotify from here: only what differs, only once allowed, and nothing
lost to a reading that crosses a change on its way."""
from __future__ import annotations

import httpx
import pytest

from muse import db, outbox, routes_spotify, services, spotify
from test_services import Spotify, opened, songs, there, work  # noqa: F401


class Both(Spotify):
    """Spotify that can be changed as well; what it knows by search, and every change."""

    def __init__(self):
        super().__init__()
        self.catalogue: dict[str, str] = {}            # title -> id
        self.followed: set[str] = set()
        self.sent: list[tuple] = []
        self.refuse: int | None = None

    def get(self, cfg, user_id, url, **params):
        if url == "/me/library/contains":
            self.asked.append(url)
            on = {f"spotify:track:{i}" for i in self.likes} | self.followed
            return [u in on for u in params["uris"].split(",")]
        if url == "/search":
            self.asked.append(url)
            if self.fail:
                raise self.fail
            if params["type"] == "artist":
                return {"artists": {"items": [{"id": "ar-" + params["q"].lower(),
                                               "name": params["q"]}]}}
            return {"tracks": {"items": [
                {"id": i, "name": t, "artists": [{"name": "A"}], "duration_ms": 200_000}
                for t, i in self.catalogue.items() if f'"{t}"' in params["q"]]}}
        if params.get("fields") == "snapshot_id":
            return {"snapshot_id": self.lists[url.split("/")[2]]["version"]}
        return super().get(cfg, user_id, url, **params)

    def send(self, cfg, user_id, method, url, params=None, json=None):
        if self.fail:
            raise self.fail
        if self.refuse:
            r = httpx.Response(self.refuse, request=httpx.Request(method, "http://s"))
            raise httpx.HTTPStatusError("no", request=r.request, response=r)
        self.sent.append((method, url, params or json))
        if url == "/me/library":
            for u in params["uris"].split(","):
                _, kind, i = u.split(":")
                if kind == "track":
                    self.likes = [x for x in self.likes if x != i]
                    if method == "PUT":
                        self.likes.insert(0, i)
                elif kind == "playlist":
                    self.lists[i]["gone"] = method == "DELETE"
                elif method == "PUT":
                    self.followed.add(u)
                else:
                    self.followed.discard(u)
            return {}
        if url == "/me/playlists":
            self.put("new", [])
            return {"id": "new", "snapshot_id": "v1"}
        l = self.lists[url.split("/")[2]]
        if not url.endswith("/items"):
            l["name"] = json["name"]
            return {}
        if method == "POST":
            l["songs"] += [u.split(":")[2] for u in json["uris"]]
        elif method == "DELETE":
            out = {i["uri"].split(":")[2] for i in json["items"]}
            l["songs"] = [x for x in l["songs"] if x not in out]
        else:
            x = l["songs"].pop(json["range_start"])
            to = json["insert_before"]
            l["songs"].insert(to - 1 if to > json["range_start"] else to, x)
        l["version"] += "'"
        return {"snapshot_id": l["version"]}


@pytest.fixture()
def both(there, monkeypatch):                          # noqa: F811
    s = Both()
    monkeypatch.setattr(spotify, "_get", s.get)
    monkeypatch.setattr(spotify, "_send", s.send)
    db.run("update provider_accounts set scope=%s",
           (f"{spotify.SCOPES} {spotify.WRITE_SCOPES}",))
    return s


def allow(client, hdr) -> None:
    r = client.post("/linked/all/writing", headers=hdr, json={"on": True})
    assert r.status_code == 200, r.text


def track(title: str) -> int:
    return db.one("""insert into tracks(title,artists,duration_ms,source,state,discovered_via)
                     values(%s,'{A}',200000,'youtube','ready','user') returning id""",
                  (title,))["id"]


def tid(title: str) -> int:
    return db.one("select id from tracks where title=%s", (title,))["id"]


def ops() -> list[tuple]:
    return [(r["kind"], r["state"], r["name"]) for r in
            db.all_("select kind, state, name from service_ops order by id")]


def list_p(client, hdr, both, songs_there=("a", "b", "c")) -> int:
    both.put("P", list(songs_there))
    services.check(None, 1)
    pid = opened(client, hdr, "P")
    work()
    client.patch(f"/playlists/{pid}", headers=hdr, json={"sort": "manual"})
    return pid


def titles(client, hdr, pid: int) -> list[str]:
    return [t["title"] for t in client.get(f"/playlists/{pid}", headers=hdr).json()["items"]]


def test_nothing_is_sent_until_it_is_allowed(client, hdr, both):
    pid = list_p(client, hdr, both)
    client.post(f"/favourites/{tid('a')}", headers=hdr, json={"favourite": True})
    r = client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": [tid("a")]})
    assert r.status_code == 409 and "allow changes" in r.json()["detail"]
    assert not client.get(f"/playlists/{pid}", headers=hdr).json()["editable"]
    outbox.send(None, 1)
    assert ops() == [] and both.sent == []


def test_allowing_needs_spotifys_yes_first(client, hdr, both):
    db.run("update provider_accounts set scope=%s", (spotify.SCOPES,))
    assert client.post("/linked/all/writing", headers=hdr, json={"on": True}).status_code == 409
    assert not spotify.account(1)["needs_relink"], "reading alone is a whole link"


def test_a_heart_here_is_a_like_there_and_back(client, hdr, both):
    both.likes = ["a"]
    services.check(None, 1)
    opened(client, hdr, spotify.LIKED)
    work()
    allow(client, hdr)
    n = track("New")
    both.catalogue = {"New": "new-id"}
    client.post(f"/favourites/{n}", headers=hdr, json={"favourite": True})
    outbox.send(None, 1)
    assert both.likes == ["new-id", "a"] and songs(spotify.LIKED) == ["New", "a"]
    services.check(None, 1)
    assert work() == 0, "its own change is not read back"
    client.post(f"/favourites/{n}", headers=hdr, json={"favourite": False})
    client.post(f"/favourites/{tid('a')}", headers=hdr, json={"favourite": False})
    outbox.send(None, 1)
    assert both.likes == [] and songs(spotify.LIKED) == []


def test_a_heart_taken_straight_back_is_not_sent(client, hdr, both):
    allow(client, hdr)
    n = track("New")
    for on in (True, False):
        client.post(f"/favourites/{n}", headers=hdr, json={"favourite": on})
    outbox.send(None, 1)
    assert ops() == [] and both.sent == []


def test_a_like_taken_back_there_takes_the_heart_that_was_sent(client, hdr, both):
    both.likes = ["a", "b"]
    services.check(None, 1)
    opened(client, hdr, spotify.LIKED)
    work()
    old = tid("a")
    client.post(f"/favourites/{old}", headers=hdr, json={"favourite": True})   # before
    allow(client, hdr)
    client.post(f"/favourites/{tid('b')}", headers=hdr, json={"favourite": True})
    outbox.send(None, 1)
    both.likes = []
    services.check(None, 1)
    work()
    got = client.get("/favourites", headers=hdr).json()["track_ids"]
    assert got == [old], "the one hearted here on its own stays"
    assert ("unlike", "sent", "b") in ops()


def test_a_song_spotify_has_not_got_stays_here(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": [track("Edit")]})
    outbox.send(None, 1)
    assert both.lists["P"]["songs"] == ["a", "b", "c"]
    both.put("P", ["a", "b", "c", "d"], version="v9")
    services.check(None, 1)
    work()
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert [(t["title"], t.get("only_here", False)) for t in p["items"]] == \
        [("a", False), ("b", False), ("c", False), ("Edit", True), ("d", False)]


def test_only_the_difference_goes_over(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    n = track("New")
    both.catalogue = {"New": "new-id"}
    client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": [n]})
    client.post(f"/playlists/{pid}/items/remove", headers=hdr, json={"track_ids": [tid("b")]})
    client.post(f"/playlists/{pid}/move", headers=hdr, json={"from": 2, "to": 0})
    assert titles(client, hdr, pid) == ["New", "a", "c"]
    # meanwhile somebody put a song on it over there
    both.lists["P"]["songs"].append("d")
    both.lists["P"]["version"] = "v2"
    outbox.send(None, 1)
    assert both.lists["P"]["songs"] == ["new-id", "a", "c", "d"]
    assert all(m != "PUT" or "range_start" in b for m, _, b in both.sent), "never replaced"
    services.check(None, 1)
    assert work() == 1, "the other person's song is still to be read"
    assert titles(client, hdr, pid) == ["New", "a", "c", "d"]
    services.check(None, 1)
    assert work() == 0


def test_a_reading_does_not_undo_what_is_on_its_way(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    n = track("New")
    client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": [n]})
    client.post(f"/playlists/{pid}/items/remove", headers=hdr, json={"track_ids": [tid("a")]})
    client.patch(f"/playlists/{pid}", headers=hdr, json={"name": "Mine"})
    routes_spotify._mirror(1, {"remote_id": "P", "name": "List P", "image": "x"})
    assert titles(client, hdr, pid) == ["b", "c", "New"]
    assert client.get(f"/playlists/{pid}", headers=hdr).json()["name"] == "Mine"


def test_sending_twice_changes_nothing(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    both.catalogue = {"New": "new-id"}
    client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": [track("New")]})
    outbox.send(None, 1)
    db.run("update service_ops set state='waiting'")   # as if it stopped before noting it
    outbox.send(None, 1)
    assert both.lists["P"]["songs"] == ["a", "b", "c", "new-id"]


def test_many_songs_going_at_once_wait_for_a_yes(client, hdr, both):
    names = [f"s{n}" for n in range(60)]
    pid = list_p(client, hdr, both, names)
    allow(client, hdr)
    out = [tid(f"s{n}") for n in range(30)]
    client.post(f"/playlists/{pid}/items/remove", headers=hdr, json={"track_ids": out})
    outbox.send(None, 1)
    assert len(both.lists["P"]["songs"]) == 60
    assert client.get("/linked/all", headers=hdr).json()["items"][0]["writing"]["held"] == 30
    client.post("/linked/all/writing/held", headers=hdr, json={"send": False})
    assert len(titles(client, hdr, pid)) == 60
    client.post(f"/playlists/{pid}/items/remove", headers=hdr, json={"track_ids": out})
    outbox.send(None, 1)
    client.post("/linked/all/writing/held", headers=hdr, json={"send": True})
    outbox.send(None, 1)
    assert len(both.lists["P"]["songs"]) == 30


def test_a_list_made_here_can_be_kept_there_too(client, hdr, both):
    pid = client.post("/playlists", headers=hdr, json={"name": "Mix"}).json()["id"]
    both.catalogue = {"One": "one", "Two": "two"}
    ids = [track("One"), track("Lost"), track("Two")]
    client.post(f"/playlists/{pid}/items", headers=hdr, json={"track_ids": ids})
    client.patch(f"/playlists/{pid}", headers=hdr, json={"sort": "manual"})
    assert client.post(f"/linked/all/keep/{pid}", headers=hdr).status_code == 409
    allow(client, hdr)
    assert client.get(f"/linked/all/keep/{pid}", headers=hdr).json()["songs"] == 3
    client.post(f"/linked/all/keep/{pid}", headers=hdr)
    outbox.send(None, 1)
    assert both.lists["new"]["songs"] == ["one", "two"]
    assert both.sent[0] == ("POST", "/me/playlists", {"name": "Mix", "public": False})
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert p["editable"] and p["source"]["born_here"]
    assert [l["both_ways"] for l in client.get("/playlists", headers=hdr).json()
            if l["id"] == pid] == [True]
    assert [t["title"] for t in p["items"]] == ["One", "Lost", "Two"]
    services.check(None, 1)
    work()
    assert titles(client, hdr, pid) == ["One", "Lost", "Two"]
    # unlinking never takes a list that was made here
    client.delete("/spotify/account?lists=remove", headers=hdr)
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert p["kind"] == "local" and len(p["items"]) == 3


def test_deleting_here_leaves_the_one_there_unless_asked(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    client.delete(f"/playlists/{pid}", headers=hdr)
    outbox.send(None, 1)
    assert both.sent == []
    pid = opened(client, hdr, "P")
    client.delete(f"/playlists/{pid}?there=1", headers=hdr)
    outbox.send(None, 1)
    assert both.lists["P"]["gone"]
    op = client.get("/linked/all/writing/log", headers=hdr).json()["items"][0]
    assert op["can_undo"]
    client.post(f"/linked/all/writing/log/{op['id']}/undo", headers=hdr)
    outbox.send(None, 1)
    assert not both.lists["P"]["gone"]


def test_a_step_can_be_taken_back(client, hdr, both):
    pid = list_p(client, hdr, both)
    allow(client, hdr)
    client.post(f"/playlists/{pid}/items/remove", headers=hdr, json={"track_ids": [tid("c")]})
    outbox.send(None, 1)
    op = client.get("/linked/all/writing/log", headers=hdr).json()["items"][0]
    client.post(f"/linked/all/writing/log/{op['id']}/undo", headers=hdr)
    outbox.send(None, 1)
    assert both.lists["P"]["songs"] == ["a", "b", "c"] and titles(client, hdr, pid) == ["a", "b", "c"]
    assert client.post(f"/linked/all/writing/log/{op['id']}/undo", headers=hdr).status_code == 409


def test_trouble_leaves_the_steps_waiting(client, hdr, both):
    allow(client, hdr)
    n = track("New")
    both.catalogue = {"New": "new-id"}
    client.post(f"/favourites/{n}", headers=hdr, json={"favourite": True})
    for e in (spotify.SpotifyBusy("busy"), spotify.NotAllowed("no"), httpx.ConnectError("x")):
        both.fail = e
        assert outbox.send(None, 1)["error"]
    assert ops() == [("like", "waiting", "New")]
    both.fail, both.refuse = None, 502
    assert outbox.send(None, 1)["error"] and ops()[0][1] == "waiting"
    both.refuse = 400
    outbox.send(None, 1)
    assert ops() == [("like", "failed", "New")]


def test_old_hearts_go_only_when_asked(client, hdr, both):
    both.catalogue = {"One": "one"}
    for t in ("One", "Lost"):
        client.post(f"/favourites/{track(t)}", headers=hdr, json={"favourite": True})
    allow(client, hdr)
    outbox.send(None, 1)
    assert both.likes == []
    assert client.get("/linked/all/writing/preview", headers=hdr).json()["hearts_unsent"] == 2
    assert client.post("/linked/all/writing/hearts", headers=hdr).json()["queued"] == 2
    outbox.send(None, 1)
    assert both.likes == ["one"]
    assert outbox.hearts_unsent(1) == [], "nor is the one it has not got asked for again"


def test_liked_songs_and_favourites_are_one_list(client, hdr, both):
    both.likes = ["a", "b"]
    services.check(None, 1)
    opened(client, hdr, spotify.LIKED)
    work()
    n = track("Mine")
    for t in (n, tid("a")):
        client.post(f"/favourites/{t}", headers=hdr, json={"favourite": True})
    plain = client.get("/playlists", headers=hdr).json()
    assert [p["name"] for p in plain] == ["Favourites", "Liked Songs"]
    one = client.get("/playlists?services=1", headers=hdr).json()
    assert [(p["name"], p["kind"], p["items"]) for p in one] == [("Liked Songs", "favourites", 3)]
    assert one[0]["source"]["liked"] and one[0]["missing_on"] and "liked" not in one[0]
    p = client.get(f"/playlists/{one[0]['id']}?services=1", headers=hdr).json()
    assert {t["title"]: t["hearted_here"] for t in p["items"]} == {"a": True, "b": False, "Mine": True}
    f = client.get("/favourites?services=1", headers=hdr).json()
    assert set(f["track_ids"]) == {n, tid("a"), tid("b")} and set(f["here"]) == {n, tid("a")}
    # it cannot be unliked there from here, and that is said
    r = client.post(f"/favourites/{tid('a')}", headers=hdr, json={"favourite": False}).json()
    assert r["liked_there"] and not r["favourite"]


def test_following_goes_both_ways(client, hdr, both, monkeypatch):
    from muse import discography, routes_follows
    monkeypatch.setattr(discography, "find_artist", lambda n: {"remote_id": "9", "name": n})
    monkeypatch.setattr(routes_follows.follows, "refresh_artist", lambda *a, **k: 0)
    monkeypatch.setattr(routes_follows, "_rebuild", lambda u: None)
    allow(client, hdr)
    client.post("/linked/all/follow", headers=hdr, json={"name": "Bicep"})
    outbox.send(None, 1)
    assert both.followed == {"spotify:artist:ar-bicep"}
    r = client.post("/linked/all/follow", headers=hdr, json={"name": "Bicep", "following": False})
    assert r.json() == {"following": False, "still_there": False, "still_on": []}
    outbox.send(None, 1)
    assert both.followed == set()
    assert client.get("/linked/all/follows", headers=hdr).json()["items"] == []


def test_another_persons_steps_are_not_theirs_to_undo(client, hdr, both):
    allow(client, hdr)
    db.run("insert into users(id,name) values(77,'other') on conflict do nothing")
    i = db.one("""insert into service_ops(user_id,kind,state,name) values(77,'follow','sent','X')
                  returning id""")["id"]
    assert client.post(f"/linked/all/writing/log/{i}/undo", headers=hdr).status_code == 409
    assert client.get("/linked/all/writing/log", headers=hdr).json()["items"] == []


def test_the_worker_sends_and_says_so(client, hdr, both):
    from muse.direct_worker import DirectWorker
    said = []
    w = DirectWorker(None, publish=lambda *a: said.append(a))
    allow(client, hdr)
    both.catalogue = {"New": "new-id"}
    client.post(f"/favourites/{track('New')}", headers=hdr, json={"favourite": True})
    jobs = db.all_("select * from jobs where kind='services_send' and state='pending'")
    assert len(jobs) == 1, "one, however much was pressed"
    w._services_send(jobs[0])
    assert both.likes == ["new-id"] and said == [("services_checked", {}, 1)]
