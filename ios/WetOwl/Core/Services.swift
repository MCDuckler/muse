import Foundation

/// Where a playlist comes from (`source` on /playlists): a linked service.
struct ListSource: Decodable, Hashable {
    var provider: String
    var label: String
    /// Whose it is over there.
    var owner: String?
    /// The service's own list of what this person likes.
    var liked: Bool
    var syncedAt: String?
    /// Why it is not in step, when it is not.
    var trouble: String?
    var url: String?
    /// Made here, and kept there as well.
    var bornHere: Bool

    enum CodingKeys: String, CodingKey { case provider, label, owner, liked, syncedAt, trouble, url, bornHere }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        provider = try c.decode(String.self, forKey: .provider)
        label = c.opt(String.self, .label) ?? provider.capitalized
        owner = c.opt(String.self, .owner)
        liked = c.opt(Bool.self, .liked) ?? false
        syncedAt = c.opt(String.self, .syncedAt)
        trouble = c.opt(String.self, .trouble)
        url = c.opt(String.self, .url)
        bornHere = c.opt(Bool.self, .bornHere) ?? false
    }

    /// "Spotify · by Anna · read 5 min ago · 2 not here"
    func line(missing: Int) -> String {
        var parts = [label]
        if let o = owner, !o.isEmpty, !liked, o != label { parts.append("by \(o)") }
        if let t = trouble {
            parts.append(t)
        } else if let at = HouseTime.ago(syncedAt) {
            parts.append("read \(at)")
        }
        if missing > 0 { parts.append("\(missing) not here") }
        return parts.joined(separator: " · ")
    }
}

/// A song that is on a playlist and not here: its name, where it stands there, and why.
struct MissingSong: Decodable, Hashable, Identifiable {
    var pos: Int
    var title: String
    var artists: [String]
    var reason: String

    var id: Int { pos }
    var artistLine: String { artists.joined(separator: ", ") }

    enum CodingKeys: String, CodingKey { case pos, title, artists, reason }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        pos = try c.decode(Int.self, forKey: .pos)
        title = c.opt(String.self, .title) ?? "A song with no name"
        artists = c.opt([String].self, .artists) ?? []
        reason = c.opt(String.self, .reason) ?? "Not here"
    }

    /// Where the missing songs show among `shown` rows: in the list's own order each at its
    /// place there (`pos` counts the whole list), in another order after the rest. A missing
    /// one is `shown` + its index.
    static func placed(shown: Int, missing: [Int], ownOrder: Bool) -> [Int] {
        var out = Array(0..<shown)
        for (k, pos) in missing.enumerated() {
            out.insert(shown + k, at: ownOrder ? min(max(pos, 0), out.count) : out.count)
        }
        return out
    }
}

/// What a missing song could be.
struct SongGuess: Decodable, Hashable, Identifiable {
    var videoId: String
    var title: String
    var artists: [String]
    var album: String?
    var durationMs: Int?

    var id: String { videoId }

    enum CodingKeys: String, CodingKey { case videoId, title, artists, album, durationMs }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        videoId = try c.decode(String.self, forKey: .videoId)
        title = c.opt(String.self, .title) ?? "Untitled"
        artists = c.opt([String].self, .artists) ?? []
        album = c.opt(String.self, .album)
        durationMs = c.opt(Int.self, .durationMs)
    }
}

/// A playlist on a linked service that is not one here yet: it becomes one when opened.
struct ListThere: Decodable, Hashable, Identifiable {
    var provider: String
    var remoteId: String
    var name: String
    var label: String
    var owner: String?
    var mine: Bool
    var count: Int?
    var image: String?

    var id: String { "\(provider):\(remoteId)" }

    enum CodingKeys: String, CodingKey { case provider, remoteId, name, label, owner, mine, count, image }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        provider = try c.decode(String.self, forKey: .provider)
        remoteId = try c.decode(String.self, forKey: .remoteId)
        name = c.opt(String.self, .name) ?? ""
        label = c.opt(String.self, .label) ?? provider.capitalized
        owner = c.opt(String.self, .owner)
        mine = c.opt(Bool.self, .mine) ?? false
        count = c.opt(Int.self, .count)
        image = c.opt(String.self, .image)
    }

    var subtitle: String {
        var parts: [String] = []
        if let n = count { parts.append("\(n) song\(n == 1 ? "" : "s")") }
        if let o = owner, !mine, o != label { parts.append(o) }
        parts.append(label)
        return parts.joined(separator: " · ")
    }
}

/// An artist this person follows, here or on a service.
struct Follow: Decodable, Hashable {
    struct Place: Decodable, Hashable {
        var provider: String
        var remoteId: String
        /// A follow of the house's own, not one read from the service.
        var here: Bool
    }

