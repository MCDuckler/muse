import SwiftUI

/// Search, as the desktop has it: the one thing most likely meant, then songs, records,
/// artists and playlists, each one list whether it is in the library or not — yours first,
/// then YouTube Music's, then the other places'. A song plays at once wherever it is; a
/// check or a plus says whether it is yours. In Library leaves the rest out.
struct SearchView: View {
    enum Kind: String, CaseIterable, Identifiable {
        case all = "All", songs = "Songs", albums = "Albums", artists = "Artists", playlists = "Playlists", mine = "In Library"
        var id: String { rawValue }
    }

    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var store: Store
    @State private var text = ""
    @State private var kind = Kind.all
    @State private var asked = ""
    @State private var songs: [Track] = []
    @State private var albums: [AlbumSummary] = []
    @State private var artists: [ArtistSummary] = []
    /// What YouTube Music found (asked on its own: it answers first), and everybody.
    @State private var tube: FoundAll?
    @State private var found: FoundAll?
    @State private var foundError: String?
    @State private var lookingHere = false
    @State private var lookingAway = false
    @State private var error: String?
    @State private var recents: [String] = UserDefaults.standard.stringArray(forKey: Keys.recentSearches) ?? []

    private var q: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var playlists: [Playlist] {
        let l = q.lowercased()
        guard !l.isEmpty else { return [] }
        return store.playlists.filter { $0.shownName.lowercased().contains(l) }
    }

    private var away: [Found] {
        guard kind != .mine else { return [] }
        let lead = tube?.items ?? []
        let had = Set(lead.map(\.id))
        return (lead + (found?.items ?? []).filter { !had.contains($0.id) }).filter { $0.place != "library" }
    }

    private var rows: [Track] {
        kind == .mine ? songs.filter { player.isMine($0) } : SearchMix.songs(library: songs, found: away)
    }

    /// A record or an artist, from the library or not.
    private struct Card: Identifiable {
        let id: String
        let url: URL?
        let title: String
        let subtitle: String
        let route: Route
    }

    private var records: [Card] {
        var out = albums.map { a in
            Card(id: "l\(a.id)", url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, title: a.name, subtitle: a.artist,
                 route: .album(AlbumRef(name: a.name, artist: a.artist, remoteId: nil)))
        }
        var had = Set(albums.map { "\($0.name)|\($0.artist)".lowercased() })
        for f in away where f.kind == "album" && had.insert("\(f.title)|\(f.subtitle)".lowercased()).inserted {
            out.append(card(f))
        }
        return out
    }

    private var lists: [Card] { away.filter { $0.kind == "playlist" }.map(card) }

    private func card(_ f: Found) -> Card {
        Card(id: f.id, url: f.coverUrl.flatMap(app.api.picture), title: f.title,
             subtitle: [f.subtitle, f.place == "ytmusic" ? "" : Found.placeName(f.place)].filter { !$0.isEmpty }.joined(separator: " · "),
             route: .found(f))
    }

    private var people: [Card] {
        var out = artists.map { a in
            Card(id: "l\(a.id)", url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, title: a.name,
                 subtitle: "\(a.tracks) songs", route: .artist(a.name))
        }
        var had = Set(artists.map { $0.name.lowercased() })
        for f in away where f.kind == "artist" && had.insert(f.title.lowercased()).inserted {
            out.append(Card(id: f.id, url: f.coverUrl.flatMap(app.api.picture), title: f.title, subtitle: "Artist", route: .artist(f.title)))
        }
        // An artist nobody listed, but whose songs came: named outright.
        if let t = rows.first(where: { $0.artists.first.map { SearchFit.score($0, q) == 4 } ?? false }), let n = t.artists.first,
           had.insert(n.lowercased()).inserted {
            out.append(Card(id: "n\(n)", url: app.api.coverURL(t, small: false), title: n, subtitle: "Artist", route: .artist(n)))
        }
        return out
    }

