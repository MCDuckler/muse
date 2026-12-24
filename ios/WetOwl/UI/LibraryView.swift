import SwiftUI

/// The Library's tabs, as the desktop's: Playlists, Albums, Artists, Songs, Downloads.
enum LibraryTab: String, CaseIterable, Identifiable {
    case playlists, albums, artists, songs, downloads
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
}

/// Everything kept, in one place under tabs; it opens on the tab it was left on.
struct LibraryView: View {
    @EnvironmentObject private var router: Router
    @AppStorage("wo.libraryTab") private var tabWord = LibraryTab.playlists.rawValue

    private var tab: LibraryTab { LibraryTab(rawValue: tabWord) ?? .playlists }

    var body: some View {
        NavigationStack(path: $router.library) {
            Group {
                switch tab {
                case .playlists: PlaylistsTab()
                case .albums: AlbumsGrid()
                case .artists: ArtistsList()
                case .songs: SongsList()
                case .downloads: DownloadsTab()
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) { tabs }
            .navigationDestination(for: Route.self) { RouteView(route: $0) }
        }
        .onAppear {
            if DemoScreen.name == "library" { tabWord = LibraryTab.playlists.rawValue }
            if DemoScreen.name == "playlist" && router.library.isEmpty {
                router.library.append(Route.playlist(PlaylistRef(id: 2, name: "Late night drives")))
            }
        }
    }

    private var tabs: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(LibraryTab.allCases) { t in
                    Button {
                        Haptics.tap()
                        tabWord = t.rawValue
                    } label: {
                        Text(t.label)
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(t == tab ? Theme.ground : Theme.soft)
                            .padding(.horizontal, 13)
                            .frame(height: 32)
                            .background(Capsule().fill(t == tab ? Theme.high : Theme.raised))
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(t == tab ? .isSelected : [])
                }
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.vertical, 8)
        }
        .background(Theme.ground)
    }
}