    var name: String
    /// Followed on the house: its feed watches them.
    var here: Bool
    var on: [Place]

    enum CodingKeys: String, CodingKey { case name, here, on }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        here = c.opt(Bool.self, .here) ?? false
        on = c.opt(Lossy<Place>.self, .on)?.items ?? []
    }

    /// Two spellings of one name: case, spaces and marks set aside, as the house does.
    static func same(_ a: String, _ b: String) -> Bool {
        func fold(_ s: String) -> String { String(s.lowercased().filter { $0.isLetter || $0.isNumber }) }
        let x = fold(a), y = fold(b)
        return x.isEmpty || y.isEmpty ? a.lowercased() == b.lowercased() : x == y
    }
}

/// A linked service, or one that could be, as /linked/all tells it.
struct LinkedService: Decodable, Hashable, Identifiable {
    var provider: String
    var label: String
    var linked: Bool
    var name: String?
    var listsHere: Int
    var troubled: Int
    var checkedAt: String?
    var error: String?
    /// How it is linked: `name`, `browser`, or a sign-in this app has no page for.
    var signIn: String
    var configured: Bool
    var hint: String
    /// The house keeps it in step by itself.
    var keepsUp: Bool
    var needsRelink: Bool
    var endsAt: String?
    /// How changing things there goes (only Spotify's, and only linked).
    var writing: Writing?

    var id: String { provider }

    enum CodingKeys: String, CodingKey {
        case provider, label, linked, name, listsHere, troubled, checkedAt, error, signIn, configured, hint
        case keepsUp, needsRelink, endsAt, writing
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        provider = try c.decode(String.self, forKey: .provider)
        label = c.opt(String.self, .label) ?? provider.capitalized
        linked = c.opt(Bool.self, .linked) ?? false
        name = c.opt(String.self, .name)
        listsHere = c.opt(Int.self, .listsHere) ?? 0
        troubled = c.opt(Int.self, .troubled) ?? 0
        checkedAt = c.opt(String.self, .checkedAt)
        error = c.opt(String.self, .error)
        signIn = c.opt(String.self, .signIn) ?? ""
        configured = c.opt(Bool.self, .configured) ?? false
        hint = c.opt(String.self, .hint) ?? ""
        keepsUp = c.opt(Bool.self, .keepsUp) ?? false
        needsRelink = c.opt(Bool.self, .needsRelink) ?? false
        endsAt = c.opt(String.self, .endsAt)
        writing = c.opt(Writing.self, .writing)
    }

    /// The days its sign-in has left, once they are few.
    var endsIn: Int? {
        guard let d = HouseTime.date(endsAt) else { return nil }
        let s = d.timeIntervalSinceNow
        return s > 0 && s < 14 * 86_400 ? max(1, Int(s / 86_400)) : nil
    }

    /// How it goes in one line, and whether it wants something done.
    var state: (line: String, wants: Bool) {
        if needsRelink && endsIn == nil {
            return ("Its sign-in ended, or does not allow all it should. Link it again.", true)
        }
        if let e = error { return (e, true) }
        var parts: [String] = []
        if let at = HouseTime.ago(checkedAt) {
            parts.append("Checked \(at)")
        } else {
            parts.append(keepsUp ? "Not checked yet" : "Read when you add or update a playlist")
        }
        if listsHere > 0 { parts.append("\(listsHere) playlist\(listsHere == 1 ? "" : "s") here") }
        if troubled > 0 { parts.append("\(troubled) could not be read") }
        if let d = endsIn {
            parts.append("sign-in ends in \(d) day\(d == 1 ? "" : "s")")
            return (parts.joined(separator: " · "), true)
        }
        return (parts.joined(separator: " · "), false)
    }
}

/// Hearts, follows and playlists changed on Spotify as well.
struct Writing: Decodable, Hashable {
    var on: Bool
    /// The sign-in allows it.
    var allowed: Bool
    var error: String?
    /// Changes on their way; held until a person says yes; turned down.
    var waiting: Int
    var held: Int
    var failed: Int
    /// Hearts given here before it was on.
    var heartsUnsent: Int
    /// (In the preview.) This person's own playlists there, and those open here.
    var lists: Int
    var listsHere: Int