    var body: some View {
        NavigationStack(path: $router.search) {
            List {
                if q.isEmpty {
                    recentSection
                } else {
                    kindChips
                    answers
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .scrollDismissesKeyboard(.immediately)
            .background(Theme.ground)
            .navigationTitle("Search")
            .searchable(text: $text, placement: .navigationBarDrawer(displayMode: .always),
                        prompt: "Songs, artists, records, playlists")
            .autocorrectionDisabled(true)
            .textInputAutocapitalization(.never)
            .onSubmit(of: .search) { remember(text) }
            .task(id: text) { await search(text) }
            .navigationDestination(for: Route.self) { RouteView(route: $0) }
        }
        .onAppear { if DemoScreen.name == "search" && text.isEmpty { text = "light" } }
    }

    // MARK: Pieces

    private var kindChips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(Kind.allCases) { k in
                    Button {
                        Haptics.tap()
                        kind = k
                    } label: {
                        Text(k.rawValue)
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(k == kind ? Theme.ground : Theme.soft)
                            .padding(.horizontal, 13)
                            .frame(height: 32)
                            .background(Capsule().fill(k == kind ? Theme.high : Theme.raised))
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(k == kind ? .isSelected : [])
                }
            }
            .padding(.horizontal, Theme.gutter)
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
    }

    @ViewBuilder
    private var answers: some View {
        let all = kind == .all || kind == .mine
        let rows = self.rows, records = self.records, people = self.people, lists = self.lists
        let nothing = rows.isEmpty && records.isEmpty && people.isEmpty && playlists.isEmpty && lists.isEmpty
        if all, let top = SearchFit.top(q, artists: people.map(\.title), playlists: playlists.map(\.shownName),
                                        albums: records.map(\.title), songs: rows.map(\.name)) {
            section("Top Result") { topCard(top, rows, records, people) }
        }
        if (all || kind == .songs) && !rows.isEmpty {
            section("Songs", more: kind == .all && rows.count > 8 ? { kind = .songs } : nil) {
                ForEach(kind == .all ? Array(rows.prefix(8)) : rows) { t in songRow(t) }
            }
        }
        if (all || kind == .albums) && !records.isEmpty {
            section("Albums", more: kind == .all && records.count > 3 ? { kind = .albums } : nil) {
                if all { shelf(records, round: false) } else { cardRows(records, round: false) }
            }
        }
        if (all || kind == .artists) && !people.isEmpty {
            section("Artists", more: nil) {
                if all { shelf(people, round: true) } else { cardRows(people, round: true) }
            }
        }
        if (all || kind == .playlists) && !(playlists.isEmpty && lists.isEmpty) {
            section("Playlists", more: all && playlists.count > 3 ? { kind = .playlists } : nil) {
                ForEach(all ? Array(playlists.prefix(3)) : playlists) { p in
                    NavigationLink(value: Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) { PlaylistRow(playlist: p) }
                        .rowStyle()
                }
                if !lists.isEmpty {
                    if all { shelf(lists, round: false) } else { cardRows(lists, round: false) }
                }
            }
        }
        if lookingHere || (lookingAway && kind != .mine) {
            note(nothing ? "Looking…" : "Looking further…")
        } else {
            if let e = error, songs.isEmpty { note("The house could not be asked: \(e)") }
            if kind != .mine {
                if let e = foundError, tube == nil { note("The other services could not be asked: \(e)") }
                if let notes = found?.notes, !notes.isEmpty {
                    Text(notes.sorted { $0.key < $1.key }.map { "\(Found.placeName($0.key)): \($0.value)" }.joined(separator: " · "))
                        .font(.system(size: 11))
                        .foregroundColor(Theme.faint)
                        .rowStyle()
                }
            }
            if nothing && asked == q && error == nil {
                EmptyNote(icon: "magnifyingglass", title: kind == .mine ? "Nothing in your library for “\(q)”" : "Nothing found for “\(q)”")
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
        }
    }

    private func section<Content: View>(_ title: String, more: (() -> Void)? = nil,
                                        @ViewBuilder content: () -> Content) -> some View {
        Section {
            content()
        } header: {
            HStack {
                SectionTitle(text: title)
                if let more = more {
                    Button("See All", action: more)
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(Theme.soft)
                        .textCase(nil)
                }
            }
            .padding(.top, 10)
        }
    }

    private func note(_ s: String) -> some View {
        Text(s)
            .font(.system(size: 13))
            .foregroundColor(Theme.muted)
            .rowStyle()
    }

    // MARK: The Top Result

    @ViewBuilder
    private func topCard(_ top: SearchFit.Top, _ rows: [Track], _ records: [Card], _ people: [Card]) -> some View {
        switch top {
        case .artist(let i):
            let a = people[i]
            opens(a.route) {
                TopCard(url: a.url, color: nil, title: a.title, kind: a.subtitle == "Artist" ? "Artist" : "Artist · \(a.subtitle)", round: true)
            }
            .rowStyle()
        case .playlist(let i):
            let p = playlists[i]
            opens(Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) {
                TopCard(url: app.api.coverURL(p), color: nil, title: p.shownName, kind: "Playlist · \(p.subtitle)", round: false)
            }
            .rowStyle()
        case .album(let i):
            let a = records[i]
            opens(a.route) {
                TopCard(url: a.url, color: nil, title: a.title, kind: "Album · \(a.subtitle)", round: false)
            }
            .rowStyle()
        case .song(let i):
            let t = rows[i]
            Button { play(t) } label: {
                TopCard(url: app.api.coverURL(t, small: false), color: t.coverColor, title: t.name,
                        kind: "Song · \(t.artistLine)", round: false)
            }
            .buttonStyle(.plain)
            .rowStyle()
            .contextMenu { TrackMenuItems(track: t) }
        }
    }

    /// A card that opens a page. The link lies behind it: a list draws its arrow beside a
    /// link's own content, which for a card with an edge is outside the card.
    private func opens(_ route: Route, _ card: () -> TopCard) -> some View {
        card().background(NavigationLink(value: route) { EmptyView() }.opacity(0))
    }

    // MARK: Rows and shelves

    private func play(_ t: Track) {
        remember(text)
        player.playNow(player.settled(t))
    }

    /// Where it is, when that is none of the usual two; and why it can't be had.
    private func subtitle(_ t: Track) -> String? {
        guard let a = t.away else { return nil }
        if let why = a.unavailable { return "\(t.artistLine) · \(why)" }
        return a.place == "ytmusic" ? nil : "\(t.artistLine) · \(Found.placeName(a.place))"
    }

    private func songRow(_ t: Track) -> some View {
        Button { play(t) } label: {
            TrackRow(track: t, playing: player.isOn(t), dimmed: !player.isOffered(player.settled(t)), subtitle: subtitle(t)) {
                HStack(spacing: 0) {
                    MineMark(track: t)
                    TrackMenu(track: t)
                }
            }
        }
        .buttonStyle(.plain)
        .rowStyle()
        .contextMenu { TrackMenuItems(track: t) }
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            Button { player.add(player.settled(t), next: true) } label: { Label("Next", systemImage: "text.insert") }
                .tint(Theme.blue)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button { player.add(player.settled(t), next: false) } label: { Label("Queue", systemImage: "text.append") }
                .tint(Theme.edge)
        }
    }

    private func cardRows(_ cards: [Card], round: Bool) -> some View {
        ForEach(cards) { c in
            NavigationLink(value: c.route) { NamedCoverRow(url: c.url, title: c.title, subtitle: c.subtitle, round: round) }
                .rowStyle()
        }
    }

    private func shelf(_ cards: [Card], round: Bool) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(cards.prefix(16)) { c in
                    Button { app.go(c.route) } label: {
                        ShelfCard(url: c.url, title: c.title, subtitle: c.subtitle, round: round)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, Theme.gutter)
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets())
    }

