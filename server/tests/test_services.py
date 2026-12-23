"""The services somebody linked, kept in step: what changed is read, and nothing else is."""
from __future__ import annotations

import pytest

from muse import db, routes_spotify, services, spotify, sync


class Spotify:
    """Spotify's side of it: likes, lists with a version, records and follows; counts what
    it is asked."""

    def __init__(self):
        self.likes: list[str] = []
        self.lists: dict[str, dict] = {}
        self.albums: list[dict] = []
        self.follows: list[dict] = []
        self.asked: list[str] = []
        self.fail: Exception | None = None

    def put(self, rid: str, songs: list[str], owner: str = "me", version: str = "v1") -> None:
        self.lists[rid] = {"songs": songs, "owner": owner, "version": version}

    def get(self, cfg, user_id, url, **params):
        self.asked.append(url.split("?")[0])
        if self.fail:
            raise self.fail
        song = lambda n: {"id": n, "name": n, "artists": [{"name": "A"}]}
        if url == "/me/tracks":
            at, size = params.get("offset", 0), params["limit"]
            return {"total": len(self.likes), "next": None if at + size >= len(self.likes)
                    else f"/me/tracks?{at + size}",
                    "items": [{"added_at": "2024-01-01T00:00:00Z", "track": song(n)}
                              for n in self.likes[at:at + size]]}
        if url.startswith("/me/tracks?"):
            return self.get(cfg, user_id, "/me/tracks", offset=int(url.split("?")[1]), limit=50)
        if url == "/me/playlists":
            return {"next": None, "items": [
                {"id": k, "name": f"List {k}", "snapshot_id": v["version"],
                 "owner": {"id": v["owner"], "display_name": v["owner"].title()},
                 "items": {"total": len(v["songs"])}} for k, v in self.lists.items()]}
        if url == "/me/albums":
            return {"next": None, "items": self.albums}
        if url == "/me/following":
            return {"artists": {"items": self.follows, "cursors": {}}}
        rid = url.split("/")[2]
        if url.endswith("/items"):
            return {"next": None, "items": [{"added_at": "2024-02-02T00:00:00Z", "item": song(n)}
                                            for n in self.lists[rid]["songs"]]}
        return {"name": f"List {rid}", "owner": {"display_name": "Me"}}


@pytest.fixture()
def there(client, monkeypatch):
    s = Spotify()
    monkeypatch.setattr(spotify, "_get", s.get)
    db.run("""insert into provider_accounts(user_id, provider, display_name, account_id, scope,
                                            access_token, authorized_at)
              values(1,'spotify','Chris','me',%s,'t',now())""", (spotify.SCOPES,))

    def resolve(kind, item, **_):
        seen = sync.existing_decision(kind, item["remote_id"])
        if seen:
            return {"track_id": seen["track_id"]}
        if item["title"].startswith("x"):
            return {"track_id": None, "confidence": 0.0, "method": "no-candidates"}
        t = db.one("""insert into tracks(title,artists,source,state,discovered_via)
                      values(%s,'{A}','youtube','pending','sync') returning id""",
                   (item["title"],))["id"]
        sync._record(kind, item["remote_id"], t, 1.0, "test", "auto", item)
        return {"track_id": t}
    monkeypatch.setattr(sync, "resolve_item", resolve)
    return s


def work() -> int:
    """The worker's turn: every reading queued, and those they queue."""
    n = 0
    while job := db.one("""update jobs set state='done' where id=(select id from jobs
                             where kind='mirror' and state='pending' order by id limit 1)
                           returning payload"""):
        routes_spotify.run_mirror_job(job["payload"])
        n += 1
    return n


def songs(remote_id: str) -> list[str]:
    return [r["title"] for r in db.all_(
        """select t.title from playlist_items i join tracks t on t.id=i.track_id
             join playlists p on p.id=i.playlist_id where p.remote_id=%s order by i.pos""",
        (remote_id,))]


def opened(client, hdr, remote_id: str) -> int:
    r = client.post("/linked/all/open", headers=hdr, json={"remote_id": remote_id})
    assert r.status_code == 200, r.text
    return r.json()["playlist_id"]


def test_every_list_is_known_without_being_taken(client, hdr, there):
    there.put("P", ["a", "b"])
    there.put("Q", ["c"], owner="friend")
    services.check(None, 1)
    got = client.get("/linked/all/lists", headers=hdr).json()["items"]
    assert [(l["name"], l["count"], l["mine"]) for l in got] == \
        [("Liked Songs", 0, True), ("List P", 2, True), ("List Q", 1, False)]
    assert work() == 0
    assert not db.all_("select * from tracks"), "and no song was looked for"


