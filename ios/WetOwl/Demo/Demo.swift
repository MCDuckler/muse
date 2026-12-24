import Foundation
import UIKit

/// A house in the app, for screenshots: launched with `-demo 1 -screen <name>`.
/// Answers every request from fixtures; covers are drawn. Nothing leaves the phone.
struct DemoTransport: Transport {
    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        guard let url = request.url else { throw APIError(status: -1, message: "no url") }
        let path = url.path
        let method = request.httpMethod ?? "GET"
        let q = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func param(_ k: String) -> String? { q.first { $0.name == k }?.value }

        if path.hasSuffix("/cover") || path == "/art/remote" {
            // A song's cover in its own colour (cover_color of track n is colours[n - 1]).
            let n = path.split(separator: "/").compactMap { Int($0) }.first
            let seed = n.map { path.hasPrefix("/tracks/") ? $0 - 1 : $0 + 3 } ?? (param("u")?.count ?? 7)
            return (DemoData.cover(seed: seed), ok(url, "image/png"))
        }
        let body: Any
        switch (method, path) {
        case ("GET", "/me"):
            body = ["user": "chris", "user_id": 1, "score": 1873] as [String: Any]
        case ("GET", "/auth/stream-key"):
            body = ["key": "demo", "expires_at": 4_000_000_000] as [String: Any]
        case ("GET", "/playlists"):
            body = DemoData.playlists.map { $0.summary }
        case ("GET", "/linked/all"):
            body = ["items": DemoData.services]
        case ("GET", "/linked/all/writing/log"):
            body = ["items": DemoData.sent]
        case ("GET", "/linked/all/lists"):
            body = ["items": DemoData.listsThere]
        case ("GET", "/linked/all/follows"):
            body = ["items": [["name": "Mira Holt", "here": true, "on": [["provider": "spotify", "remote_id": "s1", "here": false]]]]] as [String: Any]
        case ("GET", "/playlist-folders"):
            body = ["items": [["id": 1, "name": "Moods", "count": 2]]] as [String: Any]
        case ("GET", "/library/smart"):
            body = ["lists": [["id": "never", "name": "Never Played", "blurb": "here, never on", "count": 42],
                              ["id": "lost", "name": "Loved and Lost", "blurb": "hearted, gone quiet", "count": 17]],
                    "decades": [["id": "d1990", "name": "1990s", "blurb": "", "count": 31]]] as [String: Any]
        case ("GET", _) where path.hasPrefix("/library/smart/"):
            body = ["items": Array(DemoData.tracks.prefix(14))] as [String: Any]
        case ("GET", _) where path.hasPrefix("/playlists/") && path.hasSuffix("/suggested"):
            body = ["items": Array(DemoData.tracks.suffix(6))] as [String: Any]
        case ("GET", _) where path.hasPrefix("/playlists/"):
            let id = Int(path.split(separator: "/").last ?? "") ?? 1
            body = DemoData.playlist(id)
        case ("GET", "/queues"):
            body = DemoData.queues
        case ("GET", _) where path.hasPrefix("/queues/"):
            body = DemoData.queue
        case ("GET", "/recommend/home"):
            body = DemoData.home
        case ("GET", "/discover/lists"):
            body = DemoData.madeLists
        case ("GET", "/discover/cards"):
            body = DemoData.discoverCards
        case ("POST", _) where path.hasPrefix("/discover/lists/"):
            body = ["playlist_id": 9]
        case ("GET", "/history"):
            body = Array(DemoData.tracks.shuffledStable().prefix(12))
        case ("GET", "/favourites"):
            body = ["playlist_id": 1, "track_ids": [3, 5, 8, 13, 21]] as [String: Any]
        case ("GET", "/search/everything"):
            let q = (param("q") ?? "light").capitalized
            let tube: [[String: Any]] = [
                ["kind": "song", "place": "ytmusic", "id": "y1", "title": "\(q) Years", "subtitle": "Halvard", "duration_ms": 251_000, "cover_url": "https://i.ytimg.com/a"],
                ["kind": "song", "place": "ytmusic", "id": "y2", "title": "\(q) on the Water", "subtitle": "Junebug Radio", "duration_ms": 224_000, "cover_url": "https://i.ytimg.com/abcd"],
                ["kind": "song", "place": "ytmusic", "id": "y3", "title": "Last \(q)", "subtitle": "Nadia Vale", "duration_ms": 263_000, "cover_url": "https://i.ytimg.com/abcdef"],
            ]
            body = param("where") == "ytmusic" ? ["items": tube] as [String: Any] : ["items": tube + [
                ["kind": "artist", "place": "ytmusic", "id": "ar1", "title": "\(q) Parade", "subtitle": "Artist", "cover_url": "https://i.ytimg.com/abc"],
                ["kind": "song", "place": "soundcloud", "id": "s1", "title": "\(q) (Edit)", "subtitle": "nightcrate", "duration_ms": 312_000],
                ["kind": "song", "place": "bandcamp", "id": "b1", "title": "Under \(q)", "subtitle": "Felt Engine", "duration_ms": 198_000,
                 "unavailable": "Bandcamp streams it only once bought"],
                ["kind": "album", "place": "ytmusic", "id": "ya1", "title": "\(q) Sessions", "subtitle": "The Low Arches", "tracks": 9, "cover_url": "https://i.ytimg.com/b"],
                ["kind": "album", "place": "bandcamp", "id": "ba1", "title": "No \(q) Here", "subtitle": "Ida Brenner", "tracks": 7, "cover_url": "https://f4.bcbits.com/c"],
                ["kind": "playlist", "place": "soundcloud", "id": "sp1", "title": "\(q) & Low", "subtitle": "a mix by joe", "tracks": 24],
            ], "notes": ["spotify": "not linked"]] as [String: Any]
        case ("GET", "/search/album"):
            body = ["title": "Demo Sessions", "artist": "The Low Arches", "tracks": (1...7).map { i in
                ["kind": "song", "place": "ytmusic", "id": "t\(i)", "title": "Session \(i)", "subtitle": "The Low Arches", "duration_ms": 180_000 + i * 7_000] as [String: Any]
            }] as [String: Any]
        case ("GET", "/search"):
            body = DemoData.search(param("q") ?? "")
        case ("GET", "/library/artists/detail"):
            body = DemoData.artistDetail(param("artist") ?? "Mira Holt")
        case ("GET", "/library/albums/detail"):
            body = DemoData.albumDetail(param("album") ?? "Demo Record 1")
        case ("GET", "/library/tracks/index"):
            body = ["letters": DemoData.letters] as [String: Any]
        case ("GET", "/library/tracks"):
            body = ["items": DemoData.tracks, "total": DemoData.tracks.count] as [String: Any]
        case ("GET", "/library/albums"):
            body = DemoData.albums
        case ("GET", "/library/artists"):
            body = DemoData.artists
        case ("GET", "/devices"):
            body = DemoData.devices
        case ("GET", "/jams/current"):
            if let j = DemoData.jam {
                body = ["jam": j] as [String: Any]
            } else {
                body = ["jam": NSNull()] as [String: Any]
            }
        case ("GET", "/jams"):
            body = ["items": DemoData.runningJams] as [String: Any]
        case ("GET", "/jams/people"):
            body = ["items": DemoData.people] as [String: Any]
        case ("GET", _) where path.hasSuffix("/lyrics"):
            body = ["synced": DemoData.lyrics] as [String: Any]
        case ("POST", "/playlists/holding"):
            body = ["holding": ["2": 1, "1": 1]] as [String: Any]
        case (_, _) where path.hasPrefix("/queues/"):
            body = DemoData.queue
        case ("POST", _) where path.hasPrefix("/favourites/"):
            body = ["favourite": true] as [String: Any]
        default:
            body = [String: Any]()
        }
        let data = try JSONSerialization.data(withJSONObject: body)
        return (data, ok(url, "application/json"))
    }

    private func ok(_ url: URL, _ type: String) -> HTTPURLResponse {
        HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": type])!
    }
}

