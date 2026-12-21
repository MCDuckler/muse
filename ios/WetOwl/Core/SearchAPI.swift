import Foundation

/// Something a search found, wherever it lives (GET /search/everything): a song, a record,
/// a playlist… `place` is where (`library` here, or `ytmusic`, `youtube`, `spotify`,
/// `soundcloud`, `bandcamp`), `id` what that place calls it.
struct Found: Decodable, Hashable, Identifiable {
    var kind: String
    var place: String
    var foundId: String
    var title: String
    var subtitle: String
    var coverUrl: String?
    var durationMs: Int?
    /// The house's own record for it, where it has one.
    var track: Track?
    var known: Bool
    /// Songs, for a record or a list.
    var tracks: Int?
    var album: String?
    var url: String?
    /// Can't be had (a Bandcamp song only streamed once bought): why.
    var unavailable: String?

    var id: String { "\(place):\(kind):\(foundId)" }
    var plays: Bool { kind == "song" || kind == "video" }
    var isList: Bool { kind == "album" || kind == "playlist" }

    enum CodingKeys: String, CodingKey {
        case kind, place, id, title, subtitle, coverUrl, durationMs, track, known, tracks, album, url, unavailable
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = c.opt(String.self, .kind) ?? "song"
        place = c.opt(String.self, .place) ?? ""
        foundId = c.opt(String.self, .id) ?? (c.opt(Int.self, .id).map(String.init) ?? "")
        title = c.opt(String.self, .title) ?? ""
        subtitle = c.opt(String.self, .subtitle) ?? ""
        coverUrl = c.opt(String.self, .coverUrl)
        durationMs = c.opt(Int.self, .durationMs)
        track = c.opt(Track.self, .track)
        known = c.opt(Bool.self, .known) ?? false
        tracks = c.opt(Int.self, .tracks)
        album = c.opt(String.self, .album)
        url = c.opt(String.self, .url)
        unavailable = c.opt(String.self, .unavailable)
    }

    /// What a service is called.
    static func placeName(_ p: String) -> String {
        switch p {
        case "library": return "Library"
        case "ytmusic": return "YouTube Music"
        case "youtube": return "YouTube"
        case "spotify": return "Spotify"
        case "soundcloud": return "SoundCloud"
        case "bandcamp": return "Bandcamp"
        default: return p
        }
    }
}

/// What everything-search answered, and what each service that could not be asked said.
struct FoundAll: Decodable {
    var items: [Found]
    var notes: [String: String]

    enum CodingKeys: String, CodingKey { case items, notes }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = c.opt(Lossy<Found>.self, .items)?.items ?? []
        notes = c.opt([String: String].self, .notes) ?? [:]
    }
}

/// What is on a record or a list somebody found (GET /search/album).
struct FoundList: Decodable {
    var title: String?
    var artist: String?
    var tracks: [Found]

    enum CodingKeys: String, CodingKey { case title, artist, tracks }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        title = c.opt(String.self, .title)
        artist = c.opt(String.self, .artist)
        tracks = c.opt(Lossy<Found>.self, .tracks)?.items ?? []
    }
}

/// How well a name answers what was typed: its whole name, its start, a word's start,
/// somewhere in it; 0: not at all (as the desktop's search ranks its Top Result).
enum SearchFit {
    static func score(_ name: String, _ q: String) -> Int {
        let n = name.trimmingCharacters(in: .whitespaces).lowercased()
        let q = q.trimmingCharacters(in: .whitespaces).lowercased()
        if q.isEmpty { return 0 }
        if n == q { return 4 }
        if n.hasPrefix(q) { return 3 }
        if n.split(separator: " ").contains(where: { $0.hasPrefix(q) }) { return 2 }
        return n.contains(q) ? 1 : 0
    }

    enum Top: Equatable {
        case artist(Int), playlist(Int), album(Int), song(Int)
    }

    /// The one thing most likely meant: the best fit; when two fit as well, an artist
    /// before a playlist before a record before a song, and of each kind the first.
    static func top(_ q: String, artists: [String], playlists: [String], albums: [String], songs: [String]) -> Top? {
        func best(_ names: [String]) -> (Int, Int)? {
            var out: (Int, Int)?
            for (i, n) in names.enumerated() {
                let f = score(n, q)
                if f > 0 && (out == nil || f > out!.0) { out = (f, i) }
            }
            return out
        }
        var pick: (Int, Top)?
        let kinds: [((Int, Int)?, (Int) -> Top)] = [
            (best(artists), Top.artist), (best(playlists), Top.playlist), (best(albums), Top.album), (best(songs), Top.song),
        ]
        for (b, make) in kinds {
            if let (f, i) = b, pick == nil || f > pick!.0 { pick = (f, make(i)) }
        }
        return pick?.1
    }
}

extension API {
    /// Everything a search finds, here and elsewhere, ranked together.
    func everything(_ q: String, kind: String = "all", place: String = "all") async throws -> FoundAll {
        try await get("/search/everything", query: ["q": q, "kind": kind, "where": place, "limit": "40"])
    }

    /// What is on a record or a list found elsewhere.
    func foundList(_ f: Found) async throws -> FoundList {
        try await get("/search/album", query: ["place": f.place, "id": f.foundId, "kind": f.kind])
    }

    /// A song found elsewhere into the house: its record (fetching, or there already).
    func addFound(_ f: Found) async throws -> Track {
        var body: [String: Any] = ["place": f.place, "id": f.foundId, "title": f.title, "subtitle": f.subtitle]
        if let a = f.album { body["album"] = a }
        if let d = f.durationMs { body["duration_ms"] = d }
        if let u = f.url { body["url"] = u }
        return try await send("POST", "/search/add", json: body)
    }

    /// A whole list found elsewhere kept as a playlist of yours (the house fetches its
    /// songs on its own): the playlist's name.
    func takeList(_ f: Found) async throws -> String {
        let d = try await data("POST", "/search/take", json: ["place": f.place, "id": f.foundId, "kind": f.kind, "title": f.title])
        return ((try? JSONSerialization.jsonObject(with: d)) as? [String: Any])?["name"] as? String ?? f.title
    }
}
