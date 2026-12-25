"""Deezer, SoundCloud, Bandcamp and YouTube Music kept in step by the same steps as
Spotify: their lists written down, those open here read again, and nothing that is here
lost while that is going on."""
from __future__ import annotations

import urllib.error

import pytest

from muse import db, jobs, linked, playlist_covers, routes_linked, services, sources


def song(n, provider="soundcloud", **more):
    return {"remote_id": str(n), "title": f"Song {n}", "artists": ["Somebody"], "album": None,
            "duration_ms": 1000 * n + 1000,
            "source": {"provider": provider, "provider_id": f"p5-{n}",
                       "url": f"https://api.soundcloud.com/tracks/{n}"}, **more}


class There:
    """A service with lists on it."""

    def __init__(self):
        self.lists = [{"remote_id": "me/likes", "name": "Likes", "count": 3, "owner": "me"},
                      {"remote_id": "me/sets/one", "name": "One", "count": 2, "owner": "me",
                       "version": "v1"}]
        self.songs = {"me/likes": [song(1), song(2), song(3)],
                      "me/sets/one": [song(4), song(5)]}
        self.follows = [{"remote_id": "7", "name": "Bicep", "image": None}]
        self.read: list[str] = []
        self.error: Exception | None = None

    def playlists(self, provider, handle, user_id=None):
        if self.error:
            raise self.error
        return self.lists

    def items(self, provider, remote_id, offset=0, user_id=None):
        if self.error:
            raise self.error
        self.read.append(remote_id)
        return list(self.songs[remote_id]), None

    def followed(self, provider, handle):
        return self.follows


@pytest.fixture()
def there(client, hdr, monkeypatch):
    t = There()
    for name in ("playlists", "items", "followed"):
        monkeypatch.setattr(linked, name, getattr(t, name))
    monkeypatch.setattr(playlist_covers, "take", lambda *a, **k: None)
    clean()
    linked.link(1, "soundcloud", {"handle": "me", "display_name": "Me"})
    yield t
    clean()


def clean():
    db.run("delete from jobs where kind in ('mirror','linked_check')")
    db.run("delete from playlists where kind = any(%s)", (list(linked.PROVIDERS),))
    db.run("delete from provider_accounts where provider = any(%s)", (list(linked.PROVIDERS),))
    for t in ("service_lists", "service_follows", "service_state"):
        db.run(f"delete from {t} where provider = any(%s)", (list(linked.PROVIDERS),))


def work():
    """Every read that is waiting, done."""
    done = []
    while job := db.one("""select * from jobs where kind='mirror' and state='pending'
                            order by priority, id limit 1"""):
        jobs.finish(job["id"])
        done.append(routes_linked.run_mirror_job(job["payload"]))
    return done


def opened(client, hdr, remote):
    r = client.post("/linked/all/open", headers=hdr,
                    json={"provider": "soundcloud", "remote_id": remote})
    assert r.status_code == 200, r.text
    return r.json()["playlist_id"]


def titles(pid):
    return [r["title"] for r in db.all_(
        """select t.title from playlist_items i join tracks t on t.id=i.track_id
            where i.playlist_id=%s order by i.pos""", (pid,))]


def days(pid):
    return {r["title"]: r["added_at"] for r in db.all_(
        """select t.title, i.added_at from playlist_items i join tracks t on t.id=i.track_id
            where i.playlist_id=%s""", (pid,))}


def state(provider="soundcloud"):
    return db.one("select * from service_state where user_id=1 and provider=%s", (provider,))


def test_its_lists_show_before_any_is_opened(client, hdr, there):
    services.check_linked(1, "soundcloud")
    listed = client.get("/linked/all/lists", headers=hdr).json()["items"]
    assert {i["name"] for i in listed if i["provider"] == "soundcloud"} == {"Likes", "One"}
    assert not work(), "nothing is read that nobody opened"


def test_opening_one_reads_it_and_a_check_reads_only_what_changed(client, hdr, there):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/sets/one")
    assert opened(client, hdr, "me/sets/one") == pid
    work()
    assert titles(pid) == ["Song 4", "Song 5"]
    there.read.clear()
    services.check_linked(1, "soundcloud")
    work()
    assert there.read == [], "the version is the one that was read"
    there.lists[1]["version"] = "v2"
    there.songs["me/sets/one"] = [song(6), song(4), song(5)]
    before = days(pid)
    services.check_linked(1, "soundcloud")
    work()
    assert titles(pid) == ["Song 6", "Song 4", "Song 5"]
    assert days(pid)["Song 4"] == before["Song 4"], "a song keeps the day it was added"