enum DemoData {
    static let colours = ["#c0392b", "#2e86de", "#16a085", "#8e44ad", "#d35400", "#27ae60", "#f39c12",
                          "#2c3e50", "#e84393", "#00b894", "#6c5ce7", "#fdcb6e", "#e17055", "#0984e3"]

    static let songs: [(String, String, Int)] = [
        ("Glass Harbour", "Mira Holt", 241), ("Nightbus to Ostend", "The Low Arches", 318),
        ("Velvet Static", "Kanto Sun", 205), ("Paper Moons", "Ida Brenner", 262),
        ("Lowlands", "Felt Engine", 287), ("Signal Fire", "Oskar & The Tide", 233),
        ("Hollow Bloom", "Mira Holt", 199), ("Concrete Garden", "Junebug Radio", 276),
        ("Late Light", "Saltwater Choir", 352), ("Telegraph Hill", "The Low Arches", 224),
        ("Copper Sky", "Nadia Vale", 247), ("After the Rain Machine", "Kanto Sun", 301),
        ("Slow Comet", "Ida Brenner", 268), ("Northbound", "Felt Engine", 213),
        ("Wild Geometry", "Junebug Radio", 239), ("Afterglow Dept.", "Saltwater Choir", 295),
        ("Small Hours", "Nadia Vale", 221), ("Satellite Hearts", "Oskar & The Tide", 254),
        ("Undertow", "Mira Holt", 280), ("Fieldnotes", "Kanto Sun", 192),
        ("Echo Park Avenue", "The Low Arches", 266), ("Morning Freight", "Felt Engine", 310),
        ("Bright Water", "Ida Brenner", 230), ("Static Bloom", "Junebug Radio", 244),
    ]

