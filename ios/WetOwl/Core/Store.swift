import Foundation
import SwiftUI

/// What the screens show: the house's last answer straight from disk, then the fresh
/// one when it comes. Nothing waits on the network to draw.
@MainActor
final class Store: ObservableObject {
    @Published private(set) var playlists: [Playlist] = []
    @Published private(set) var details: [Int: Playlist] = [:]
    @Published private(set) var home: HomePicks = HomePicks()
    @Published private(set) var history: [Track] = []
    @Published private(set) var queues: [QueueState] = []
    @Published private(set) var favourites: Set<Int> = []
    @Published private(set) var favouritesPlaylistId: Int?
    @Published private(set) var loadingPlaylists = false
    @Published private(set) var playlistsError: String?
    /// Moves on when a song arrives, so open lists can redraw it as playable.
    @Published private(set) var readyTick = 0
    /// This person's playlist folders, and the lists that fill themselves in.
    @Published private(set) var folders: [PlaylistFolder] = []
    @Published private(set) var smartLists: [SmartList] = []
    /// The lists the house made overnight, and the records that came in last.
    @Published private(set) var made: [MadeList] = []
    @Published private(set) var newAlbums: [AlbumSummary] = []
    /// The playlists on the linked services that are not playlists here yet.
    @Published private(set) var there: [ListThere] = []
    /// Who this person follows, here or on a service; nil until it is known.
    @Published private(set) var follows: [Follow]?
    /// Hearts, follows and playlists here change Spotify too.
    @Published private(set) var sendsThere = false
    /// Moves on when the linked services changed.
    @Published private(set) var servicesTick = 0

    private let api: API
    private var lastRefresh = Date.distantPast

    init(api: API) {
        self.api = api
        if let d = DiskCache.read("playlists"), let v: Lossy<Playlist> = try? API.decode(d) { playlists = v.items }
        if let d = DiskCache.read("home"), let v: HomePicks = try? API.decode(d) { home = v }
        if let d = DiskCache.read("history"), let v: Lossy<Track> = try? API.decode(d) { history = v.items }
        if let d = DiskCache.read("queues"), let v: Lossy<QueueState> = try? API.decode(d) { queues = v.items }
        if let d = DiskCache.read("made"), let v: MadeLists = try? API.decode(d) { made = v.items }
        if let d = DiskCache.read("favourites"), let v: Favourites = try? API.decode(d) {
            favourites = Set(v.trackIds)
            favouritesPlaylistId = v.playlistId
        }
    }

    /// Everything the first screens need, all at once. Skipped when it ran a moment ago.
    func refreshAll(force: Bool = false) async {
        if !force && Date().timeIntervalSince(lastRefresh) < 20 { return }
        lastRefresh = Date()
        async let a: Void = refreshPlaylists()
        async let b: Void = refreshQueues()
        async let c: Void = refreshFavourites()
        async let d: Void = refreshHistory()
        async let e: Void = refreshHome()
        async let f: Void = refreshShelves()
        async let g: Void = refreshMade()
        async let h: Void = refreshThere()
        _ = await (a, b, c, d, e, f, g, h)
    }

    /// Fetch, decode off the main thread, keep the bytes for next time.
    private func fetch<T: Decodable>(_ path: String, key: String, query: [String: String] = [:]) async throws -> T {
        let (v, d): (T, Data) = try await api.fetch(path, query: query)
        DiskCache.write(key, d)
        return v
    }

    func refreshPlaylists() async {
        loadingPlaylists = true
        defer { loadingPlaylists = false }
        do {
            let v: Lossy<Playlist> = try await fetch("/playlists", key: "playlists", query: ["services": "1"])
            playlists = v.items
            playlistsError = nil
        } catch {
            playlistsError = APIError.from(error).message
        }
    }

    // MARK: The linked services

    func refreshThere() async {
        if let l = try? await api.listsThere() { there = l }
        if let f = try? await api.follows() { follows = f }
        if let s = try? await api.linkedServices() { sendsThere = s.contains { $0.writing?.on == true } }
    }