    @ViewBuilder
    private var recentSection: some View {
        if recents.isEmpty {
            EmptyNote(icon: "magnifyingglass", title: "Find anything",
                      detail: "Yours comes first, then YouTube Music, SoundCloud and Bandcamp. Whatever you find, tap it and it plays.")
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .padding(.top, 40)
        } else {
            Section {
                ForEach(recents, id: \.self) { r in
                    Button { text = r } label: {
                        HStack(spacing: 12) {
                            Image(systemName: "clock.arrow.circlepath")
                                .foregroundColor(Theme.faint)
                            Text(r)
                                .font(.system(size: 16))
                                .foregroundColor(Theme.soft)
                            Spacer()
                        }
                        .frame(height: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(Theme.line)
                    .swipeActions {
                        Button(role: .destructive) { forget(r) } label: { Label("Remove", systemImage: "trash") }
                    }
                }
            } header: {
                SectionTitle(text: "Recent")
            }
        }
    }

    // MARK: Doing

    /// The house and YouTube Music at once, then everywhere else; each part shows as soon
    /// as it is answered.
    private func search(_ raw: String) async {
        let query = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            songs = []; albums = []; artists = []; tube = nil; found = nil; error = nil; foundError = nil
            lookingHere = false; lookingAway = false; asked = ""
            return
        }
        try? await Task.sleep(nanoseconds: 300_000_000)
        guard !Task.isCancelled else { return }
        lookingHere = true
        lookingAway = true
        tube = nil
        found = nil
        foundError = nil
        let api = app.api
        async let s = api.search(query)
        async let al = api.libraryAlbums(offset: 0, q: query, sort: "name")
        async let ar = api.libraryArtists(offset: 0, q: query)
        async let yt = api.everything(query, kind: "song", place: "ytmusic")
        async let ev = api.everything(query)
        do {
            let r = try await s
            guard !Task.isCancelled else { return }
            songs = r.local
            error = nil
        } catch {
            guard !Task.isCancelled else { return }
            let e = APIError.from(error)
            if e.status != -2 { songs = []; self.error = e.message }
        }
        albums = (try? await al)?.items ?? []
        artists = (try? await ar)?.items ?? []
        guard !Task.isCancelled else { return }
        lookingHere = false
        if let y = try? await yt, !Task.isCancelled {
            tube = y
            player.expect(Array(rows.filter { !$0.isReady }.prefix(2)))
        }
        guard !Task.isCancelled else { return }
        do {
            found = try await ev
        } catch {
            guard !Task.isCancelled else { return }
            foundError = APIError.from(error).message
        }
        guard !Task.isCancelled else { return }
        asked = query
        lookingAway = false
    }

    private func remember(_ q: String) {
        let s = q.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty else { return }
        recents.removeAll { $0.caseInsensitiveCompare(s) == .orderedSame }
        recents.insert(s, at: 0)
        if recents.count > 12 { recents.removeLast(recents.count - 12) }
        UserDefaults.standard.set(recents, forKey: Keys.recentSearches)
    }

    private func forget(_ q: String) {
        recents.removeAll { $0 == q }
        UserDefaults.standard.set(recents, forKey: Keys.recentSearches)
    }
}

/// The Top Result: big, a tap opens it (a song plays).
struct TopCard: View {
    let url: URL?
    let color: String?
    let title: String
    let kind: String
    let round: Bool