    enum CodingKeys: String, CodingKey { case on, allowed, error, waiting, held, failed, heartsUnsent, lists, listsHere }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        on = c.opt(Bool.self, .on) ?? false
        allowed = c.opt(Bool.self, .allowed) ?? false
        error = c.opt(String.self, .error)
        waiting = c.opt(Int.self, .waiting) ?? 0
        held = c.opt(Int.self, .held) ?? 0
        failed = c.opt(Int.self, .failed) ?? 0
        heartsUnsent = c.opt(Int.self, .heartsUnsent) ?? 0
        lists = c.opt(Int.self, .lists) ?? 0
        listsHere = c.opt(Int.self, .listsHere) ?? 0
    }

    /// What saying yes to it means.
    var promise: String {
        var s = "From then on a heart or a follow here is one on Spotify too, and your own playlists there (\(lists), \(listsHere) open here) can be edited here. Nothing is sent now. Each change is listed here and can be undone, and many songs taken off at once wait for your yes."
        if heartsUnsent > 0 {
            s += " Your \(heartsUnsent) heart\(heartsUnsent == 1 ? "" : "s") not liked there stay\(heartsUnsent == 1 ? "s" : "") here until you send them."
        }
        if !allowed { s += " Spotify asks you to allow it in the browser." }
        return s
    }
}

/// One change sent to Spotify, or on its way.
struct SentChange: Decodable, Hashable, Identifiable {
    var id: Int
    var kind: String
    var state: String
    var name: String?
    var playlist: String?
    var origin: String
    var error: String?
    var madeAt: String?
    var canUndo: Bool

    enum CodingKeys: String, CodingKey { case id, kind, state, name, playlist, origin, error, madeAt, canUndo }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int.self, forKey: .id)
        kind = c.opt(String.self, .kind) ?? ""
        state = c.opt(String.self, .state) ?? ""
        name = c.opt(String.self, .name)
        playlist = c.opt(String.self, .playlist)
        origin = c.opt(String.self, .origin) ?? "here"
        error = c.opt(String.self, .error)
        madeAt = c.opt(String.self, .madeAt)
        canUndo = c.opt(Bool.self, .canUndo) ?? false
    }

    /// "“Glue” put on Late"
    var what: String {
        let n = "“\(name ?? "a song")”", l = playlist ?? "a playlist"
        switch kind {
        case "like": return "Liked \(n)"
        case "unlike": return "No longer liked: \(n)"
        case "follow": return "Followed \(n)"
        case "unfollow": return "No longer followed: \(n)"
        case "add": return "\(n) put on \(l)"
        case "remove": return "\(n) taken off \(l)"
        case "move": return "\(n) moved on \(l)"
        case "rename": return "A playlist renamed \(n)"
        case "create": return "Playlist \(n) made"
        case "delete": return "Playlist \(n) deleted"
        case "undelete": return "Playlist \(n) back"
        default: return n
        }
    }

    /// "on Spotify · on the way · 5 min ago"
    var how: String {
        var parts: [String] = []
        if origin == "there" { parts.append("on Spotify") }
        switch state {
        case "waiting": parts.append("on the way")
        case "held": parts.append("waits for your yes")
        case "lacking": parts.append("Spotify has not got it")
        case "undone": parts.append("undone")
        case "failed": parts.append(error ?? "turned down")
        default: break
        }
        if let at = HouseTime.ago(madeAt) { parts.append(at) }
        return parts.joined(separator: " · ")
    }
}

/// What keeping a playlist on Spotify as well would take.
struct KeepPlan: Decodable, Hashable {
    var songs: Int
    var known: Int
    var toFind: Int

    var words: String {
        "A private playlist is made there with its \(songs) song\(songs == 1 ? "" : "s"). \(known) known there already\(toFind > 0 ? ", \(toFind) to be looked for" : ""). Songs Spotify has not got stay here only. From then on a change on either side is made on both."
    }
}

/// A playlist on a service the house does not keep up by itself, with its copy here.
struct RemoteList: Decodable, Hashable, Identifiable {
    struct Copy: Decodable, Hashable {
        var playlistId: Int
    }

    var remoteId: String
    var name: String
    var count: Int?
    var mirror: Copy?

    var id: String { remoteId }

    enum CodingKeys: String, CodingKey { case remoteId, name, count, mirror }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        remoteId = try c.decode(String.self, forKey: .remoteId)
        name = c.opt(String.self, .name) ?? remoteId
        count = c.opt(Int.self, .count)
        mirror = c.opt(Copy.self, .mirror)
    }
}

/// The house's moments: ISO 8601, with or without parts of a second.
enum HouseTime {
    static func date(_ iso: String?) -> Date? {
        guard let s = iso else { return nil }
        // (parts of a second as Python writes them, six digits, are more than the parser takes)
        let whole = s.replacingOccurrences(of: "\\.[0-9]+", with: "", options: .regularExpression)
        return ISO8601DateFormatter().date(from: whole)
    }

    static func ago(_ iso: String?) -> String? {
        guard let d = date(iso) else { return nil }
        let s = max(0, Int(-d.timeIntervalSinceNow))
        switch s {
        case 0..<120: return "just now"
        case 120..<7200: return "\(s / 60) min ago"
        case 7200..<172_800: return "\(s / 3600) hours ago"
        default: return "\(s / 86_400) days ago"
        }
    }
}