    /// The house looked at the services, or one was linked or let go.
    func servicesChanged() async {
        servicesTick += 1
        async let a: Void = refreshPlaylists()
        async let b: Void = refreshThere()
        async let c: Void = refreshFavourites()
        _ = await (a, b, c)
    }

    /// One of a service's playlists was read again: the open copy with it.
    func mirrored(_ id: Int?) async {
        await servicesChanged()
        if let id = id, details[id] != nil { _ = try? await refreshPlaylist(id) }
    }

    /// A playlist over there made one here, its songs listed at once.
    func openThere(_ l: ListThere) async -> Int? {
        do {
            let id = try await api.openListThere(l)
            there.removeAll { $0.id == l.id }
            await refreshPlaylists()
            return id
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            return nil
        }
    }

    func follow(of name: String) -> Follow? { follows?.first { Follow.same($0.name, name) } }

    /// Followed, or not any more; on Spotify as well where that is allowed.
    func toggleFollow(_ name: String) async {
        let now = follow(of: name)
        // (followed only over there, where nothing may be changed: followed here as well)
        let on = now.map { f in !(f.here || (sendsThere && f.on.contains { $0.provider == "spotify" })) } ?? true
        do {
            let still = try await api.follow(name, on)
            if !on && !still.isEmpty { AppModel.shared.say("Still followed on \(still.joined(separator: " and "))") }
            Haptics.done()
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
        }
        if let f = try? await api.follows() { follows = f }
    }

    func refreshQueues() async {
        if let v: Lossy<QueueState> = try? await fetch("/queues", key: "queues") { queues = v.items }
    }

    func refreshHistory() async {
        if let v: Lossy<Track> = try? await fetch("/history", key: "history", query: ["limit": "30"]) {
            history = v.items
        }
    }

    func refreshHome() async {
        if let v: HomePicks = try? await fetch("/recommend/home", key: "home") { home = v }
    }

    /// The made lists (Home's Made for You, Discover's New to You) and the newest records.
    func refreshMade() async {
        if let v: MadeLists = try? await fetch("/discover/lists", key: "made") { made = v.items }
        if let p = try? await api.libraryAlbums(offset: 0, q: nil, sort: "added") { newAlbums = Array(p.items.prefix(16)) }
    }

    /// Every made list as the pages show them: the home's picks first, then the house's.
    var allMade: [Made] {
        home.sections.map(Made.init).filter { !$0.tracks.isEmpty } + made.map(Made.init).filter { !$0.tracks.isEmpty }
    }

    func madeList(_ slug: String) -> Made? { allMade.first { $0.slug == slug } }

    func refreshFavourites() async {
        if let v: Favourites = try? await fetch("/favourites", key: "favourites", query: ["services": "1"]) {
            favourites = Set(v.trackIds)
            favouritesPlaylistId = v.playlistId
        }
    }

    // MARK: One playlist

    /// The playlist as last seen: memory, else disk (decoded off the main thread: a
    /// favourites list can be fourteen thousand songs).
    func cachedPlaylist(_ id: Int) async -> Playlist? {
        if let p = details[id] { return p }
        if let p: Playlist = await Store.readCached("playlist-\(id)") {
            if details[id] == nil { details[id] = p }
            return p
        }
        return nil
    }

    nonisolated static func readCached<T: Decodable>(_ key: String) async -> T? {
        guard let d = DiskCache.read(key) else { return nil }
        return try? API.decode(d)
    }

    @discardableResult
    func refreshPlaylist(_ id: Int) async throws -> Playlist {
        let p: Playlist = try await fetch("/playlists/\(id)", key: "playlist-\(id)", query: ["services": "1"])
        details[id] = p
        return p
    }

    // MARK: Favourites

    func isFavourite(_ id: Int) -> Bool { favourites.contains(id) }