    static let tracks: [[String: Any]] = (0..<songs.count).map { makeTrack($0) }

    static func makeTrack(_ i: Int) -> [String: Any] {
        let (title, artist, seconds) = songs[i]
        var d: [String: Any] = [:]
        d["id"] = i + 1
        d["title"] = title
        d["display_title"] = title
        d["artists"] = [artist]
        d["album"] = "Demo Record \(i % 5 + 1)"
        d["duration_ms"] = seconds * 1000
        d["state"] = "ready"
        d["cover_url"] = "/tracks/\(i + 1)/cover"
        d["cover_color"] = colours[i % colours.count]
        d["cover_version"] = "d\(i)"
        d["stream_url"] = "/tracks/\(i + 1)/stream"
        d["gain_db"] = -3.2
        d["bytes"] = seconds * 16_000
        return d
    }

    struct List {
        let id: Int
        let name: String
        let kind: String
        let range: Range<Int>
        var summary: [String: Any] {
            var d: [String: Any] = ["id": id, "name": name, "kind": kind, "items": range.count, "cover_url": "/playlists/\(id)/cover",
             "cover_version": "p\(id)", "pinned": id == 2, "saved": false, "waiting": 0,
             "sort": id == 2 ? "manual" : "added_desc", "last_opened_at": "2026-12-\(10 + id)T20:00:00Z"]
            // two of them filed in the demo's folder
            if id == 6 || id == 7 { d["folder_id"] = 1 }
            if id == 1 {
                d["name"] = "Liked Songs"
                d["source"] = ["provider": "spotify", "label": "Spotify", "liked": true,
                               "synced_at": ISO8601DateFormatter().string(from: Date().addingTimeInterval(-900))] as [String: Any]
                d["missing_on"] = 9
            }
            if id == 8 {
                d["both_ways"] = true
                d["source"] = ["provider": "spotify", "label": "Spotify", "owner": "Anna", "liked": false,
                               "synced_at": ISO8601DateFormatter().string(from: Date().addingTimeInterval(-900)),
                               "url": "https://open.spotify.com/playlist/demo"] as [String: Any]
                d["sort"] = "manual"
            }
            return d
        }
    }

    static let playlists: [List] = [
        List(id: 1, name: "Favourites", kind: "favourites", range: 0..<18),
        List(id: 2, name: "Late night drives", kind: "local", range: 2..<20),
        List(id: 3, name: "Sunday slow", kind: "local", range: 5..<15),
        List(id: 4, name: "Station: Mira Holt", kind: "station", range: 0..<24),
        List(id: 5, name: "Running 170", kind: "local", range: 8..<22),
        List(id: 6, name: "Kitchen disco", kind: "local", range: 1..<12),
        List(id: 7, name: "Bandcamp Fridays", kind: "local", range: 10..<24),
        List(id: 8, name: "Road Trip North", kind: "local", range: 3..<16),
    ]

