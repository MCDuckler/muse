import SwiftUI

struct PlaylistView: View {
    let ref: PlaylistRef
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var offline: Offline
    @EnvironmentObject private var router: Router
    @Environment(\.dismiss) private var dismiss
    @State private var playlist: Playlist?
    @State private var rows: [PRow] = []
    @State private var error: String?
    @State private var filter = ""
    @State private var confirmKeep = false
    @State private var extending = false
    @StateObject private var ask = PlaylistAsk()
    @State private var selecting = false
    @State private var picked: Set<String> = []
    @State private var suggested: [Track] = []
    @State private var finding: MissingSong?
    /// Of the liked songs, only those hearted here.
    @State private var heartedHere = false

    struct PRow: Identifiable {
        let id: String
        let index: Int
        let track: Track
    }

    /// A row as it shows: a song, or one a service's list has and the house has not.
    enum Line: Identifiable {
        case song(PRow)
        case missing(MissingSong)
        var id: String {
            switch self {
            case .song(let r): return r.id
            case .missing(let m): return "missing-\(m.pos)"
            }
        }
    }

    private var missing: [MissingSong] { heartedHere ? [] : playlist?.missing ?? [] }

    private var lines: [Line] {
        let songs = shown
        let gone = missing
        guard !gone.isEmpty, !selecting, filter.trimmingCharacters(in: .whitespaces).isEmpty else { return songs.map(Line.song) }
        return MissingSong.placed(shown: songs.count, missing: gone.map(\.pos), ownOrder: playlist?.sort == "manual").map { i in
            i < songs.count ? Line.song(songs[i]) : Line.missing(gone[i - songs.count])
        }
    }

    private var shown: [PRow] {
        let f = filter.trimmingCharacters(in: .whitespaces)
        let hearted = playlist?.heartedHere ?? []
        let rows = heartedHere ? self.rows.filter { hearted.contains($0.track.id) } : self.rows
        guard !f.isEmpty else { return rows }
        return rows.filter {
            $0.track.name.localizedCaseInsensitiveContains(f) || $0.track.artistLine.localizedCaseInsensitiveContains(f)
        }
    }

    private var tracks: [Track] { playlist?.tracks ?? [] }
    private var canEdit: Bool { playlist?.canEdit ?? false }
    /// Kept in its own order: rows can be dragged.
    private var canReorder: Bool {
        canEdit && missing.isEmpty && playlist?.sort == "manual" && !heartedHere && filter.trimmingCharacters(in: .whitespaces).isEmpty && !selecting
    }
    private var pickedTracks: [Track] { rows.filter { picked.contains($0.id) }.map(\.track) }
    /// Songs that would fit a list of one's own (not Favourites, not a station).
    private var wantsSuggestions: Bool {
        guard let p = playlist else { return false }
        return p.canEdit && !p.isFavourites && !p.isStation && !p.saved
    }