def test_a_list_without_a_version_is_read_but_not_written_again(client, hdr, there):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    services.check_linked(1, "soundcloud")
    assert work() == [{"playlist_id": pid, "same": True}]
    there.songs["me/likes"].pop(0)
    services.check_linked(1, "soundcloud")
    work()
    assert titles(pid) == ["Song 2", "Song 3"]


def test_one_taken_before_there_were_checks_is_read_too(client, hdr, there):
    routes_linked.run_mirror_job({"provider": "soundcloud", "user_id": 1,
                                  "remote_id": "me/likes", "name": "Likes"})
    db.run("update service_lists set read_snapshot=null")
    there.songs["me/likes"].append(song(8))
    services.check_linked(1, "soundcloud")
    out = work()
    assert len(out) == 1 and titles(out[0]["playlist_id"])[-1] == "Song 8"


def test_the_day_it_was_liked_is_the_services(client, hdr, there):
    there.songs["me/likes"][0]["added_at"] = "2020-02-03T00:00:00Z"
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    assert days(pid)["Song 1"].year == 2020


def test_many_gone_at_once_stay_until_somebody_says(client, hdr, there):
    there.songs["me/likes"] = [song(n) for n in range(100, 150)]
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    there.songs["me/likes"] = [song(100)]
    services.check_linked(1, "soundcloud")
    work()
    assert len(titles(pid)) == 50
    assert "49 songs" in db.one("select last_error e from playlists where id=%s", (pid,))["e"]
    client.post("/linked/soundcloud/sync", headers=hdr,
                json={"remote_id": "me/likes", "name": "Likes"})
    work()
    assert titles(pid) == ["Song 100"]
    assert db.one("select last_error e from playlists where id=%s", (pid,))["e"] is None


def test_what_could_not_be_read_is_not_gone(client, hdr, there):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    there.songs["me/likes"] = [song(9), linked.UNREAD]
    services.check_linked(1, "soundcloud")
    work()
    assert titles(pid) == ["Song 9", "Song 1", "Song 2", "Song 3"]


def test_a_long_one_read_in_runs_keeps_its_songs_meanwhile(client, hdr, there, monkeypatch):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    pages = {0: ([song(3), song(20)], 2), 2: ([song(21)], None)}
    monkeypatch.setattr(linked, "items", lambda p, r, offset=0, user_id=None: pages[offset])
    payload = {"provider": "soundcloud", "user_id": 1, "remote_id": "me/likes", "name": "Likes"}
    out = routes_linked.run_mirror_job(payload)
    assert out["resumes_at"] == 2
    assert {"Song 1", "Song 2", "Song 3"} <= set(titles(pid)), "nothing goes half-way through"
    work()
    assert titles(pid) == ["Song 3", "Song 20", "Song 21"]
    assert not db.one("select 1 from mirror_seen where playlist_id=%s", (pid,))


def test_one_that_is_gone_over_there_stays_and_says_so(client, hdr, there):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/sets/one")
    work()
    kept = there.lists.pop()
    services.check_linked(1, "soundcloud")
    row = db.one("select last_error e from playlists where id=%s", (pid,))
    assert row["e"] == "This playlist is no longer on SoundCloud." and len(titles(pid)) == 2
    there.lists = [{**there.lists[0], "partial": True}]
    db.run("update playlists set last_error=null where id=%s", (pid,))
    db.run("update service_lists set gone=false where provider='soundcloud'")
    services.check_linked(1, "soundcloud")
    assert not db.one("select last_error e from playlists where id=%s", (pid,))["e"], \
        "a listing that is not all of it proves nothing"
    there.lists.append(kept)


def test_a_service_that_will_not_answer_says_so_and_loses_nothing(client, hdr, there):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    there.error = linked.LinkError("SoundCloud said no: 403")
    assert services.check_linked(1, "soundcloud") == {"error": "SoundCloud said no: 403"}
    assert "403" in state()["error"]
    routes_linked.run_mirror_job({"provider": "soundcloud", "user_id": 1,
                                  "remote_id": "me/likes", "name": "Likes"})
    assert len(titles(pid)) == 3
    assert "403" in db.one("select last_error e from playlists where id=%s", (pid,))["e"]
    there.error = None
    services.check_linked(1, "soundcloud")
    assert state()["error"] is None


def test_who_is_followed_on_deezer_shows_as_followed(client, hdr, there):
    linked.link(1, "deezer", {"handle": "5", "display_name": "Me"})
    services.check_linked(1, "deezer")
    services.check_linked(1, "soundcloud")
    assert [r["provider"] for r in db.all_(
        "select provider from service_follows where user_id=1 and name='Bicep'")] == ["deezer"]
    assert db.one("select 1 from service_lists where provider='deezer' and user_id=1")