    static func playlist(_ id: Int) -> [String: Any] {
        let l = playlists.first { $0.id == id } ?? playlists[1]
        var d = l.summary
        d["items"] = l.range.enumerated().map { pos, i -> [String: Any] in
            var t = tracks[i]
            t["pos"] = pos
            if id == 1 { t["hearted_here"] = pos % 3 == 0 }
            if id == 8 && pos == 4 { t["only_here"] = true }
            return t
        }
        if id == 8 {
            d["missing"] = [["pos": 2, "title": "Harbour Lights (Edit)", "artists": ["Halvard"], "reason": "Not found yet"],
                            ["pos": 5, "title": "Slow Ferry", "artists": ["Mira Holt"], "reason": "Looking for this song…"]] as [[String: Any]]
        }
        return d
    }

    static var services: [[String: Any]] {
        let now = ISO8601DateFormatter().string(from: Date().addingTimeInterval(-900))
        return [
            ["provider": "spotify", "label": "Spotify", "linked": true, "name": "Chris", "lists_here": 4, "troubled": 1,
             "checked_at": now, "sign_in": "browser", "configured": true, "hint": "", "keeps_up": true,
             "writing": ["on": true, "allowed": true, "waiting": 2, "held": 0, "failed": 0, "hearts_unsent": 14] as [String: Any]],
            ["provider": "deezer", "label": "Deezer", "linked": true, "name": "chris", "lists_here": 2,
             "sign_in": "name", "configured": true, "hint": "", "keeps_up": false],
            ["provider": "soundcloud", "label": "SoundCloud", "linked": false, "sign_in": "name", "configured": true,
             "hint": "Your profile's name or its link."],
        ]
    }

    static var sent: [[String: Any]] {
        let at = ISO8601DateFormatter().string(from: Date().addingTimeInterval(-600))
        return [
            ["id": 4, "kind": "add", "state": "waiting", "name": "Paper Moons", "playlist": "Road Trip North", "origin": "here", "made_at": at, "can_undo": false],
            ["id": 3, "kind": "add", "state": "lacking", "name": "Slow Comet", "playlist": "Road Trip North", "origin": "here", "made_at": at, "can_undo": false],
            ["id": 2, "kind": "like", "state": "sent", "name": "Glass Harbour", "origin": "here", "made_at": at, "can_undo": true],
            ["id": 1, "kind": "follow", "state": "sent", "name": "Mira Holt", "origin": "there", "made_at": at, "can_undo": false],
        ]
    }

    static let listsThere: [[String: Any]] = [
        ["provider": "spotify", "remote_id": "r1", "name": "Winter Sun", "label": "Spotify", "mine": true, "count": 64],
        ["provider": "spotify", "remote_id": "r2", "name": "Office Radio", "label": "Spotify", "owner": "Anna", "mine": false, "count": 212],
    ]

    static var queueItems: [[String: Any]] {
        (2..<20).enumerated().map { pos, i -> [String: Any] in
            var t = tracks[i]
            t["pos"] = pos
            t["item_id"] = 1000 + pos
            // As the desktop's panel shows it: two Play Nexts after the song playing,
            // the list, then what Autoplay put on the end.
            t["origin"] = (4...5).contains(pos) ? "next" : (pos >= 14 ? "radio" : "user")
            return t
        }
    }

    static var queue: [String: Any] {
        let q: [String: Any] = ["id": 11, "name": "Late night drives", "cursor_index": 3, "position_ms": 74_000, "rev": 4,
         "repeat": "off", "total": 18, "window_from": 0, "items": queueItems]
        return q
    }