    var body: some View {
        HStack(spacing: 14) {
            CoverView(url: url, color: color, size: 84, radius: round ? 42 : 6)
            VStack(alignment: .leading, spacing: 5) {
                Text(title)
                    .font(.system(size: 20, weight: .bold))
                    .foregroundColor(Theme.text)
                    .lineLimit(2)
                Text(kind)
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Theme.panel))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).stroke(Theme.line, lineWidth: 1))
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}

/// A card in a sideways shelf.
struct ShelfCard: View {
    let url: URL?
    let title: String
    let subtitle: String
    let round: Bool

    var body: some View {
        VStack(alignment: round ? .center : .leading, spacing: 4) {
            CoverView(url: url, color: nil, size: 120, radius: round ? 60 : 6)
            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(Theme.text)
                .lineLimit(1)
            Text(subtitle)
                .font(.system(size: 12))
                .foregroundColor(Theme.muted)
                .lineLimit(1)
        }
        .frame(width: 120)
        .contentShape(Rectangle())
    }
}

/// A row with a picture and two lines (a record, an artist).
struct NamedCoverRow: View {
    let url: URL?
    let title: String
    let subtitle: String
    let round: Bool

    var body: some View {
        HStack(spacing: 12) {
            CoverView(url: url, color: nil, size: 48, radius: round ? 24 : 4)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 16, weight: .medium))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Text(subtitle)
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .frame(height: 60)
    }
}