def test_opening_one_names_its_songs_at_once(client, hdr, there):
    there.put("P", ["a", "b"])
    sync.resolve_item("spotify", {"remote_id": "a", "title": "a"})     # known already
    services.check(None, 1)
    pid = opened(client, hdr, "P")
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert [t["title"] for t in p["items"]] == ["a"]
    assert [(m["pos"], m["title"], m["reason"]) for m in p["missing"]] == \
        [(1, "b", routes_spotify.LOOKING)]
    assert p["source"]["provider"] == "spotify" and p["source"]["label"] == "Spotify"
    work()
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert {t["title"] for t in p["items"]} == {"a", "b"} and p["missing"] == []
    assert opened(client, hdr, "P") == pid, "opened again, the same list"
    assert "List P" not in [l["name"] for l in
                            client.get("/linked/all/lists", headers=hdr).json()["items"]]


def test_only_a_list_that_changed_is_read(client, hdr, there):
    there.put("P", ["a"])
    there.put("Q", ["b"])
    services.check(None, 1)
    opened(client, hdr, "P"), opened(client, hdr, "Q")
    work()
    services.check(None, 1)
    assert work() == 0
    there.put("P", ["c", "a"], version="v2")
    services.check(None, 1)
    services.check(None, 1)
    assert work() == 1, "and once, however often it is asked meanwhile"
    assert songs("P") == ["c", "a"]


def test_a_new_like_is_put_on_top_without_reading_the_rest(client, hdr, there):
    there.likes = [f"s{n}" for n in range(120)]
    services.check(None, 1)
    opened(client, hdr, spotify.LIKED)
    work()
    services.check(None, 1)
    assert work() == 0
    there.asked.clear()
    there.likes = ["new2", "x-lost", "new1", *there.likes]
    services.check(None, 1)
    assert work() == 0
    assert there.asked.count("/me/tracks") == 2, "its head, and one page"
    assert songs(spotify.LIKED)[:3] == ["new2", "new1", "s0"] and len(songs(spotify.LIKED)) == 122
    assert db.one("select title, pos from playlist_unmatched") == {"title": "x-lost", "pos": 1}


def test_a_like_taken_back_has_the_list_read_whole(client, hdr, there):
    there.likes = ["a", "b", "c"]
    services.check(None, 1)
    opened(client, hdr, spotify.LIKED)
    work()
    there.likes = ["n", "a", "c"]                         # one on, one off: the same length
    services.check(None, 1)
    assert work() == 1
    assert songs(spotify.LIKED) == ["n", "a", "c"]


def test_a_list_deleted_there_stays_here_and_says_so(client, hdr, there):
    there.put("P", ["a"])
    services.check(None, 1)
    pid = opened(client, hdr, "P")
    work()
    there.lists.clear()
    services.check(None, 1)
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert len(p["items"]) == 1 and "no longer on Spotify" in p["source"]["trouble"]


def test_a_check_that_fails_changes_nothing_and_is_said(client, hdr, there):
    there.put("P", ["a"])
    services.check(None, 1)
    there.fail = spotify.NotLinked("Spotify sign-in has expired")
    services.check(None, 1)
    sp = client.get("/linked/all", headers=hdr).json()["items"][0]
    assert sp["linked"] and "expired" in sp["error"]
    assert len(client.get("/linked/all/lists", headers=hdr).json()["items"]) == 2


def test_records_and_follows_are_there_to_show(client, hdr, there):
    there.albums = [{"added_at": "2024-03-01T00:00:00Z", "album": {
        "id": "al", "name": "Homework", "artists": [{"name": "Daft Punk"}], "total_tracks": 16}}]
    there.follows = [{"id": "f1", "name": "Bicep"}, {"id": "f2", "name": "Moderat"}]
    db.run("""insert into artist_follows(user_id, provider, remote_id, name)
              values(1,'deezer','9','BICEP')""")
    services.check(None, 1)
    assert client.get("/linked/all/albums", headers=hdr).json()["items"][0]["title"] == "Homework"
    who = client.get("/linked/all/follows", headers=hdr).json()["items"]
    assert [(a["name"], a["here"], [o["provider"] for o in a["on"]]) for a in who] == \
        [("BICEP", True, ["deezer", "spotify"]), ("Moderat", False, ["spotify"])]


def _song(title: str, artist: str, album: str) -> int:
    t = db.one("""insert into tracks(title,artists,album,source,state,discovered_via)
                  values(%s,%s,%s,'youtube','ready','user') returning id""",
               (title, [artist], album))["id"]
    db.run("insert into library_items(user_id,track_id) values(1,%s)", (t,))
    return t