    static let queues: [[String: Any]] = [
        ["id": 11, "name": "Late night drives", "cursor_index": 3, "position_ms": 74_000, "rev": 4, "repeat": "off", "items": 18],
        ["id": 12, "name": "Now", "cursor_index": 7, "position_ms": 0, "rev": 9, "repeat": "off", "items": 31],
        ["id": 13, "name": "Station: Mira Holt", "cursor_index": 12, "position_ms": 0, "rev": 2, "repeat": "off", "items": 40,
         "station": ["id": 4, "kind": "artist", "playlist_id": 4] as [String: Any]],
        ["id": 14, "name": "Sunday slow", "cursor_index": 0, "position_ms": 0, "rev": 1, "repeat": "off", "items": 10],
    ]

    static var home: [String: Any] {
        let mix: [[String: Any]] = tracks.shuffledStable().prefix(8).map { t -> [String: Any] in
            ["where": "library", "why": "", "track": t]
        }
        let again: [[String: Any]] = tracks.reversed().prefix(8).map { t -> [String: Any] in
            ["where": "library", "why": "loved, then left", "track": t]
        }
        let sections: [[String: Any]] = [
            ["id": "mix", "name": "Made for you", "blurb": "Your favourites and their neighbours", "items": mix],
            ["id": "again", "name": "Back in the box", "blurb": "Loved once, not played in a while", "items": again],
        ]
        return ["sections": sections]
    }

    static var madeLists: [String: Any] {
        func list(_ slug: String, _ name: String, _ blurb: String, _ from: Int, _ why: String) -> [String: Any] {
            let ts = Array(tracks.shuffledStable().dropFirst(from).prefix(10))
            var whys: [String: String] = [:]
            for t in ts { whys[String(t["id"] as? Int ?? 0)] = why }
            return ["slug": slug, "name": name, "blurb": blurb, "tracks": ts, "why": whys]
        }
        return ["items": [
            list("daily:1", "daily mix 1", "Mira Holt, Kanto Sun and more", 0, ""),
            list("daily:2", "daily mix 2", "The Low Arches, Felt Engine and more", 4, ""),
            list("radar", "release radar", "Out lately, by those you follow", 2, "new from an artist you follow"),
            list("weekly", "this week's finds", "Songs new to you, picked overnight", 6, "like Signal Fire"),
            list("trend:indie", "trending in indie", "What is played most this week", 8, "trending in indie"),
        ]]
    }

    static var discoverCards: [String: Any] {
        let whys = ["like Paper Moons", "fans of Kanto Sun play it", "from a record you kept", "new on a label you play"]
        let items: [[String: Any]] = tracks.reversed().enumerated().map { i, t in
            ["track": t, "why": whys[i % whys.count], "list_name": "this week's finds"]
        }
        return ["items": Array(items.prefix(20)), "total": items.count]
    }

    static func search(_ q: String) -> [String: Any] {
        let l = tracks.filter { t in
            let title = (t["title"] as? String ?? "").lowercased()
            let artist = ((t["artists"] as? [String]) ?? []).joined().lowercased()
            return q.isEmpty || title.contains(q.lowercased()) || artist.contains(q.lowercased())
        }
        let remote: [[String: Any]] = [
            ["video_id": "a1", "title": "\(q.capitalized) (Live at the Pier)", "artists": ["The Low Arches"], "duration_ms": 284_000, "known": false, "cover_url": "/art/remote?u=one"],
            ["video_id": "a2", "title": "\(q.capitalized) Theme", "artists": ["Copperfield Strings"], "duration_ms": 198_000, "known": false, "cover_url": "/art/remote?u=second"],
            ["video_id": "a3", "title": "Into the \(q.capitalized)", "artists": ["Halvard"], "duration_ms": 312_000, "known": false, "cover_url": "/art/remote?u=third!"],
        ]
        return ["local": Array(l.prefix(6)), "remote": remote]
    }

