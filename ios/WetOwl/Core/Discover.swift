import Foundation

/// A list the house made for this person overnight (GET /discover/lists): this week's
/// finds, a daily mix, the radar, ListenBrainz's lists (`lb:…`) and the rest.
struct MadeList: Decodable, Hashable {
    var slug: String
    var name: String
    var blurb: String
    var tracks: [Track]
    /// Why each song is on it, by its id.
    var why: [String: String]

    enum CodingKeys: String, CodingKey { case slug, name, blurb, tracks, why }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        slug = try c.decode(String.self, forKey: .slug)
        name = c.opt(String.self, .name) ?? ""
        blurb = c.opt(String.self, .blurb) ?? ""
        tracks = c.opt(Lossy<Track>.self, .tracks)?.items ?? []
        why = c.opt([String: String].self, .why) ?? [:]
    }
}

/// A song picked for Discover, with why (GET /discover/cards).
struct DiscoverCard: Decodable, Hashable, Identifiable {
    var track: Track
    var why: String
    var listName: String

    var id: Int { track.id }

    enum CodingKeys: String, CodingKey { case track, why, listName }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        track = try c.decode(Track.self, forKey: .track)
        why = c.opt(String.self, .why) ?? ""
        listName = c.opt(String.self, .listName) ?? ""
    }
}

/// One made list as the pages show it: the house's overnight lists and the home's picks of
/// the moment alike (as the desktop's Made).
struct Made: Hashable, Identifiable {
    var slug: String
    var name: String
    var blurb: String
    var tracks: [Track]
    /// Why each is on it (as long as `tracks`; empty where nothing was said).
    var whys: [String]

    var id: String { slug }

    /// The home's picks have no slug on the house: theirs here.
    static let home = "home:"

    init(_ l: MadeList) {
        slug = l.slug
        name = Made.titled(l.name)
        blurb = l.blurb
        tracks = l.tracks
        whys = l.tracks.map { l.why[String($0.id)] ?? "" }
    }

    init(_ s: PickSection) {
        let with = s.items.compactMap { p in p.track.map { ($0, p.why) } }
        slug = Made.home + s.id
        name = s.id == "mix" ? "Your Mix" : Made.titled(s.name)
        blurb = s.blurb
        tracks = with.map(\.0)
        whys = with.map(\.1)
    }

    /// Songs new to this person (Discover's), rather than made of their own (Home's).
    var isNew: Bool {
        slug == "weekly" || slug == "radar" || slug.hasPrefix("trend:") || (slug.hasPrefix("lb:") && slug.contains("explor"))
    }

    /// Kept whole as a playlist on the house (the home's picks cannot be).
    var keepable: Bool { !slug.hasPrefix(Made.home) }

    /// "daily mix 1" as a title: "Daily Mix 1" (small words stay small).
    static func titled(_ s: String) -> String {
        let small: Set<String> = ["a", "an", "and", "the", "of", "for", "to", "in", "on", "by", "with"]
        return s.split(separator: " ").enumerated().map { i, w in
            let word = String(w)
            if i > 0 && small.contains(word.lowercased()) { return word.lowercased() }
            guard let f = word.first, f.isLowercase else { return word }
            return f.uppercased() + word.dropFirst()
        }.joined(separator: " ")
    }

    /// A colour of its own, the same every time (for its sleeve).
    var hue: Double {
        var h: UInt64 = 1469598103934665603
        for b in slug.utf8 { h = (h ^ UInt64(b)) &* 1099511628211 }
        return Double(h % 360) / 360
    }
}

extension API {
    func madeLists() async throws -> [MadeList] {
        struct L: Decodable {
            var items: [MadeList]
            enum CodingKeys: String, CodingKey { case items }
            init(from decoder: Decoder) throws {
                let c = try decoder.container(keyedBy: CodingKeys.self)
                items = c.opt(Lossy<MadeList>.self, .items)?.items ?? []
            }
        }
        let l: L = try await get("/discover/lists")
        return l.items
    }

    /// A made list kept as a playlist of yours, as it is now: the playlist's id.
    func keepMade(_ slug: String) async throws -> Int? {
        let enc = slug.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? slug
        let d = try await data("POST", "/discover/lists/\(enc)/keep", json: [String: Any]())
        return ((try? JSONSerialization.jsonObject(with: d)) as? [String: Any])?["playlist_id"] as? Int
    }

    func discoverCards(offset: Int, limit: Int = 30) async throws -> (cards: [DiscoverCard], total: Int) {
        let p: Page<DiscoverCard> = try await get("/discover/cards", query: ["offset": String(offset), "limit": String(limit)])
        return (p.items, p.total)
    }
}
