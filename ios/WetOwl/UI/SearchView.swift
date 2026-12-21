import SwiftUI

/// Search, as the desktop has it: what the house has — the one thing most likely meant,
/// the best songs, playlists, records, artists — then what the other services found
/// (YouTube Music, SoundCloud, Bandcamp…); all of it, or one kind. A song found elsewhere
/// plays once the house has fetched it; a record or a list found elsewhere opens, and can
/// be kept whole as a playlist.
struct SearchView: View {
    enum Kind: String, CaseIterable, Identifiable {
        case all = "All", songs = "Songs", albums = "Albums", artists = "Artists", playlists = "Playlists", elsewhere = "Elsewhere"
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
    @State private var found: FoundAll?
    @State private var foundError: String?
    @State private var lookingHere = false
    @State private var lookingAway = false
    @State private var error: String?
    @State private var fetching: Set<String> = []
    @State private var recents: [String] = UserDefaults.standard.stringArray(forKey: Keys.recentSearches) ?? []

    private var q: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var playlists: [Playlist] {
        let l = q.lowercased()
        guard !l.isEmpty else { return [] }
        return store.playlists.filter { $0.shownName.lowercased().contains(l) }
    }

    private var away: [Found] { (found?.items ?? []).filter { $0.place != "library" } }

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
        let all = kind == .all
        if all, let top = topResult {
            section("Top Result") { topCard(top) }
        }
        if (all || kind == .songs) && !songs.isEmpty {
            section("Songs", more: all && songs.count > 5 ? { kind = .songs } : nil) {
                ForEach(Array((all ? Array(songs.prefix(5)) : songs).enumerated()), id: \.offset) { _, t in songRow(t) }
            }
        }
        if (all || kind == .playlists) && !playlists.isEmpty {
            section("Playlists", more: all && playlists.count > 3 ? { kind = .playlists } : nil) {
                ForEach(all ? Array(playlists.prefix(3)) : playlists) { p in
                    NavigationLink(value: Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) { PlaylistRow(playlist: p) }
                        .rowStyle()
                }
            }
        }
        if (all || kind == .albums) && !albums.isEmpty {
            section("Albums", more: nil) {
                if all { albumShelf } else {
                    ForEach(albums) { a in
                        NavigationLink(value: Route.album(AlbumRef(name: a.name, artist: a.artist, remoteId: nil))) {
                            NamedCoverRow(url: a.coverUrl.flatMap { app.api.url($0, ["size": "sm"]) }, title: a.name,
                                          subtitle: [a.artist, a.year.map(String.init)].compactMap { $0 }.joined(separator: " · "), round: false)
                        }
                        .rowStyle()
                    }
                }
            }
        }
        if (all || kind == .artists) && !artists.isEmpty {
            section("Artists", more: nil) {
                if all { artistShelf } else {
                    ForEach(artists) { a in
                        NavigationLink(value: Route.artist(a.name)) {
                            NamedCoverRow(url: a.coverUrl.flatMap { app.api.url($0, ["size": "sm"]) }, title: a.name,
                                          subtitle: "\(a.tracks) songs", round: true)
                        }
                        .rowStyle()
                    }
                }
            }
        }
        if all && lookingHere && songs.isEmpty && albums.isEmpty && artists.isEmpty {
            note("Looking in your library…")
        }
        if let e = error, songs.isEmpty {
            note("The house could not be asked: \(e)")
        }
        if all || kind == .elsewhere { elsewhere(whole: kind == .elsewhere) }
        if !lookingHere && !lookingAway && songs.isEmpty && albums.isEmpty && artists.isEmpty
            && playlists.isEmpty && away.isEmpty && asked == q {
            EmptyNote(icon: "magnifyingglass", title: "Nothing found for “\(q)”")
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
        }
    }