    static func artistDetail(_ name: String) -> [String: Any] {
        let mine = tracks.filter { (($0["artists"] as? [String]) ?? []).contains(name) }
        let records: [[String: Any]] = ["Glass Harbour", "Undertow", "Hollow Bloom", "Live at the Pier"].enumerated().map { i, t in
            ["remote_id": "r\(i)", "title": t, "cover": "https://cdn-images.dzcdn.net/images/\(i)",
             "release_date": "\(2024 - i * 2)-03-01", "record_type": i == 3 ? "single" : "album",
             "tracks": 11 - i, "have": i == 0 ? 4 : 0] as [String: Any]
        }
        var top: [[String: Any]] = []
        for (i, t) in mine.prefix(3).enumerated() {
            top.append(["remote_id": "t\(i)", "title": t["title"] ?? "", "artists": [name],
                        "album": "Glass Harbour", "cover": "https://cdn-images.dzcdn.net/t/\(i)",
                        "duration_ms": 240_000, "track": t] as [String: Any])
        }
        top.append(["remote_id": "t9", "title": "Saltwater Hymn", "artists": [name], "album": "Undertow",
                    "cover": "https://cdn-images.dzcdn.net/t/9", "duration_ms": 251_000] as [String: Any])
        top.append(["remote_id": "t8", "title": "Small Weather", "artists": [name], "album": "Hollow Bloom",
                    "cover": "https://cdn-images.dzcdn.net/t/88", "duration_ms": 199_000] as [String: Any])
        let artist: [String: Any] = ["name": name, "image": "https://cdn-images.dzcdn.net/artist/1", "fans": 48211]
        return ["artist": artist, "albums": records, "top": top, "tracks": mine]
    }

    static func albumDetail(_ name: String) -> [String: Any] {
        let here = tracks.filter { ($0["album"] as? String) == name }
        var rows: [[String: Any]] = []
        for (i, t) in here.enumerated() {
            rows.append(["pos": i * 2 + 1, "title": t["title"] ?? "", "artists": t["artists"] ?? [String](),
                         "duration_ms": t["duration_ms"] ?? 0, "track": t] as [String: Any])
            rows.append(["pos": i * 2 + 2, "title": "Interlude \(i + 1)", "artists": t["artists"] ?? [String](),
                         "duration_ms": 94_000, "remote_id": "r\(i)"] as [String: Any])
        }
        let album: [String: Any] = ["name": name, "artist": (here.first?["artists"] as? [String])?.first ?? "Various",
                                    "cover": "https://cdn-images.dzcdn.net/album/\(name.count)",
                                    "release_date": "2023-05-12", "record_type": "album", "remote_id": "a\(name.count)"]
        return ["album": album, "tracks": rows, "extra": [[String: Any]](), "missing": here.count]
    }

    /// Where each letter starts among the demo songs ordered by title.
    static var letters: [[String: Any]] {
        let titles = tracks.compactMap { $0["title"] as? String }.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        var out: [[String: Any]] = []
        for (i, t) in titles.enumerated() {
            let l = String(t.prefix(1)).uppercased()
            if let last = out.last, last["letter"] as? String == l {
                out[out.count - 1]["count"] = (last["count"] as? Int ?? 0) + 1
            } else {
                out.append(["letter": l, "offset": i, "count": 1])
            }
        }
        return out
    }

    static var albums: [String: Any] {
        let items: [[String: Any]] = (1...8).map { i in
            ["name": "Demo Record \(i)", "artist": songs[(i * 3) % songs.count].1, "tracks": 4 + i % 5,
             "year": 2016 + i, "cover_url": "/tracks/\(i * 3)/cover"] as [String: Any]
        }
        return ["items": items, "total": items.count]
    }

    static var artists: [String: Any] {
        var seen = Set<String>()
        var items: [[String: Any]] = []
        for (i, s) in songs.enumerated() where !seen.contains(s.1) {
            seen.insert(s.1)
            items.append(["name": s.1, "tracks": 3 + i % 4, "albums": 1 + i % 3, "cover_url": "/tracks/\(i + 1)/cover"] as [String: Any])
        }
        items.sort { ($0["name"] as? String ?? "") < ($1["name"] as? String ?? "") }
        return ["items": items, "total": items.count]
    }