    func toggleFavourite(_ id: Int) {
        let on = !favourites.contains(id)
        if on { favourites.insert(id) } else { favourites.remove(id) }
        Haptics.tap()
        Task {
            do {
                let a = try await api.setFavourite(id, on)
                let there = a.likedThere ?? false
                if a.favourite || there { favourites.insert(id) } else { favourites.remove(id) }
                if there && !on { AppModel.shared.say("Still liked on Spotify") }
                if let pid = favouritesPlaylistId { details[pid] = nil; DiskCache.remove("playlist-\(pid)") }
            } catch {
                // Put it back as it was: the house did not take it.
                if on { favourites.remove(id) } else { favourites.insert(id) }
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    /// The playlists to reach in one tap: favourites, pinned, then the last opened.
    var quick: [Playlist] {
        let fav = playlists.filter { $0.isFavourites }
        let pinned = playlists.filter { $0.pinned && !$0.isFavourites }
        let recent = playlists
            .filter { !$0.pinned && !$0.isFavourites && $0.lastOpenedAt != nil }
            .sorted { ($0.lastOpenedAt ?? "") > ($1.lastOpenedAt ?? "") }
        let rest = playlists.filter { !$0.pinned && !$0.isFavourites && $0.lastOpenedAt == nil }
        return Array((fav + pinned + recent + rest).prefix(6))
    }

    /// A song the house was fetching has arrived.
    func markReady(_ id: Int) {
        func fix(_ list: inout [Track]) -> Bool {
            var changed = false
            for i in list.indices where list[i].id == id && list[i].streamUrl == nil {
                list[i].streamUrl = "/tracks/\(id)/stream"
                list[i].state = "ready"
                changed = true
            }
            return changed
        }
        var any = false
        for (k, var p) in details {
            if var ts = p.tracks, fix(&ts) {
                p.tracks = ts
                details[k] = p
                any = true
            }
        }
        var h = history
        if fix(&h) { history = h; any = true }
        if any { readyTick += 1 }
    }

    // MARK: Playlists of your own

    /// Folders and smart lists (the Library's other groups).
    func refreshShelves() async {
        async let f = try? api.folders()
        async let l = try? api.smartLists()
        if let v = await f { folders = v }
        if let v = await l { smartLists = v }
    }

    private func said(_ error: Error) {
        AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
    }

    /// A house change to the Library's shelves, then the lists read again.
    private func shelf(_ op: () async throws -> Void) async -> Bool {
        do {
            try await op()
            await refreshPlaylists()
            await refreshShelves()
            return true
        } catch {
            said(error)
            return false
        }
    }

    func pin(_ id: Int, _ on: Bool) async {
        if await shelf({ try await api.pinPlaylist(id, on) }) { Haptics.tap() }
    }

    func place(_ id: Int, in folder: Int?) async {
        _ = await shelf { try await api.placePlaylist(id, folder: folder) }
    }

    /// A new folder; with [filing], that playlist put in it.
    func createFolder(_ name: String, filing: Int? = nil) async {
        _ = await shelf {
            let f = try await api.createFolder(name)
            if let p = filing { try await api.placePlaylist(p, folder: f.id) }
        }
    }

    func renameFolder(_ id: Int, _ name: String) async {
        _ = await shelf { try await api.renameFolder(id, name) }
    }

    func deleteFolder(_ id: Int) async {
        _ = await shelf { try await api.deleteFolder(id) }
    }

    /// Shown in another order; the open copy is read again.
    func sort(_ id: Int, _ sort: String) async {
        do {
            try await api.sortPlaylist(id, sort)
            _ = try? await refreshPlaylist(id)
            await refreshPlaylists()
        } catch { said(error) }
    }

    func setCover(_ id: Int, image: Data?) async {
        do {
            if let d = image { try await api.setPlaylistCover(id, image: d) } else { try await api.clearPlaylistCover(id) }
            _ = try? await refreshPlaylist(id)
            await refreshPlaylists()
            AppModel.shared.say(image == nil ? "The drawn cover is back" : "New cover", icon: "photo")
        } catch { said(error) }
    }

    /// A drag in a playlist in its own order.
    func move(in id: Int, from: Int, to: Int) async {
        do {
            try await api.movePlaylistItem(id, from: from, to: to)
            _ = try? await refreshPlaylist(id)
        } catch {
            said(error)
            _ = try? await refreshPlaylist(id)
        }
    }

    /// The songs the house has not got yet, fetched.
    func fetchMissing(_ id: Int) async {
        do {
            let n = try await api.fetchPlaylist(id)
            AppModel.shared.say(n > 0 ? "Fetching \(n) song\(n == 1 ? "" : "s")" : "Every song is here already",
                                icon: "arrow.down")
        } catch { said(error) }
    }

    /// A song's tags put right; every open copy of it redrawn.
    func edited(_ t: Track) {
        for (id, var p) in details {
            guard var list = p.tracks, list.contains(where: { $0.id == t.id }) else { continue }
            for i in list.indices where list[i].id == t.id {
                var n = t
                n.pos = list[i].pos
                n.itemId = list[i].itemId
                list[i] = n
            }
            p.tracks = list
            details[id] = p
        }
        readyTick += 1
    }

    func createPlaylist(_ name: String) async -> Int? {
        do {
            let id = try await api.createPlaylist(name)
            await refreshPlaylists()
            return id
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            return nil
        }
    }

    func rename(_ id: Int, to name: String) async {
        do {
            let p = try await api.renamePlaylist(id, name)
            details[id] = p
            await refreshPlaylists()
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
        }
    }

    /// Kept on Spotify as well, or each its own again.
    func keepThere(_ id: Int, _ on: Bool) async {
        do {
            try await api.keepThere(id, on)
            AppModel.shared.say(on ? "On its way to Spotify" : "Spotify's stays as it is")
            details[id] = nil
            await refreshPlaylists()
            _ = try? await refreshPlaylist(id)
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
        }
    }

    func delete(_ id: Int, there: Bool = false) async -> Bool {
        do {
            try await api.deletePlaylist(id, there: there)
            details[id] = nil
            DiskCache.remove("playlist-\(id)")
            playlists.removeAll { $0.id == id }
            await refreshPlaylists()
            return true
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            return false
        }
    }

    func remove(_ trackIds: [Int], from id: Int) async {
        do {
            let p = try await api.removeFromPlaylist(id, trackIds: trackIds)
            details[id] = p
            if id == favouritesPlaylistId {
                // (liked on a service as well, some may stay)
                _ = try? await refreshPlaylist(id)
                await refreshFavourites()
            }
            readyTick += 1
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
        }
    }

    /// Put on or take off a playlist from the sheet; the open copy is refetched.
    func setOn(_ playlistId: Int, trackIds: [Int], _ on: Bool) async -> Bool {
        do {
            if on {
                try await api.addToPlaylist(playlistId, trackIds: trackIds)
            } else {
                _ = try await api.removeFromPlaylist(playlistId, trackIds: trackIds)
            }
            if playlistId == favouritesPlaylistId {
                for t in trackIds {
                    if on { favourites.insert(t) } else { favourites.remove(t) }
                }
            }
            details[playlistId] = nil
            DiskCache.remove("playlist-\(playlistId)")
            return true
        } catch {
            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            return false
        }
    }

    func noteQueues(_ q: QueueState) {
        if let i = queues.firstIndex(where: { $0.id == q.id }) {
            var s = queues[i]
            s.cursorIndex = q.cursorIndex
            s.total = q.total
            queues[i] = s
        }
    }

    func clear() {
        playlists = []
        details = [:]
        home = HomePicks()
        history = []
        queues = []
        favourites = []
        favouritesPlaylistId = nil
        there = []
        follows = nil
        lastRefresh = .distantPast
    }
}

/// The house's made lists as GET /discover/lists sends them.
struct MadeLists: Decodable {
    var items: [MadeList]
    enum CodingKeys: String, CodingKey { case items }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = c.opt(Lossy<MadeList>.self, .items)?.items ?? []
    }
}