/// A record or a list found elsewhere, as any record's page: play it, shuffle it, any song
/// of it, or keep it whole as a playlist.
struct FoundListView: View {
    let found: Found
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @State private var list: FoundList?
    @State private var songs: [Track] = []
    @State private var error: String?
    @State private var taking = false

    private var name: String { list?.title ?? found.title }
    private var artist: String { list?.artist ?? found.subtitle }
    private var playable: [Track] { songs.filter { $0.away?.unavailable == nil } }

    var body: some View {
        List {
            header
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 8, leading: Theme.gutter, bottom: 12, trailing: Theme.gutter))
            if list != nil {
                ForEach(songs) { t in
                    Button { play(t) } label: {
                        TrackRow(track: t, playing: player.isOn(t), dimmed: !player.isOffered(player.settled(t)),
                                 subtitle: t.away?.unavailable) {
                            HStack(spacing: 0) {
                                MineMark(track: t)
                                TrackMenu(track: t)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .rowStyle()
                    .contextMenu { TrackMenuItems(track: t) }
                }
                if songs.isEmpty {
                    EmptyNote(icon: "square.stack", title: "No songs known")
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't open it", detail: e,
                          action: ("Try again", { Task { await load() } }))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            } else {
                SkeletonRows(count: 8)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 0, leading: Theme.gutter, bottom: 0, trailing: Theme.gutter))
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(found.title)
        .navigationBarTitleDisplayMode(.inline)
        .task { if list == nil { await load() } }
    }

    private var header: some View {
        VStack(spacing: 12) {
            CoverView(url: found.coverUrl.flatMap(app.api.picture), color: nil, size: 180, radius: 8)
                .shadow(color: .black.opacity(0.4), radius: 14, y: 7)
            VStack(spacing: 4) {
                Text(name)
                    .font(.system(size: 21, weight: .bold))
                    .foregroundColor(Theme.text)
                    .multilineTextAlignment(.center)
                Text([artist, Found.placeName(found.place)].filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .multilineTextAlignment(.center)
            }
            PlayShuffleRow(enabled: !playable.isEmpty) {
                player.play(playable, name: name)
            } shuffle: {
                player.play(playable, name: name, shuffle: true)
            } extra: {
                if taking {
                    ProgressView().tint(Theme.muted).frame(width: 44, height: 44)
                } else {
                    CircleIconButton(icon: "text.badge.plus", label: "Keep as a playlist") { keep() }
                }
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func play(_ t: Track) {
        if let i = playable.firstIndex(where: { $0.id == t.id }) {
            player.play(playable, from: i, name: name)
        } else {
            player.playNow(t)      // (says why it can't)
        }
    }

    private func keep() {
        taking = true
        Task {
            do {
                let name = try await app.api.takeList(found)
                AppModel.shared.say("Kept as “\(name)”", icon: "music.note.list")
                await app.store.refreshPlaylists()
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
            taking = false
        }
    }

    private func load() async {
        do {
            let l = try await app.api.foundList(found)
            // A record's rows come without its name and picture: they are the record's.
            var seen = Set<Int>()
            songs = l.tracks.map { f in
                var f = f
                if f.coverUrl == nil { f.coverUrl = found.coverUrl }
                if f.album == nil, found.kind == "album" { f.album = l.title ?? found.title }
                return f.asTrack
            }.filter { seen.insert($0.id).inserted }
            list = l
            error = nil
            player.expect(Array(playable.prefix(1)))
        } catch {
            self.error = APIError.from(error).message
        }
    }
}

extension View {
    /// A row in a plain list on the ground.
    func rowStyle() -> some View {
        self.listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 0, leading: Theme.gutter, bottom: 0, trailing: 6))
    }
}