    static var devices: [String: Any] {
        let me: [String: Any] = ["id": 99, "name": "iPhone (WetOwl native)", "platform": "ios", "this": true, "live": true,
                                 "playing": true, "position_ms": 74_000, "age_ms": 0]
        let desk: [String: Any] = ["id": 2, "name": "Linux desk", "platform": "app", "this": false, "live": true,
                                   "playing": true, "position_ms": 120_000, "age_ms": 2000, "queue": "Now",
                                   "queue_id": 12, "track": tracks[7]]
        let web: [String: Any] = ["id": 3, "name": "Firefox on Windows", "platform": "web", "this": false,
                                  "live": false, "playing": false, "position_ms": 0, "age_ms": 0]
        return ["this": 99, "devices": [me, desk, web]]
    }

    /// The jam this account is in, for the screens that show one.
    static var jam: [String: Any]? {
        let screen = DemoScreen.name ?? ""
        guard ["jam", "jamguest", "jamhome", "jamplayer"].contains(screen) else { return nil }
        let host = screen == "jam" || screen == "jamhome"
        let hostName = host ? "chris" : "joe"
        let members: [[String: Any]] = [
            ["user_id": host ? 1 : 2, "name": hostName, "host": true, "online": true],
            ["user_id": host ? 2 : 1, "name": host ? "joe" : "chris", "host": false, "online": true],
            ["user_id": 4, "name": "ida", "host": false, "online": true],
            ["user_id": 3, "name": "mira", "host": false, "online": false],
        ]
        let j: [String: Any] = ["id": 7, "code": "K7MQ2P", "queue_id": 11, "host": hostName, "is_host": host,
                                "members": members, "listening": 3, "now_playing": tracks[3],
                                "playback": ["track_id": 4, "item_id": 1003, "position_ms": 74_000, "playing": true,
                                             "age_ms": 0, "seq": 1] as [String: Any]]
        return j
    }

    static let runningJams: [[String: Any]] = [
        ["id": 8, "code": "Q3RT7Z", "queue_id": 21, "host": "joe", "queue": "Friday warm-up", "listening": 3,
         "playing": "Signal Fire", "by": "Oskar & The Tide", "joined": false],
        ["id": 9, "code": "W2HN4D", "queue_id": 31, "host": "mira", "queue": "Now", "listening": 1,
         "playing": "Slow Comet", "by": "Ida Brenner", "joined": false],
    ]

    static let people: [[String: Any]] = [
        ["id": 2, "name": "joe", "online": true],
        ["id": 4, "name": "ida", "online": true],
        ["id": 3, "name": "mira", "online": false],
        ["id": 5, "name": "oskar", "online": false],
    ]

    static let lyrics = """
    [00:52.00] Out past the harbour lights
    [00:57.40] the water keeps its own time
    [01:02.80] I left a window open
    [01:08.10] for the weather and the night
    [01:13.60] Glass on the shoreline
    [01:18.90] catching every signal fire
    [01:24.20] we were never really lost
    [01:29.50] just a little further out
    [01:35.00]
    [01:40.30] Hold the line, hold the line
    [01:45.70] till the morning finds us
    [01:51.00] Hold the line
    """

    /// A made-up cover: the colour, a disc, the light on it.
    static func cover(seed: Int) -> Data {
        let size = CGSize(width: 300, height: 300)
        let hex = colours[abs(seed) % colours.count]
        let (r, g, b) = hex.hexRGB ?? (0.5, 0.5, 0.5)
        let base = UIColor(red: r, green: g, blue: b, alpha: 1)
        let fmt = UIGraphicsImageRendererFormat()
        fmt.scale = 1
        let img = UIGraphicsImageRenderer(size: size, format: fmt).image { ctx in
            let c = ctx.cgContext
            let colors = [base.cgColor, UIColor(red: r * 0.35, green: g * 0.35, blue: b * 0.4, alpha: 1).cgColor] as CFArray
            if let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
                c.drawLinearGradient(grad, start: .zero, end: CGPoint(x: size.width, y: size.height), options: [])
            }
            let k = CGFloat(abs(seed * 37) % 100) / 100
            c.setFillColor(UIColor(white: 1, alpha: 0.10 + 0.1 * k).cgColor)
            c.fillEllipse(in: CGRect(x: 40 + 60 * k, y: 70 - 30 * k, width: 190, height: 190))
            c.setFillColor(UIColor(white: 0, alpha: 0.25).cgColor)
            c.fillEllipse(in: CGRect(x: 120 + 60 * k, y: 150 - 30 * k, width: 30, height: 30))
            c.setStrokeColor(UIColor(white: 1, alpha: 0.18).cgColor)
            c.setLineWidth(3)
            for i in 0..<4 {
                let y = 30 + CGFloat(i) * 14 + 200 * k
                c.move(to: CGPoint(x: 20, y: y))
                c.addLine(to: CGPoint(x: 280, y: y + 40 * (1 - k)))
            }
            c.strokePath()
        }
        return img.pngData() ?? Data()
    }
}