/// Every playlist: the pinned, the loose ones, each folder, the stations, the smart lists.
struct PlaylistsTab: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var offline: Offline
    @StateObject private var ask = PlaylistAsk()
    @AppStorage("wo.playlistsSort") private var sort = "opened"
    @AppStorage("wo.playlistsCovers") private var covers = false
    @State private var filter = ""
    @State private var creating = false
    @State private var newName = ""
    /// Only what comes from this service ("here": made here; empty: everything).
    @AppStorage("wo.playlistsFrom") private var from = ""
    /// The one over there being opened.
    @State private var opening: String?

    /// A playlist here, or one on a service that was not opened here yet.
    private enum Entry: Identifiable {
        case here(Playlist)
        case there(ListThere)
        var id: String {
            switch self {
            case .here(let p): return "p\(p.id)"
            case .there(let l): return l.id
            }
        }
        var name: String {
            switch self {
            case .here(let p): return p.shownName
            case .there(let l): return l.name
            }
        }
        var count: Int {
            switch self {
            case .here(let p): return p.count
            case .there(let l): return l.count ?? 0
            }
        }
    }

    /// The services something here or there comes from: their word and their name.
    private var sources: [(key: String, label: String)] {
        var out: [(key: String, label: String)] = []
        let all = store.playlists.compactMap { $0.source.map { ($0.provider, $0.label) } } + store.there.map { ($0.provider, $0.label) }
        for (k, l) in all where !out.contains(where: { $0.key == k }) { out.append((key: k, label: l)) }
        return out
    }

    /// The filter, unless the service it names is gone (all shows again).
    private var picked: String { from == "here" && !sources.isEmpty || sources.contains { $0.key == from } ? from : "" }

    private var unopened: [ListThere] {
        let q = filter.trimmingCharacters(in: .whitespaces).lowercased()
        return store.there.filter { (picked.isEmpty || $0.provider == picked) && (q.isEmpty || $0.name.lowercased().contains(q)) }
    }

    /// A shelf's lists, and those not opened yet among them. By when they were opened,
    /// those never opened here come last.
    private func entries(_ g: Shelf) -> [Entry] {
        var out = g.lists.map(Entry.here) + g.there.map(Entry.there)
        switch sort {
        case "name": out.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        case "songs": out.sort { $0.count > $1.count }
        default: break
        }
        return out
    }

    private static let sorts: [(key: String, label: String)] = [
        ("opened", "Recently Opened"), ("name", "Name"), ("songs", "Most Songs"),
    ]

    private struct Shelf: Identifiable {
        let id: String
        let title: String
        let folder: PlaylistFolder?
        let lists: [Playlist]
        var there: [ListThere] = []
    }

    private var ordered: [Playlist] {
        let q = filter.trimmingCharacters(in: .whitespaces).lowercased()
        let only = picked
        var out = store.playlists.filter {
            (q.isEmpty || $0.shownName.lowercased().contains(q)) && (only.isEmpty || ($0.source?.provider ?? "here") == only)
        }
        switch sort {
        case "name": out.sort { $0.shownName.localizedCaseInsensitiveCompare($1.shownName) == .orderedAscending }
        case "songs": out.sort { $0.count > $1.count }
        default:
            // the favourites first; then the last opened (those never opened after, as the house has them)
            out = out.enumerated().sorted { a, b in
                if a.element.isFavourites != b.element.isFavourites { return a.element.isFavourites }
                let x = a.element.lastOpenedAt ?? "", y = b.element.lastOpenedAt ?? ""
                return x != y ? x > y : a.offset < b.offset
            }.map(\.element)
        }
        return out
    }

    private var groups: [Shelf] {
        let lists = ordered
        let folderIds = Set(store.folders.map(\.id))
        let filed = { (p: Playlist) -> Int? in p.folderId.flatMap { folderIds.contains($0) ? $0 : nil } }
        var out = [Shelf(id: "pinned", title: "Pinned", folder: nil, lists: lists.filter { $0.pinned })]
        out.append(Shelf(id: "lists", title: "Playlists", folder: nil,
                         lists: lists.filter { !$0.pinned && !$0.isStation && filed($0) == nil }, there: unopened))
        for f in store.folders {
            out.append(Shelf(id: "f\(f.id)", title: f.name, folder: f, lists: lists.filter { !$0.pinned && filed($0) == f.id }))
        }
        out.append(Shelf(id: "stations", title: "Stations", folder: nil,
                         lists: lists.filter { !$0.pinned && $0.isStation && filed($0) == nil }))
        return out.filter { !$0.lists.isEmpty || !$0.there.isEmpty || $0.folder != nil }
    }

    private var smart: [SmartList] {
        let q = filter.trimmingCharacters(in: .whitespaces).lowercased()
        return store.smartLists.filter { $0.count > 0 && (q.isEmpty || $0.name.lowercased().contains(q)) }
    }

    /// Kept lists the store has not got (no signal and no cache).
    private var keptOnly: [Offline.Kept] {
        offline.kept.filter { k in !store.playlists.contains { $0.id == k.id } }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if store.playlists.isEmpty && store.there.isEmpty && keptOnly.isEmpty {
                    emptyState.padding(.top, 40)
                }
                ForEach(groups) { g in
                    groupHead(g)
                    if covers {
                        grid(entries(g))
                    } else {
                        ForEach(entries(g)) { e in
                            switch e {
                            case .here(let p): row(p)
                            case .there(let l): thereRow(l)
                            }
                        }
                    }
                }
                if !keptOnly.isEmpty {
                    head("On this iPhone", count: keptOnly.count)
                    ForEach(keptOnly) { k in
                        NavigationLink(value: Route.playlist(PlaylistRef(id: k.id, name: k.name))) {
                            HStack(spacing: 12) {
                                CoverView(url: nil, color: nil, size: 52)
                                Text(k.name)
                                    .font(.system(size: 16, weight: .medium))
                                    .foregroundColor(Theme.text)
                                Spacer()
                                Image(systemName: "arrow.down.circle.fill").foregroundColor(Theme.ok)
                            }
                            .frame(height: 64)
                            .padding(.horizontal, Theme.gutter)
                        }
                        .buttonStyle(.plain)
                    }
                }
                if !smart.isEmpty {
                    head("Smart Lists", count: smart.count)
                    ForEach(smart) { l in
                        NavigationLink(value: Route.smart(id: l.id, name: l.name)) {
                            HStack(spacing: 12) {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 4, style: .continuous).fill(Theme.raised)
                                    Image(systemName: "sparkles").font(.system(size: 20)).foregroundColor(Theme.soft)
                                }
                                .frame(width: 52, height: 52)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(l.name).font(.system(size: 16, weight: .medium)).foregroundColor(Theme.text).lineLimit(1)
                                    Text(l.blurb.isEmpty ? "\(l.count) songs" : "\(l.count) songs · \(l.blurb)")
                                        .font(.system(size: 13)).foregroundColor(Theme.muted).lineLimit(1)
                                }
                                Spacer(minLength: 0)
                            }
                            .frame(height: 64)
                            .padding(.horizontal, Theme.gutter)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .background(Theme.ground)
        .navigationTitle("Playlists")
        .searchable(text: $filter, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Filter")
        .refreshable {
            try? await app.api.checkServices()
            await store.refreshPlaylists()
            await store.refreshShelves()
            await store.refreshThere()
        }
        .task { if store.folders.isEmpty && store.smartLists.isEmpty { await store.refreshShelves() } }
        .toolbar {
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                Menu {
                    Picker("Sort", selection: $sort) {
                        ForEach(Self.sorts, id: \.key) { Text($0.label).tag($0.key) }
                    }
                    Picker("View", selection: $covers) {
                        Label("Covers", systemImage: "square.grid.2x2").tag(true)
                        Label("Compact", systemImage: "list.bullet").tag(false)
                    }
                    if !sources.isEmpty {
                        Picker("Source", selection: $from) {
                            Text("From Everywhere").tag("")
                            Text("Made Here").tag("here")
                            ForEach(sources, id: \.key) { Text("From \($0.label)").tag($0.key) }
                        }
                    }
                } label: {
                    Image(systemName: "arrow.up.arrow.down.circle")
                }
                .accessibilityLabel("Sort and view")
                Menu {
                    Button { creating = true } label: { Label("New Playlist…", systemImage: "music.note.list") }
                    Button {
                        ask.text = ""
                        ask.newFolder = .some(nil)
                    } label: { Label("New Folder…", systemImage: "folder.badge.plus") }
                } label: {
                    Image(systemName: "plus")
                }
                .accessibilityLabel("New")
            }
        }
        .playlistAsks(ask)
        .alert("New Playlist", isPresented: $creating) {
            TextField("Name", text: $newName)
            Button("Make It") {
                let name = newName.trimmingCharacters(in: .whitespaces)
                newName = ""
                guard !name.isEmpty else { return }
                Task {
                    if let id = await store.createPlaylist(name) {
                        Haptics.done()
                        app.go(.playlist(PlaylistRef(id: id, name: name)))
                    }
                }
            }
            Button("Cancel", role: .cancel) { newName = "" }
        }
    }

    private func head(_ title: String, count: Int) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(title.uppercased())
                .font(Theme.label(13))
                .tracking(1.1)
                .foregroundColor(Theme.muted)
                .lineLimit(1)
            Text("\(count)")
                .font(.system(size: 12).monospacedDigit())
                .foregroundColor(Theme.faint)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.top, 18)
        .padding(.bottom, 6)
    }

    @ViewBuilder
    private func groupHead(_ g: Shelf) -> some View {
        if let f = g.folder {
            HStack(alignment: .center, spacing: 6) {
                Image(systemName: "folder").font(.system(size: 12, weight: .semibold)).foregroundColor(Theme.muted)
                Text(g.title.uppercased())
                    .font(Theme.label(13))
                    .tracking(1.1)
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
                Text("\(g.lists.count)")
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundColor(Theme.faint)
                Spacer(minLength: 0)
                Menu { FolderMenuItems(folder: f, ask: ask) } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(Theme.muted)
                        .frame(width: 40, height: 32)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("Folder \(f.name)")
            }
            .padding(.leading, Theme.gutter)
            .padding(.trailing, 4)
            .padding(.top, 12)
            .contentShape(Rectangle())
            .contextMenu { FolderMenuItems(folder: f, ask: ask) }
            if g.lists.isEmpty {
                Text("Empty. Hold a playlist › Move to Folder.")
                    .font(.system(size: 13))
                    .foregroundColor(Theme.faint)
                    .padding(.horizontal, Theme.gutter)
                    .padding(.bottom, 4)
            }
        } else {
            head(g.title, count: g.lists.count + g.there.count)
        }
    }

    private func row(_ p: Playlist) -> some View {
        NavigationLink(value: Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) {
            PlaylistRow(playlist: p)
                .padding(.horizontal, Theme.gutter)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu { PlaylistMenuItems(playlist: p, ask: ask) }
    }

    /// One on a service, not opened here yet: a tap makes it a playlist here.
    private func thereRow(_ l: ListThere) -> some View {
        Button { open(l) } label: {
            HStack(spacing: 12) {
                thereCover(l, size: 52, radius: 4)
                VStack(alignment: .leading, spacing: 2) {
                    Text(l.name).font(.system(size: 16, weight: .medium)).foregroundColor(Theme.text).lineLimit(1)
                    Text(opening == l.id ? "Opening…" : l.subtitle)
                        .font(.system(size: 13)).foregroundColor(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .frame(height: 64)
            .padding(.horizontal, Theme.gutter)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func thereCard(_ l: ListThere, _ w: CGFloat) -> some View {
        Button { open(l) } label: {
            VStack(alignment: .leading, spacing: 6) {
                thereCover(l, size: w, radius: 8)
                Text(l.name).font(.system(size: 14, weight: .semibold)).foregroundColor(Theme.text).lineLimit(1)
                Text(opening == l.id ? "Opening…" : l.subtitle)
                    .font(.system(size: 12)).foregroundColor(Theme.muted).lineLimit(1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func thereCover(_ l: ListThere, size: CGFloat, radius: CGFloat) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: radius, style: .continuous).fill(Theme.raised)
            if let u = app.api.remoteImage(l.image) {
                CoverView(url: u, color: nil, size: size, radius: radius)
            } else {
                Image(systemName: "music.note.list").font(.system(size: size * 0.36)).foregroundColor(Theme.soft)
            }
        }
        .frame(width: size, height: size)
    }

    private func open(_ l: ListThere) {
        guard opening == nil else { return }
        Haptics.tap()
        opening = l.id
        Task {
            let id = await store.openThere(l)
            opening = nil
            if let id = id { app.go(.playlist(PlaylistRef(id: id, name: l.name))) }
        }
    }

    private func grid(_ lists: [Entry]) -> some View {
        let w = floor((UIScreen.main.bounds.width - Theme.gutter * 2 - 12) / 2)
        return LazyVGrid(columns: [GridItem(.fixed(w), spacing: 12), GridItem(.fixed(w), spacing: 12)],
                         alignment: .leading, spacing: 16) {
            ForEach(lists) { e in
                switch e {
                case .there(let l): thereCard(l, w)
                case .here(let p): card(p, w)
                }
            }
        }
        .padding(.horizontal, Theme.gutter)
    }

    private func card(_ p: Playlist, _ w: CGFloat) -> some View {
        NavigationLink(value: Route.playlist(PlaylistRef(id: p.id, name: p.shownName))) {
            VStack(alignment: .leading, spacing: 6) {
                PlaylistCover(playlist: p, size: w, radius: 8)
                HStack(spacing: 4) {
                    Text(p.shownName)
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(Theme.text)
                        .lineLimit(1)
                    KeptBadge(playlistId: p.id)
                }
                Text(p.subtitle)
                    .font(.system(size: 12))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu { PlaylistMenuItems(playlist: p, ask: ask) }
    }

    @ViewBuilder
    private var emptyState: some View {
        if store.loadingPlaylists {
            SkeletonRows(count: 6, cover: 52).padding(.horizontal, Theme.gutter)
        } else if let e = store.playlistsError {
            EmptyNote(icon: "wifi.exclamationmark", title: "Can't load the library", detail: e,
                      action: ("Try again", { Task { await store.refreshPlaylists() } }))
        } else {
            EmptyNote(icon: "square.stack", title: "No playlists yet",
                      detail: "Make one with +, then add songs from any ⋯ menu.")
        }
    }
}

/// What is kept on this iPhone: the kept playlists and how far each has got.
struct DownloadsTab: View {
    @EnvironmentObject private var offline: Offline
    @EnvironmentObject private var store: Store

    var body: some View {
        List {
            Section {
                HStack {
                    Text("\(offline.files.count) songs · \(formatBytes(offline.totalBytes))")
                        .font(.system(size: 14, weight: .medium).monospacedDigit())
                        .foregroundColor(Theme.soft)
                    Spacer()
                    if !offline.active.isEmpty {
                        Text("fetching \(offline.active.count)")
                            .font(.system(size: 13))
                            .foregroundColor(Theme.ok)
                    }
                    if !offline.failed.isEmpty {
                        Text("\(offline.failed.count) couldn't")
                            .font(.system(size: 13))
                            .foregroundColor(Theme.warm)
                    }
                }
                .listRowBackground(Color.clear)
            }
            if offline.kept.isEmpty {
                EmptyNote(icon: "arrow.down.circle", title: "Nothing kept yet",
                          detail: "Hold a playlist › Keep on iPhone, or tap ↓ on its page. It plays with no signal.")
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
            ForEach(offline.kept) { k in
                NavigationLink(value: Route.playlist(PlaylistRef(id: k.id, name: k.name))) {
                    if let p = store.playlists.first(where: { $0.id == k.id }) {
                        PlaylistRow(playlist: p)
                    } else {
                        HStack(spacing: 12) {
                            CoverView(url: nil, color: nil, size: 52)
                            Text(k.name).font(.system(size: 16, weight: .medium)).foregroundColor(Theme.text)
                            Spacer()
                            KeptBadge(playlistId: k.id)
                        }
                        .frame(height: 64)
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .swipeActions {
                    Button(role: .destructive) { offline.unkeep(k.id) } label: { Label("Stop Keeping", systemImage: "minus.circle") }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle("Downloads")
    }
}

struct LibraryLink: View {
    let icon: String
    let title: String
    let route: Route

    var body: some View {
        NavigationLink(value: route) {
            HStack(spacing: 14) {
                Image(systemName: icon)
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(Theme.soft)
                    .frame(width: 28)
                Text(title)
                    .font(.system(size: 18, weight: .medium))
                    .foregroundColor(Theme.text)
            }
            .frame(height: 46)
        }
    }
}

struct PlaylistRow: View {
    let playlist: Playlist
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var offline: Offline

    var body: some View {
        HStack(spacing: 12) {
            PlaylistCover(playlist: playlist, size: 52)
            VStack(alignment: .leading, spacing: 2) {
                Text(playlist.shownName)
                    .font(.system(size: 16, weight: .medium))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Text(playlist.subtitle)
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            if playlist.pinned {
                Image(systemName: "pin.fill")
                    .font(.system(size: 11))
                    .foregroundColor(Theme.faint)
            }
            KeptBadge(playlistId: playlist.id)
        }
        .frame(height: 64)
    }
}

/// Kept on the iPhone: a full green arrow, or how far the fetching has got.
struct KeptBadge: View {
    let playlistId: Int
    @EnvironmentObject private var offline: Offline

    var body: some View {
        if let p = offline.progress(playlistId) {
            if p.have >= p.want {
                Image(systemName: "arrow.down.circle.fill")
                    .font(.system(size: 16))
                    .foregroundColor(Theme.ok)
            } else {
                ZStack {
                    Circle().stroke(Theme.line, lineWidth: 2.5)
                    Circle()
                        .trim(from: 0, to: CGFloat(p.want == 0 ? 0 : Double(p.have) / Double(p.want)))
                        .stroke(Theme.ok, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                }
                .frame(width: 15, height: 15)
            }
        }
    }
}

