import Foundation

/// A folder of playlists (this person's).
struct PlaylistFolder: Decodable, Identifiable, Hashable {
    var id: Int
    var name: String
    var count: Int

    enum CodingKeys: String, CodingKey { case id, name, count }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int.self, forKey: .id)
        name = c.opt(String.self, .name) ?? ""
        count = c.opt(Int.self, .count) ?? 0
    }
}

/// A list that fills itself in (never played, loved and lost, the decades…).
struct SmartList: Decodable, Identifiable, Hashable {
    var id: String
    var name: String
    var blurb: String
    var count: Int

    enum CodingKeys: String, CodingKey { case id, name, blurb, count }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = c.opt(String.self, .name) ?? ""
        blurb = c.opt(String.self, .blurb) ?? ""
        count = c.opt(Int.self, .count) ?? 0
    }
}

/// Where a letter starts in the whole library, in one order.
struct LetterMark: Decodable, Hashable, Identifiable {
    var letter: String
    var offset: Int
    var count: Int
    var id: String { letter }
}

/// The orders a playlist can be shown in: the house's name, the menu's words (as the
/// desktop's Sort By).
enum PlaylistSort {
    static let all: [(key: String, label: String)] = [
        ("added_desc", "Recently Added"),
        ("added_asc", "Oldest Added"),
        ("manual", "Your Order"),
        ("title", "Title"),
        ("artist", "Artist"),
        ("album", "Album"),
        ("year", "Year"),
        ("duration", "Length"),
        ("bpm", "Tempo"),
    ]
}

private struct Items<T: Decodable>: Decodable {
    var items: [T]
    enum CodingKeys: String, CodingKey { case items }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = c.opt(Lossy<T>.self, .items)?.items ?? []
    }
}

extension API {
    // MARK: Folders and pins

    func folders() async throws -> [PlaylistFolder] {
        let v: Items<PlaylistFolder> = try await get("/playlist-folders")
        return v.items
    }

    func createFolder(_ name: String) async throws -> PlaylistFolder {
        try await send("POST", "/playlist-folders", json: ["name": name])
    }

    func renameFolder(_ id: Int, _ name: String) async throws {
        _ = try await data("PATCH", "/playlist-folders/\(id)", json: ["name": name])
    }

    func deleteFolder(_ id: Int) async throws {
        _ = try await data("DELETE", "/playlist-folders/\(id)")
    }

    /// Filed in a folder, or out of any (nil).
    func placePlaylist(_ id: Int, folder: Int?) async throws {
        _ = try await data("POST", "/playlists/\(id)/place", json: ["folder_id": folder.map { $0 as Any } ?? NSNull()])
    }

    func pinPlaylist(_ id: Int, _ pinned: Bool) async throws {
        _ = try await data("POST", "/playlists/\(id)/pin", json: ["pinned": pinned])
    }

    // MARK: A playlist's order, cover, songs

    func sortPlaylist(_ id: Int, _ sort: String) async throws {
        _ = try await data("PATCH", "/playlists/\(id)", json: ["sort": sort])
    }

    /// A drag in a playlist kept in its own order: `to` counted with the row lifted out.
    func movePlaylistItem(_ id: Int, from: Int, to: Int) async throws {
        _ = try await data("POST", "/playlists/\(id)/move", json: ["from": from, "to": to])
    }

    /// A picture of your own (the house checks it is one).
    func setPlaylistCover(_ id: Int, image: Data) async throws {
        _ = try await data("POST", "/playlists/\(id)/cover", raw: image, timeout: 120)
    }

    /// The drawn cover back.
    func clearPlaylistCover(_ id: Int) async throws {
        _ = try await data("DELETE", "/playlists/\(id)/cover")
    }

    /// Its songs the house has not got yet, fetched: how many went in line.
    func fetchPlaylist(_ id: Int) async throws -> Int {
        let d = try await data("POST", "/playlists/\(id)/download")
        return ((try? JSONSerialization.jsonObject(with: d)) as? [String: Any])?["queued"] as? Int ?? 0
    }

    /// Songs that would fit it, from the library.
    func suggested(for id: Int) async throws -> [Track] {
        let v: Items<Track> = try await get("/playlists/\(id)/suggested", query: ["limit": "20"])
        return v.items
    }

    // MARK: Smart lists

    func smartLists() async throws -> [SmartList] {
        struct All: Decodable {
            var lists: [SmartList]
            var decades: [SmartList]
            enum CodingKeys: String, CodingKey { case lists, decades }
            init(from decoder: Decoder) throws {
                let c = try decoder.container(keyedBy: CodingKeys.self)
                lists = c.opt(Lossy<SmartList>.self, .lists)?.items ?? []
                decades = c.opt(Lossy<SmartList>.self, .decades)?.items ?? []
            }
        }
        let a: All = try await get("/library/smart")
        return a.lists + a.decades
    }

    func smartList(_ id: String) async throws -> [Track] {
        let enc = id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? id
        let v: Items<Track> = try await get("/library/smart/\(enc)", query: ["limit": "500"])
        return v.items
    }

    // MARK: A song's tags, the library's letters

    /// The fields given change, the rest stay; the song as it now is.
    func editTrack(_ id: Int, title: String, artists: [String], album: String?, year: Int?) async throws -> Track {
        var body: [String: Any] = ["title": title, "artists": artists, "album": album.map { $0 as Any } ?? NSNull()]
        if let y = year { body["release_year"] = y }
        return try await send("PATCH", "/tracks/\(id)", json: body)
    }

    /// Where each letter starts in the library ordered by `sort` (title, artist, album).
    func letters(_ path: String, sort: String) async throws -> [LetterMark] {
        struct I: Decodable {
            var letters: [LetterMark]
            enum CodingKeys: String, CodingKey { case letters }
            init(from decoder: Decoder) throws {
                let c = try decoder.container(keyedBy: CodingKeys.self)
                letters = c.opt(Lossy<LetterMark>.self, .letters)?.items ?? []
            }
        }
        let i: I = try await get("\(path)/index", query: ["sort": sort, "ready_only": "true"])
        return i.letters
    }

    /// The parts of a record the house has not got, fetched: (queued, not matched).
    func fillAlbum(album: String?, artist: String?, remoteId: String?) async throws -> (queued: Int, unmatched: Int) {
        var body: [String: Any] = [:]
        if let a = album { body["album"] = a }
        if let a = artist { body["artist"] = a }
        if let r = remoteId { body["remote_id"] = r }
        let d = try await data("POST", "/library/albums/fill", json: body, timeout: 120)
        let o = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
        return (o?["queued"] as? Int ?? 0, o?["not_matched"] as? Int ?? 0)
    }
}