    var body: some View {
        List {
            header
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 8, leading: Theme.gutter, bottom: 12, trailing: Theme.gutter))
            if playlist == nil {
                if let e = error {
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
            } else if rows.isEmpty && missing.isEmpty {
                EmptyNote(icon: "music.note", title: "No songs in here yet",
                          detail: canEdit ? "Add songs from any ⋯ menu." : nil)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
            ForEach(lines) { line in
                switch line {
                case .song(let row): songRow(row)
                case .missing(let m): missingRow(m)
                }
            }
            .onMove { from, to in
                guard canReorder, let f = from.first else { return }
                // List counts the destination before the row is lifted out; the house after.
                let dest = to > f ? to - 1 : to
                var list = rows
                let r = list.remove(at: f)
                list.insert(r, at: dest)
                rows = list.enumerated().map { i, r in PRow(id: r.id, index: i, track: r.track) }
                Task { await store.move(in: ref.id, from: f, to: dest) }
            }
            if wantsSuggestions && !suggested.isEmpty && !selecting {
                suggestionsStrip
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 18, leading: 0, bottom: 8, trailing: 0))
                    .moveDisabled(true)
            }
            if playlist?.isStation == true, let sid = playlist?.station?.id {
                Button {
                    extending = true
                    Task {
                        try? await app.api.extendStationPlaylist(sid)
                        await load()
                        extending = false
                    }
                } label: {
                    HStack {
                        Spacer()
                        if extending { ProgressView().tint(Theme.muted) }
                        Text(extending ? "Writing more…" : "More like this")
                        Spacer()
                    }
                }
                .buttonStyle(PillButton(filled: false))
                .disabled(extending)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .padding(.vertical, 12)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(playlistName)
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $filter, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Filter")
        .refreshable { await load() }
        .toolbar {
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                if playlist != nil && !rows.isEmpty {
                    Button(selecting ? "Done" : "Select") {
                        withAnimation(.easeInOut(duration: 0.2)) {
                            selecting.toggle()
                            picked = []
                        }
                    }
                }
                if let p = playlist, !selecting {
                    Menu {
                        PlaylistMenuItems(playlist: p, ask: ask)
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel("The playlist")
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            if selecting {
                SelectionBar(picked: pickedTracks, removable: canEdit, onRemove: {
                    let ids = pickedTracks.map(\.id)
                    Task {
                        await store.remove(ids, from: ref.id)
                        if let p = store.details[ref.id] { set(p) }
                    }
                }, onDone: {
                    selecting = false
                    picked = []
                })
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .playlistAsks(ask)
        .sheet(item: $finding) { m in FindMissingSheet(playlistId: playlist?.missingOn ?? ref.id, shownOn: ref.id, song: m).models(app) }
        .onAppear { ask.onDeleted = { id in if id == ref.id { dismiss() } } }
        .task { await open() }
        .onChange(of: store.readyTick) { _ in
            if let p = store.details[ref.id] { set(p) }
        }
        .confirmationDialog(keepQuestion, isPresented: $confirmKeep, titleVisibility: .visible) {
            Button("Keep on this iPhone") { offline.keep(ref.id, name: playlistName) }
            Button("Cancel", role: .cancel) {}
        }
        .onChange(of: store.details[ref.id]) { p in
            // renamed, sorted, a new cover, a song's tags put right
            if let p = p { set(p) }
        }
    }

    private func songRow(_ row: PRow) -> some View {
        Button {
            if selecting {
                if picked.contains(row.id) { picked.remove(row.id) } else { picked.insert(row.id) }
            } else {
                player.play(tracks, from: row.index, name: playlistName, stationId: playlist?.station?.id)
            }
        } label: {
            HStack(spacing: 10) {
                if selecting {
                    Image(systemName: picked.contains(row.id) ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 21))
                        .foregroundColor(picked.contains(row.id) ? Theme.high : Theme.faint)
                }
                TrackRow(track: row.track, playing: player.current?.id == row.track.id,
                         dimmed: !player.isOffered(row.track)) {
                    // (the service this list is kept on as well has not got it)
                    if playlist?.onlyHere.contains(row.track.id) == true {
                        Text("Only here").font(.system(size: 11)).foregroundColor(Theme.faint).fixedSize()
                    }
                    if !selecting { TrackMenu(track: row.track) }
                }
            }
        }
        .buttonStyle(.plain)
        .rowStyle()
        .contextMenu { TrackMenuItems(track: row.track) }
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            Button { player.add(row.track, next: true) } label: { Label("Next", systemImage: "text.insert") }
                .tint(Theme.blue)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: canEdit) {
            if canEdit {
                Button(role: .destructive) {
                    Task { await store.remove([row.track.id], from: ref.id) }
                } label: { Label("Remove", systemImage: "minus.circle") }
            }
            Button { player.add(row.track, next: false) } label: { Label("Queue", systemImage: "text.append") }
                .tint(Theme.edge)
        }
        .moveDisabled(!canReorder)
    }

    /// A song that is not here: its name greyed, why, and a way to find it.
    private func missingRow(_ m: MissingSong) -> some View {
        HStack(spacing: 12) {
            RoundedRectangle(cornerRadius: 4, style: .continuous)
                .stroke(Theme.line, style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                .frame(width: Theme.rowCover, height: Theme.rowCover)
            VStack(alignment: .leading, spacing: 2) {
                Text(m.title)
                    .font(.system(size: 16, weight: .medium))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
                Text(m.artists.isEmpty ? m.reason : "\(m.artistLine) · \(m.reason)")
                    .font(.system(size: 13))
                    .foregroundColor(Theme.faint)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            // (only Spotify's are looked for by hand)
            if playlist?.source?.provider == "spotify" {
                Button("Find It") {
                    Haptics.tap()
                    finding = m
                }
                .buttonStyle(.borderless)
                .font(.system(size: 14, weight: .semibold))
                .foregroundColor(Theme.blue)
                .padding(.trailing, 10)
            }
        }
        .frame(height: Theme.rowHeight)
        .rowStyle()
        .moveDisabled(true)
    }

    private var playlistName: String {
        playlist?.shownName ?? ref.name
    }

    private var keepBytes: Int64 {
        tracks.filter { $0.isReady }.reduce(Int64(0)) { $0 + Int64($1.bytes ?? 4_000_000) }
    }

    private var keepQuestion: String {
        "\(tracks.filter { $0.isReady }.count) songs, about \(formatBytes(keepBytes))."
    }

    private var subtitle: String {
        guard let p = playlist else { return "" }
        var parts: [String] = []
        parts.append("\(p.count) song\(p.count == 1 ? "" : "s")")
        if p.totalSeconds > 0 { parts.append(formatLength(p.totalSeconds)) }
        if p.isStation { parts.append("station") }
        if p.saved, let o = p.ownerName { parts.append("by \(o)") }
        return parts.joined(separator: " · ")
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 14) {
                if let p = playlist {
                    PlaylistCover(playlist: p, size: 116, radius: 8)
                        .shadow(color: .black.opacity(0.35), radius: 10, y: 5)
                } else {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(Theme.raised)
                        .frame(width: 116, height: 116)
                }
                VStack(alignment: .leading, spacing: 5) {
                    Text(playlistName)
                        .font(.system(size: 21, weight: .bold))
                        .foregroundColor(Theme.text)
                        .lineLimit(3)
                        .minimumScaleFactor(0.8)
                    Text(subtitle)
                        .font(.system(size: 13))
                        .foregroundColor(Theme.muted)
                        .lineLimit(2)
                    if let s = playlist?.source {
                        Text(s.line(missing: missing.count))
                            .font(.system(size: 12))
                            .foregroundColor(s.trouble == nil ? Theme.muted : Theme.warm)
                            .lineLimit(3)
                    }
                    if playlist?.isFavourites == true && playlist?.source != nil {
                        Button {
                            Haptics.tap()
                            heartedHere.toggle()
                        } label: {
                            Label("Hearted here", systemImage: heartedHere ? "heart.fill" : "heart")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundColor(heartedHere ? Theme.ground : Theme.soft)
                                .padding(.horizontal, 10)
                                .frame(height: 26)
                                .background(Capsule().fill(heartedHere ? Theme.high : Theme.raised))
                        }
                        .buttonStyle(.borderless)
                    }
                    if let k = offline.progress(ref.id) {
                        HStack(spacing: 4) {
                            Image(systemName: k.have >= k.want ? "arrow.down.circle.fill" : "arrow.down.circle")
                            Text(k.have >= k.want ? "On this iPhone" : "Keeping \(k.have) of \(k.want)")
                        }
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(Theme.ok)
                    }
                }
                Spacer(minLength: 0)
            }
            PlayShuffleRow(enabled: !tracks.isEmpty) {
                player.play(tracks, name: playlistName, stationId: playlist?.station?.id)
            } shuffle: {
                player.play(tracks, name: playlistName, shuffle: true, stationId: playlist?.station?.id)
            } extra: {
                CircleIconButton(icon: offline.isKept(ref.id) ? "checkmark.circle.fill" : "arrow.down.circle",
                                 tint: offline.isKept(ref.id) ? Theme.ok : Theme.high,
                                 label: offline.isKept(ref.id) ? "Stop keeping on this iPhone" : "Keep on this iPhone") {
                    if offline.isKept(ref.id) {
                        offline.unkeep(ref.id)
                    } else if keepBytes > 400_000_000 {
                        confirmKeep = true
                    } else {
                        offline.keep(ref.id, name: playlistName)
                    }
                }
            }
        }
    }

    /// Songs from the library that would fit, each put on with its +.
    private var suggestionsStrip: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionTitle(text: "Suggested Songs").padding(.horizontal, Theme.gutter)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 12) {
                    ForEach(suggested) { t in
                        VStack(alignment: .leading, spacing: 4) {
                            ZStack(alignment: .bottomTrailing) {
                                Button { player.play([t], name: "Now") } label: {
                                    CoverView(url: app.api.coverURL(t, small: false), color: t.coverColor, size: 112, radius: 6)
                                }
                                .buttonStyle(.plain)
                                Button {
                                    Haptics.tap()
                                    suggested.removeAll { $0.id == t.id }
                                    Task {
                                        if await store.setOn(ref.id, trackIds: [t.id], true) { await load() }
                                    }
                                } label: {
                                    Image(systemName: "plus")
                                        .font(.system(size: 14, weight: .bold))
                                        .foregroundColor(Theme.ground)
                                        .frame(width: 30, height: 30)
                                        .background(Circle().fill(Theme.high))
                                        .padding(6)
                                }
                                .accessibilityLabel("Add \(t.name)")
                            }
                            Text(t.name)
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(Theme.text)
                                .lineLimit(1)
                            Text(t.artistLine)
                                .font(.system(size: 12))
                                .foregroundColor(Theme.muted)
                                .lineLimit(1)
                        }
                        .frame(width: 112)
                        .contextMenu { TrackMenuItems(track: t) }
                    }
                }
                .padding(.horizontal, Theme.gutter)
            }
        }
    }

    /// What is known at once (memory, disk, the kept copy), then the house.
    private func open() async {
        if playlist == nil {
            if let p = await store.cachedPlaylist(ref.id) {
                set(p)
            } else if let p = await offline.savedList(ref.id) {
                set(p)
            }
        }
        await load()
    }

    private func load() async {
        do {
            let p = try await store.refreshPlaylist(ref.id)
            set(p)
            error = nil
            if wantsSuggestions { suggested = (try? await app.api.suggested(for: ref.id)) ?? [] }
        } catch {
            if playlist == nil { self.error = APIError.from(error).message }
        }
    }

    private func set(_ p: Playlist) {
        playlist = p
        rows = (p.tracks ?? []).enumerated().map { i, t in
            PRow(id: "\(t.pos ?? i)-\(t.id)", index: i, track: t)
        }
        if DemoScreen.name == "select" && !selecting {
            selecting = true
            picked = Set(rows.prefix(3).map(\.id))
        }
    }
}
