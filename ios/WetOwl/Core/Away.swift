import Foundation

/// Where a song that is not on the house yet was found. A song carrying this has a number
/// of its own below zero, until the house has given it one (Player.housed).
struct Away: Hashable {
    var place: String
    var id: String
    var title: String
    var subtitle: String
    var album: String?
    var durationMs: Int?
    var url: String?
    var cover: String?
    var unavailable: String?

    /// The YouTube video it is.
    var video: String? { (place == "ytmusic" || place == "youtube") && Tube.isVideo(id) ? id : nil }

    /// The same number every time for the same song: rows keep their place on screen.
    var number: Int {
        var h: UInt64 = 0xcbf2_9ce4_8422_2325
        for b in "\(place):\(id)".utf8 { h = (h ^ UInt64(b)) &* 0x100_0000_01b3 }
        return -Int(h & 0x3fff_ffff_ffff_ffff) - 1
    }

    /// As the house is told of it.
    var body: [String: Any] {
        var b: [String: Any] = ["place": place, "id": id, "title": title, "subtitle": subtitle]
        if let a = album { b["album"] = a }
        if let d = durationMs { b["duration_ms"] = d }
        if let u = url { b["url"] = u }
        return b
    }
}

extension Track {
    init(away a: Away) {
        let who = a.subtitle.components(separatedBy: " · ").first ?? ""
        self.init(id: a.number, title: a.title,
                  artists: who.components(separatedBy: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty },
                  album: a.album, durationMs: a.durationMs, state: "pending")
        away = a
        mine = false
    }

    /// Not on the house at all yet.
    var isOutside: Bool { id < 0 }
}

extension Found {
    /// The song as every list shows one: the house's own record of it where it has one.
    var asTrack: Track {
        if var t = track {
            t.mine = mine ?? (place == "library")
            return t
        }
        return Track(away: Away(place: place, id: foundId, title: title, subtitle: subtitle, album: album,
                                durationMs: durationMs, url: url, cover: coverUrl, unavailable: unavailable))
    }
}

extension RemoteHit {
    var asTrack: Track {
        Track(away: Away(place: "ytmusic", id: videoId, title: title, subtitle: artists.joined(separator: ", "),
                         album: album, durationMs: durationMs, cover: coverUrl))
    }
}

/// One list out of what the library has and what was found elsewhere.
enum SearchMix {
    private static func plain(_ s: String) -> String {
        s.lowercased().filter { $0.isLetter || $0.isNumber }
    }

    /// The same recording, near enough: its name, its first artist, its length.
    static func same(_ a: Track, _ b: Track) -> Bool {
        guard plain(a.name) == plain(b.name), plain(a.artists.first ?? "") == plain(b.artists.first ?? "") else { return false }
        guard let x = a.durationMs, let y = b.durationMs else { return true }
        return abs(x - y) <= 4000
    }

    /// Yours first, then the rest: YouTube Music's in its own order, then the other
    /// places'. A song is there once, as the house's record of it where there is one.
    static func songs(library: [Track], found: [Found]) -> [Track] {
        var out: [Track] = library.filter { $0.mine != false }
        func add(_ t: Track) {
            if !out.contains(where: { $0.id == t.id || same($0, t) }) { out.append(t) }
        }
        let plays = found.filter { $0.plays && $0.place != "library" }
        for f in plays where f.place == "ytmusic" { add(f.asTrack) }
        library.filter { $0.mine == false }.forEach(add)
        for f in plays where f.place != "ytmusic" && f.unavailable == nil { add(f.asTrack) }
        // What can't be had goes last: it is there to be read, not played.
        for f in plays where f.place != "ytmusic" && f.unavailable != nil { add(f.asTrack) }
        return out
    }
}

/// The house's number for each song asked about, or why there is none.
struct LinedUp: Decodable {
    struct One: Decodable {
        var track: Track?
        var why: String?
    }
    var items: [One]
}

extension API {
    /// Songs found elsewhere about to be played: the house's records of them. It asks
    /// nobody and puts nothing in the library: hearing them does that.
    func lineUp(_ away: [Away]) async throws -> [LinedUp.One] {
        var out: [LinedUp.One] = []
        for from in stride(from: 0, to: away.count, by: 200) {
            let part = away[from..<min(from + 200, away.count)]
            let a: LinedUp = try await send("POST", "/search/line-up", json: ["items": part.map(\.body)])
            out += a.items
        }
        guard out.count == away.count else { throw APIError(status: -1, message: "The house lost count of the songs") }
        return out
    }

    /// Which YouTube video each song the house is still to fetch comes from.
    func videos(_ ids: [Int]) async throws -> [Int: String] {
        struct Answer: Decodable { var videos: [String: String] }
        // Read as it is: the keys are numbers, not names to be respelt.
        let d = try await data("GET", "/search/videos", query: ["tracks": ids.map(String.init).joined(separator: ",")])
        let a = try JSONDecoder().decode(Answer.self, from: d)
        return Dictionary(a.videos.compactMap { k, v in Int(k).map { ($0, v) } }, uniquingKeysWith: { x, _ in x })
    }

    /// A song of the house's into this person's library.
    func own(_ trackId: Int) async throws {
        _ = try await data("POST", "/search/add", json: ["place": "library", "id": String(trackId)])
    }

    func tubeClient() async -> TubeClient? {
        guard let d = try? await data("GET", "/search/tube") else { return nil }
        return TubeClient(house: d)
    }
}