def test_saved_records_and_followed_artists_are_among_the_librarys(client, hdr, there):
    _song("Da Funk", "Daft Punk", "Homework")
    _song("Glue", "Bicep", "Bicep")
    there.albums = [
        {"added_at": "2024-03-01T00:00:00Z", "album": {
            "id": "a1", "name": "Homework", "artists": [{"name": "Daft Punk"}],
            "total_tracks": 16, "release_date": "1997-01-20"}},
        {"added_at": "2024-04-01T00:00:00Z", "album": {
            "id": "a2", "name": "Moderat", "artists": [{"name": "Moderat"}], "total_tracks": 11,
            "release_date": "2009", "images": [{"url": "http://img/m"}]}}]
    there.follows = [{"id": "f1", "name": "BICEP"}, {"id": "f2", "name": "Moderat"}]
    services.check(None, 1)

    # who does not ask for them sees what they always saw
    plain = client.get("/library/albums", headers=hdr).json()
    assert ([a["name"] for a in plain["items"]], plain["total"]) == (["Bicep", "Homework"], 2)
    assert client.get("/library/artists", headers=hdr).json()["total"] == 2

    got = client.get("/library/albums?services=1", headers=hdr).json()
    assert got["total"] == 3
    assert [(a["name"], a["tracks"], a["saved_on"]) for a in got["items"]] == \
        [("Bicep", 1, None), ("Homework", 1, "spotify"), ("Moderat", 0, "spotify")]
    last = got["items"][2]
    assert (last["cover_url"], last["year"], last["tracks_there"]) == ("http://img/m", 2009, 11)
    for sort in ("name", "artist", "year", "tracks", "added"):
        only = client.get(f"/library/albums?saved=1&sort={sort}", headers=hdr).json()
        assert only["total"] == 2
    assert client.get("/library/albums?services=1&q=moder", headers=hdr).json()["total"] == 1

    who = client.get("/library/artists?services=1", headers=hdr).json()
    assert [(a["name"], a["tracks"], a["following"]) for a in who["items"]] == \
        [("Bicep", 1, True), ("Daft Punk", 1, False), ("Moderat", 0, True)]
    for sort in ("name", "tracks", "albums"):
        only = client.get(f"/library/artists?following=1&sort={sort}", headers=hdr).json()
        assert only["total"] == 2
    assert client.get("/library/artists?following=1&q=bi", headers=hdr).json()["total"] == 1


def test_a_song_found_by_hand_goes_where_it_stands(client, hdr, there):
    there.put("p", ["a", "x1", "b", "x2", "c"])
    services.check(None, 1)
    pid = client.post("/linked/all/open", headers=hdr,
                      json={"provider": "spotify", "remote_id": "p"}).json()["playlist_id"]
    routes_spotify._mirror(1, {"remote_id": "p", "name": "List p"})
    gone = client.get(f"/playlists/{pid}", headers=hdr).json()["missing"]
    assert [(m["pos"], m["title"]) for m in gone] == [(1, "x1"), (3, "x2")]
    t = _song("the second", "A", "B")
    r = client.post(f"/spotify/playlists/{pid}/unmatched/3/resolve", headers=hdr,
                    json={"track_id": t})
    assert r.status_code == 200, r.text
    rows = db.all_("""select i.pos, t.title from playlist_items i join tracks t on t.id=i.track_id
                       where playlist_id=%s order by pos""", (pid,))
    assert [(r["pos"], r["title"]) for r in rows] == \
        [(0, "a"), (1, "b"), (2, "the second"), (3, "c")]


def test_an_app_asking_twice_is_one_check(client, hdr, there):
    assert client.post("/linked/all/check", headers=hdr).json()["checking"]
    client.post("/linked/all/check", headers=hdr)
    assert db.one("""select count(*) n from jobs where kind='services_check'
                       and payload->>'user_id'='1'""")["n"] == 1
    services.check(None, 1)
    assert not client.post("/linked/all/check", headers=hdr).json()["checking"]


def test_unlinking_can_leave_the_lists(client, hdr, there):
    there.put("P", ["a"])
    services.check(None, 1)
    pid = opened(client, hdr, "P")
    work()
    client.delete("/spotify/account?lists=keep", headers=hdr)
    p = client.get(f"/playlists/{pid}", headers=hdr).json()
    assert p["kind"] == "local" and p["editable"] and p["source"] is None
    assert not db.all_("select * from service_lists")


def test_the_round_queues_the_next_one(client, there):
    from muse.direct_worker import DirectWorker
    said = []
    w = DirectWorker(None, publish=lambda *a: said.append(a))
    db.run("delete from jobs")
    services.ensure_scheduled(delay=0)
    job = db.one("update jobs set state='leased' where kind='services_check' returning *")
    w._services_check(job)
    assert said == [("services_checked", {}, 1)]
    assert db.one("select count(*) n from jobs where kind='services_check' and state='pending'")["n"] == 1