    @ViewBuilder
    private func elsewhere(whole: Bool) -> some View {
        if lookingAway && found == nil {
            section("Elsewhere") { note("Asking YouTube Music, SoundCloud, Bandcamp…") }
        } else if let e = foundError {
            section("Elsewhere") { note("The other services could not be asked: \(e)") }
        } else if found != nil {
            let plays = Array(away.filter(\.plays).prefix(whole ? 40 : 6))
            if !plays.isEmpty {
                section("Songs Elsewhere") {
                    ForEach(plays) { f in foundRow(f) }
                }
            }
            let records = Array(away.filter { $0.kind == "album" }.prefix(16))
            if !records.isEmpty {
                section("Albums Elsewhere") { foundShelf(records) }
            }
            let lists = Array(away.filter { $0.kind == "playlist" }.prefix(16))
            if !lists.isEmpty {
                section("Playlists Elsewhere") { foundShelf(lists) }
            }
            if away.isEmpty && whole {
                note("Nothing found elsewhere")
            }
            if let notes = found?.notes, !notes.isEmpty {
                Text(notes.sorted { $0.key < $1.key }.map { "\(Found.placeName($0.key)): \($0.value)" }.joined(separator: " · "))
                    .font(.system(size: 11))
                    .foregroundColor(Theme.faint)
                    .rowStyle()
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

    private var topResult: SearchFit.Top? {
        SearchFit.top(q, artists: artists.map(\.name), playlists: playlists.map(\.shownName),
                      albums: albums.map(\.name), songs: songs.map(\.name))
    }

    @ViewBuilder
    private func topCard(_ top: SearchFit.Top) -> some View {
        switch top {
        case .artist(let i):
            let a = artists[i]
            NavigationLink(value: Route.artist(a.name)) {
                TopCard(url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, color: nil, title: a.name,
                        kind: "Artist · \(a.tracks) songs", round: true)
            }
            .rowStyle()
        case .playlist(let i):
            let p = playlists[i]
            NavigationLink(value: Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) {
                TopCard(url: app.api.coverURL(p), color: nil, title: p.shownName, kind: "Playlist · \(p.subtitle)", round: false)
            }
            .rowStyle()
        case .album(let i):
            let a = albums[i]
            NavigationLink(value: Route.album(AlbumRef(name: a.name, artist: a.artist, remoteId: nil))) {
                TopCard(url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, color: nil, title: a.name,
                        kind: "Album · \(a.artist)", round: false)
            }
            .rowStyle()
        case .song(let i):
            let t = songs[i]
            Button {
                remember(text)
                player.playNow(t)
            } label: {
                TopCard(url: app.api.coverURL(t, small: false), color: t.coverColor, title: t.name,
                        kind: "Song · \(t.artistLine)", round: false)
            }
            .buttonStyle(.plain)
            .rowStyle()
            .contextMenu { TrackMenuItems(track: t) }
        }
    }

    // MARK: Rows and shelves

    private func songRow(_ t: Track) -> some View {
        Button {
            remember(text)
            player.playNow(t)
        } label: {
            TrackRow(track: t, playing: player.current?.id == t.id, dimmed: !player.isPlayable(t)) {
                TrackMenu(track: t)
            }
        }
        .buttonStyle(.plain)
        .rowStyle()
        .contextMenu { TrackMenuItems(track: t) }
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            Button { player.add(t, next: true) } label: { Label("Next", systemImage: "text.insert") }
                .tint(Theme.blue)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button { player.add(t, next: false) } label: { Label("Queue", systemImage: "text.append") }
                .tint(Theme.edge)
        }
    }

    private func foundRow(_ f: Found) -> some View {
        Button {
            remember(text)
            FoundPlay.play(f, fetching: $fetching)
        } label: {
            FoundRow(found: f, fetching: fetching.contains(f.id))
        }
        .buttonStyle(.plain)
        .rowStyle()
        .disabled(f.unavailable != nil)
    }

    private var albumShelf: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(albums.prefix(16)) { a in
                    Button { app.go(.album(AlbumRef(name: a.name, artist: a.artist, remoteId: nil))) } label: {
                        ShelfCard(url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, title: a.name, subtitle: a.artist, round: false)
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

    private var artistShelf: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(artists.prefix(16)) { a in
                    Button { app.go(.artist(a.name)) } label: {
                        ShelfCard(url: a.coverUrl.flatMap { app.api.url($0, ["size": "md"]) }, title: a.name,
                                  subtitle: "\(a.tracks) songs", round: true)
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

    private func foundShelf(_ lists: [Found]) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(lists) { f in
                    Button { app.go(.found(f)) } label: {
                        ShelfCard(url: FoundPlay.cover(f, app.api), title: f.title,
                                  subtitle: [Found.placeName(f.place), f.subtitle].filter { !$0.isEmpty }.joined(separator: " · "),
                                  round: false)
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
                      detail: "What the house has comes first, then YouTube Music, SoundCloud and Bandcamp. A song from elsewhere is fetched when you play it.")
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

    /// The house first (songs, records, artists at once), then everywhere else; each part
    /// shows as soon as it is answered.
    private func search(_ raw: String) async {
        let query = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            songs = []; albums = []; artists = []; found = nil; error = nil; foundError = nil
            lookingHere = false; lookingAway = false; asked = ""
            return
        }
        try? await Task.sleep(nanoseconds: 300_000_000)
        guard !Task.isCancelled else { return }
        lookingHere = true
        lookingAway = true
        found = nil
        foundError = nil
        let api = app.api
        async let s = api.search(query)
        async let al = api.libraryAlbums(offset: 0, q: query, sort: "name")
        async let ar = api.libraryArtists(offset: 0, q: query)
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
        asked = query
        do {
            found = try await ev
        } catch {
            guard !Task.isCancelled else { return }
            foundError = APIError.from(error).message
        }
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

/// Playing something found elsewhere: the house's own record if it is there, else
/// fetched first (it plays when it arrives).
@MainActor
enum FoundPlay {
    static func play(_ f: Found, fetching: Binding<Set<String>>) {
        let player = AppModel.shared.player
        if let t = f.track, t.isReady {
            player.playNow(t)
            return
        }
        if let why = f.unavailable {
            AppModel.shared.say(why, icon: "exclamationmark.triangle")
            return
        }
        guard !fetching.wrappedValue.contains(f.id) else { return }
        fetching.wrappedValue.insert(f.id)
        Haptics.tap()
        Task {
            defer { fetching.wrappedValue.remove(f.id) }
            do {
                let t = try await AppModel.shared.api.addFound(f)
                if !t.isReady { AppModel.shared.say("Fetching “\(f.title)”: it plays when the house has it", icon: "arrow.down") }
                player.playNow(t)
            } catch {
                AppModel.shared.say("Could not fetch “\(f.title)”: \(APIError.from(error).message)", icon: "exclamationmark.triangle")
            }
        }
    }

    /// Its picture: the house's (a path) or the service's (through the house's proxy).
    static func cover(_ f: Found, _ api: API) -> URL? {
        guard let c = f.coverUrl, !c.isEmpty else { return nil }
        return c.hasPrefix("/") ? api.url(c) : api.remoteImage(c)
    }
}

/// A song found elsewhere: where, how long, fetching or not.
struct FoundRow: View {
    let found: Found
    var fetching = false
    @EnvironmentObject private var app: AppModel

    var body: some View {
        HStack(spacing: 12) {
            CoverView(url: FoundPlay.cover(found, app.api), color: nil, size: Theme.rowCover)
            VStack(alignment: .leading, spacing: 2) {
                Text(found.title)
                    .font(.system(size: 16, weight: .medium))
                    .foregroundColor(found.unavailable == nil ? Theme.text : Theme.faint)
                    .lineLimit(1)
                Text([Found.placeName(found.place), found.subtitle,
                      found.durationMs.map { formatTime(Double($0) / 1000) }].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            if fetching {
                ProgressView().tint(Theme.muted).frame(width: 32)
            } else {
                Image(systemName: found.known || found.track != nil ? "checkmark.circle" : "icloud.and.arrow.down")
                    .font(.system(size: 15))
                    .foregroundColor(Theme.faint)
                    .frame(width: 32)
            }
        }
        .frame(height: Theme.rowHeight)
        .contentShape(Rectangle())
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

/// A record or a list found elsewhere: its songs (each plays as a found song) and a way to
/// keep it whole as a playlist.
struct FoundListView: View {
    let found: Found
    @EnvironmentObject private var app: AppModel
    @State private var list: FoundList?
    @State private var error: String?
    @State private var fetching: Set<String> = []
    @State private var taking = false

    var body: some View {
        List {
            VStack(spacing: 10) {
                CoverView(url: FoundPlay.cover(found, app.api), color: nil, size: 180, radius: 8)
                    .shadow(color: .black.opacity(0.4), radius: 14, y: 7)
                Text(list?.title ?? found.title)
                    .font(.system(size: 21, weight: .bold))
                    .foregroundColor(Theme.text)
                    .multilineTextAlignment(.center)
                Text([list?.artist ?? found.subtitle, Found.placeName(found.place)].filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                Button {
                    taking = true
                    Task {
                        do {
                            let name = try await app.api.takeList(found)
                            AppModel.shared.say("Kept as “\(name)”: the house fetches its songs", icon: "music.note.list")
                            await app.store.refreshPlaylists()
                        } catch {
                            AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
                        }
                        taking = false
                    }
                } label: {
                    HStack {
                        if taking { ProgressView().tint(Theme.ground) }
                        Text("Keep as a Playlist")
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(PillButton(filled: true))
                .disabled(taking)
            }
            .frame(maxWidth: .infinity)
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .padding(.vertical, 8)
            if let l = list {
                ForEach(l.tracks) { f in
                    Button { FoundPlay.play(f, fetching: $fetching) } label: {
                        FoundRow(found: f, fetching: fetching.contains(f.id))
                    }
                    .buttonStyle(.plain)
                    .rowStyle()
                }
                if l.tracks.isEmpty {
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
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(found.title)
        .navigationBarTitleDisplayMode(.inline)
        .task { if list == nil { await load() } }
    }

    private func load() async {
        do {
            list = try await app.api.foundList(found)
            error = nil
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