extension Array {
    /// The same "random" order every run, so screenshots are comparable.
    func shuffledStable() -> [Element] {
        var out = self
        var s: UInt64 = 0x9E37_79B9_7F4A_7C15
        for i in stride(from: out.count - 1, to: 0, by: -1) {
            s = s &* 6364136223846793005 &+ 1442695040888963407
            let j = Int((s >> 33) % UInt64(i + 1))
            out.swapAt(i, j)
        }
        return out
    }
}

/// Which screen a demo launch opens on.
enum DemoScreen {
    static var name: String? {
        guard UserDefaults.standard.bool(forKey: "demo") else { return nil }
        return UserDefaults.standard.string(forKey: "screen")
    }

    @MainActor
    static func setUp(_ app: AppModel) {
        guard let screen = name else { return }
        if screen != "login", let d = try? JSONSerialization.data(withJSONObject: DemoData.queue),
           let q: QueueState = try? API.decode(d) {
            app.player.showcase(q, index: 3, elapsed: 74, playing: true)
        }
        switch screen {
        case "search": app.tab = .search
        case "discover": app.tab = .discover
        case "made":
            app.tab = .discover
            app.router.push(.made(slug: "weekly", name: "This Week's Finds"), on: .discover)
        case "library", "playlist": app.tab = .library
        case "nowplaying", "queue", "lyrics": app.nowPlayingOpen = true
        case "settings": app.showSettings = true
        case "services":
            app.tab = .library
            app.router.push(.services, on: .library)
        case "liked":
            app.tab = .library
            app.router.push(.playlist(PlaylistRef(id: 1, name: "Liked Songs")), on: .library)
        case "missing":
            app.tab = .library
            app.router.push(.playlist(PlaylistRef(id: 8, name: "Road Trip North")), on: .library)
        case "artist": app.router.push(.artist("Mira Holt"), on: .home)
        case "album": app.router.push(.album(AlbumRef(name: "Demo Record 2", artist: nil, remoteId: nil)), on: .home)
        case "albums":
            app.tab = .library
            app.router.push(.albums, on: .library)
        case "artists":
            app.tab = .library
            app.router.push(.artists, on: .library)
        case "found":
            app.tab = .search
            if let d = try? JSONSerialization.data(withJSONObject: ["kind": "album", "place": "ytmusic", "id": "ya1",
                                                                     "title": "Light Sessions", "subtitle": "The Low Arches",
                                                                     "cover_url": "https://i.ytimg.com/b"]),
               let f: Found = try? API.decode(d) {
                app.router.push(.found(f), on: .search)
            }
        case "songs":
            UserDefaults.standard.set("title", forKey: "wo.songsSort")
            app.tab = .library
            app.router.push(.songs, on: .library)
        case "smart":
            app.tab = .library
            app.router.push(.smart(id: "lost", name: "Loved and Lost"), on: .library)
        case "covers":
            UserDefaults.standard.set(true, forKey: "wo.playlistsCovers")
            app.tab = .library
        case "select":
            app.tab = .library
            app.router.push(.playlist(PlaylistRef(id: 2, name: "Late night drives")), on: .library)
        case "editdetails":
            app.editing = app.player.current
        case "addto":
            if let t = app.player.current { app.adding = TrackBatch(tracks: [t]) }
        case "jam", "jamguest", "jamjoin":
            app.showJam = true
        case "jamplayer":
            app.nowPlayingOpen = true
        default: app.tab = .home
        }
    }
}