def test_the_rounds_ask_seldom_and_an_opened_app_sooner(client, hdr, there):
    def waiting():
        return db.one("""select count(*) n from jobs where kind='linked_check'
                            and state='pending'""")["n"]
    services.run_job(None, {})
    services.run_job(None, {})
    assert waiting() == 1
    db.run("delete from jobs where kind='linked_check'")
    services.check_linked(1, "soundcloud")
    services.run_job(None, {})
    services.ask(1)
    assert waiting() == 0
    db.run("update service_state set checked_at=now()-interval '1 hour' where provider='soundcloud'")
    services.run_job(None, {})
    assert waiting() == 0
    services.ask(1)
    assert waiting() == 1


@pytest.mark.parametrize("lists,kind", [("keep", "local"), ("remove", None),
                                        (None, "soundcloud")])
def test_unlinking(client, hdr, there, lists, kind):
    services.check_linked(1, "soundcloud")
    pid = opened(client, hdr, "me/likes")
    work()
    r = client.delete("/linked/soundcloud" + (f"?lists={lists}" if lists else ""), headers=hdr)
    assert r.status_code == 200, r.text
    row = db.one("select kind from playlists where id=%s", (pid,))
    assert (row or {}).get("kind") == kind
    assert not db.one("select 1 from service_lists where provider='soundcloud' and user_id=1")
    db.run("delete from playlists where id=%s", (pid,))


# ---------------- reading the services themselves ----------------
def test_soundcloud_is_read_page_after_page(monkeypatch):
    """Asked for by number, its second page was always empty and likes were refused."""
    asked = []

    def api(path, **params):
        if path == "/resolve":
            return {"id": 5}
        asked.append(params)
        n = int(params.get("offset") or 0)
        return {"collection": [{"created_at": "2024-01-01T00:00:00Z", "track": {
                    "id": n + 1, "title": f"T{n}", "user": {"username": "U"}}}],
                "next_href": None if n == 2 else
                f"https://api-v2.soundcloud.com{path}?offset={n + 1}&limit=100"}

    monkeypatch.setattr(linked, "_sc_api", api)
    monkeypatch.setattr(linked.time, "sleep", lambda s: None)
    items = linked._soundcloud_items("me/likes")
    assert [i["title"] for i in items] == ["T0", "T1", "T2"]
    assert items[0]["added_at"].startswith("2024")
    assert "offset" not in asked[0]


def test_a_record_that_will_not_open_does_not_stop_the_rest(monkeypatch):
    monkeypatch.setattr(linked, "KEEP_RECORDS", False)
    monkeypatch.setattr(linked, "_bandcamp_albums", lambda h, w: ["https://a/0", "https://a/1"])
    monkeypatch.setattr(linked.time, "sleep", lambda s: None)

    def tracks(url):
        if url.endswith("0"):
            raise urllib.error.HTTPError(url, 404, "gone", {}, None)
        return [{"provider_id": "1", "title": "t", "artists": ["a"], "album": "b",
                 "duration_ms": 1, "url": url, "streamable": True}]

    monkeypatch.setattr(sources, "bandcamp_tracks", tracks)
    got, then = linked._bandcamp_items("me/wishlist")
    assert got[0] == linked.UNREAD and got[1]["title"] == "t" and then is None


def test_a_bandcamp_record_is_not_asked_for_twice(client, monkeypatch):
    db.run("delete from bandcamp_records")
    urls = [f"https://p5.bandcamp.com/album/{n}" for n in range(3)]
    monkeypatch.setattr(linked, "_bandcamp_albums", lambda h, w: urls)
    monkeypatch.setattr(linked.time, "sleep", lambda s: None)
    fetched = []

    def tracks(url):
        fetched.append(url)
        return [{"provider_id": url[-1], "title": "t", "artists": ["a"], "album": "b",
                 "duration_ms": 1, "url": url, "streamable": not url.endswith("2")}]

    monkeypatch.setattr(sources, "bandcamp_tracks", tracks)
    first = linked._bandcamp_items("me/wishlist")
    assert linked._bandcamp_items("me/wishlist") == first and len(fetched) == 3
    db.run("update bandcamp_records set read_at=now()-interval '4 days'")
    linked._bandcamp_items("me/wishlist")
    assert fetched[3:] == [urls[2]], "a pre-order may have come out"
    db.run("delete from bandcamp_records")