/// `{"items": […]}`, a broken one left out.
private struct Listed<T: Decodable>: Decodable {
    var items: [T]
    enum CodingKeys: String, CodingKey { case items }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = c.opt(Lossy<T>.self, .items)?.items ?? []
    }
}

extension API {
    private func list<T: Decodable>(_ path: String, query: [String: String] = [:]) async throws -> [T] {
        let v: Listed<T> = try await get(path, query: query)
        return v.items
    }

    func linkedServices() async throws -> [LinkedService] { try await list("/linked/all") }

    /// The house asked to look at the services now; it says `services_checked` when it has.
    func checkServices() async throws { _ = try await data("POST", "/linked/all/check") }

    func listsThere() async throws -> [ListThere] { try await list("/linked/all/lists") }

    /// A playlist over there made one here: its id.
    func openListThere(_ l: ListThere) async throws -> Int {
        struct Opened: Decodable { var playlistId: Int }
        let a: Opened = try await send("POST", "/linked/all/open", json: ["provider": l.provider, "remote_id": l.remoteId])
        return a.playlistId
    }

    func follows() async throws -> [Follow] { try await list("/linked/all/follows") }

    /// Follow an artist, or stop; the services they are still followed on, which may not be
    /// changed from here.
    func follow(_ name: String, _ on: Bool) async throws -> [String] {
        struct Said: Decodable { var stillThere: Bool?; var stillOn: [String]? }
        let a: Said = try await send("POST", "/linked/all/follow", json: ["name": name, "following": on])
        // (a house from before the other services were kept in step says only that it is)
        return a.stillOn ?? (a.stillThere == true ? ["Spotify"] : [])
    }

    // Changing things on Spotify as well.

    func writingPreview() async throws -> Writing { try await get("/linked/all/writing/preview") }

    func setWriting(_ on: Bool) async throws { _ = try await data("POST", "/linked/all/writing", json: ["on": on]) }

    /// The many changes held back: sent, or put back here.
    func heldChanges(send: Bool) async throws { _ = try await data("POST", "/linked/all/writing/held", json: ["send": send]) }

    /// The older hearts liked there too.
    func sendHearts() async throws { _ = try await data("POST", "/linked/all/writing/hearts") }

    func sentChanges() async throws -> [SentChange] { try await list("/linked/all/writing/log") }

    func undoSent(_ id: Int) async throws { _ = try await data("POST", "/linked/all/writing/log/\(id)/undo") }

    func keepPlan(_ playlist: Int) async throws -> KeepPlan { try await get("/linked/all/keep/\(playlist)") }

    /// A playlist kept on Spotify as well, or each its own again.
    func keepThere(_ playlist: Int, _ on: Bool) async throws { _ = try await data(on ? "POST" : "DELETE", "/linked/all/keep/\(playlist)") }

    func guesses(playlist: Int, pos: Int) async throws -> [SongGuess] {
        try await list("/spotify/playlists/\(playlist)/suggestions", query: ["pos": String(pos)])
    }

    /// The missing song at `pos` is this one: said once, kept for good.
    func resolveMissing(playlist: Int, pos: Int, videoId: String) async throws {
        _ = try await data("POST", "/spotify/playlists/\(playlist)/unmatched/\(pos)/resolve", json: ["video_id": videoId])
    }

    /// The page that links Spotify, for the browser; with `write`, one that also allows
    /// changing things there.
    func spotifySignIn(write: Bool = false) async throws -> URL {
        struct Page: Decodable { var url: String }
        let p: Page = try await get("/spotify/authorize", query: write ? ["write": "1"] : [:])
        guard let u = URL(string: p.url) else { throw APIError(status: -1, message: "Bad address") }
        return u
    }

    func linkService(_ provider: String, handle: String) async throws {
        _ = try await data("POST", "/linked/\(provider)", json: ["handle": handle], timeout: 60)
    }

    /// Its playlists here stay as they are with `keep`, or go with it.
    func unlinkService(_ provider: String, keep: Bool) async throws {
        _ = try await data("DELETE", provider == "spotify" ? "/spotify/account" : "/linked/\(provider)",
                           query: ["lists": keep ? "keep" : "remove"])
    }

    func remoteLists(_ provider: String) async throws -> [RemoteList] { try await list("/linked/\(provider)/playlists") }

    func takeList(_ provider: String, _ l: RemoteList) async throws {
        _ = try await data("POST", "/linked/\(provider)/sync", json: ["remote_id": l.remoteId, "name": l.name])
    }

    /// A cover the house keeps, or a picture elsewhere.
    func anyCover(_ url: String?, size: String) -> URL? {
        guard let u = url, !u.isEmpty else { return nil }
        return u.hasPrefix("/") ? self.url(u, ["size": size]) : remoteImage(u)
    }
}
