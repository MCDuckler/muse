import SwiftUI

/// Discover: only what is new to you, as the desktop has it — what those you follow
/// brought out (New Releases), this week's finds and what is trending (a card a list),
/// then single songs, each with why it is here.
struct DiscoverView: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var router: Router
    @State private var cards: [DiscoverCard] = []
    @State private var total = 0
    @State private var busy = false
    @State private var asked = false
    @State private var error: String?
    @State private var shown = 12

    private var fresh: [Made] { store.allMade.filter(\.isNew) }
    private var radar: Made? { fresh.first { $0.slug == "radar" } }
    private var lists: [Made] { fresh.filter { $0.slug != "radar" } }

    /// The picked songs, those already under New Releases left out.
    private var songs: [DiscoverCard] {
        let onRadar = Set(radar?.tracks.map(\.id) ?? [])
        return cards.filter { !onRadar.contains($0.track.id) }
    }

    var body: some View {
        NavigationStack(path: $router.discover) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 26) {
                    if let m = radar {
                        VStack(alignment: .leading, spacing: 6) {
                            BlockHead(title: "New Releases", hint: m.blurb) { app.go(.made(slug: m.slug, name: m.name)) }
                            MadeRows(made: m, rows: 3)
                        }
                    }
                    if !lists.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            BlockHead(title: "New to You", hint: "This week's finds, and what is trending in your genres")
                            MadeStrip(lists: lists)
                        }
                    }
                    if !songs.isEmpty {
                        VStack(alignment: .leading, spacing: 6) {
                            HStack(alignment: .firstTextBaseline) {
                                BlockHead(title: "Picked Song by Song", hint: "Each with why it is here")
                                Button {
                                    player.play(songs.map(\.track), name: "Discover")
                                } label: {
                                    Label("Play", systemImage: "play.fill")
                                        .font(.system(size: 14, weight: .semibold))
                                        .foregroundColor(Theme.ground)
                                        .padding(.horizontal, 14)
                                        .frame(height: 32)
                                        .background(Capsule().fill(Theme.high))
                                }
                                .buttonStyle(PressStyle())
                                .padding(.trailing, Theme.gutter)
                            }
                            ForEach(songs.prefix(shown)) { c in
                                WhyRow(track: c.track, why: c.why.isEmpty ? "from \(c.listName)" : c.why) {
                                    player.playNow(c.track)
                                }
                            }
                            if songs.count > shown || cards.count < total {
                                Button {
                                    shown += 12
                                    if songs.count < shown && cards.count < total { Task { await more() } }
                                } label: {
                                    Text(busy ? "Loading…" : "Show More")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(PillButton(filled: false))
                                .padding(.horizontal, Theme.gutter)
                                .padding(.top, 6)
                            }
                        }
                    }
                    if cards.isEmpty && fresh.isEmpty {
                        if let e = error {
                            EmptyNote(icon: "wifi.exclamationmark", title: "Nothing to discover", detail: e,
                                      action: ("Try again", { Task { await reload() } }))
                        } else if asked && !busy {
                            EmptyNote(icon: "sparkles", title: "Nothing new yet",
                                      detail: "The house makes its lists overnight from what you play.")
                        } else {
                            SkeletonRows(count: 6).padding(.horizontal, Theme.gutter)
                        }
                    }
                }
                .padding(.top, 8)
                .padding(.bottom, 28)
            }
            .background(Theme.ground)
            .navigationTitle("Discover")
            .refreshable { await reload() }
            .task { if !asked { await reload() } }
            .navigationDestination(for: Route.self) { RouteView(route: $0) }
        }
    }

    private func reload() async {
        asked = true
        cards = []
        total = 0
        shown = 12
        async let m: Void = store.refreshMade()
        await more()
        await m
    }

    private func more() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let r = try await app.api.discoverCards(offset: cards.count)
            let have = Set(cards.map(\.id))
            cards += r.cards.filter { !have.contains($0.id) }
            total = r.total
            error = nil
        } catch {
            if cards.isEmpty { self.error = APIError.from(error).message }
        }
    }
}

/// A block's head: its title, a word under it, and See All where there is more.
struct BlockHead: View {
    let title: String
    var hint: String = ""
    var more: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                Text(title)
                    .font(.system(size: 20, weight: .bold))
                    .foregroundColor(Theme.text)
                Spacer(minLength: 8)
                if let more = more {
                    Button("See All", action: more)
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(Theme.soft)
                }
            }
            if !hint.isEmpty {
                Text(hint)
                    .font(.system(size: 13))
                    .foregroundColor(Theme.muted)
                    .lineLimit(2)
            }
        }
        .padding(.horizontal, Theme.gutter)
    }
}

/// A song with why it is here under it.
struct WhyRow: View {
    let track: Track
    let why: String
    let play: () -> Void
    @EnvironmentObject private var player: Player

    var body: some View {
        Button(action: play) {
            TrackRow(track: track, playing: player.current?.id == track.id, dimmed: !player.isPlayable(track),
                     subtitle: why.isEmpty ? nil : "\(track.artistLine) · \(why)") {
                TrackMenu(track: track)
            }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, Theme.gutter)
        .contextMenu { TrackMenuItems(track: track) }
    }
}

/// The first few songs of a made list as rows.
struct MadeRows: View {
    let made: Made
    let rows: Int
    @EnvironmentObject private var player: Player

    var body: some View {
        ForEach(Array(made.tracks.prefix(rows).enumerated()), id: \.offset) { i, t in
            WhyRow(track: t, why: made.whys[safe: i] ?? "") {
                player.play(made.tracks, from: i, name: made.name)
            }
        }
    }
}

/// Made lists, one card each, sideways.
struct MadeStrip: View {
    let lists: [Made]
    @EnvironmentObject private var app: AppModel

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(lists) { m in
                    Button { app.go(.made(slug: m.slug, name: m.name)) } label: { MadeCard(made: m) }
                        .buttonStyle(PressStyle())
                        .contextMenu {
                            Button { app.player.play(m.tracks, name: m.name) } label: { Label("Play", systemImage: "play") }
                            Button { app.player.play(m.tracks, name: m.name, shuffle: true) } label: { Label("Shuffle", systemImage: "shuffle") }
                            Button { app.player.addAll(m.tracks, next: true, name: m.name) } label: { Label("Play Next", systemImage: "text.insert") }
                        }
                }
            }
            .padding(.horizontal, Theme.gutter)
        }
    }
}

/// A made list's sleeve: its own colour, its name on it, its blurb under.
struct MadeSleeve: View {
    let made: Made
    var size: CGFloat = 148

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            LinearGradient(colors: [Color(hue: made.hue, saturation: 0.62, brightness: 0.62),
                                    Color(hue: (made.hue + 0.08).truncatingRemainder(dividingBy: 1), saturation: 0.7, brightness: 0.28)],
                           startPoint: .topLeading, endPoint: .bottomTrailing)
            Text(made.name)
                .font(.system(size: size * 0.13, weight: .heavy))
                .foregroundColor(.white)
                .lineLimit(3)
                .minimumScaleFactor(0.7)
                .padding(size * 0.08)
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct MadeCard: View {
    let made: Made

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            MadeSleeve(made: made)
            Text(made.blurb.isEmpty ? "\(made.tracks.count) songs" : made.blurb)
                .font(.system(size: 12))
                .foregroundColor(Theme.muted)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
        }
        .frame(width: 148, alignment: .leading)
    }
}

/// One made list: played, shuffled, kept whole as a playlist; each song with why.
struct MadeListView: View {
    let slug: String
    let name: String
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var player: Player
    @State private var keeping = false

    var body: some View {
        List {
            if let m = store.madeList(slug) {
                VStack(spacing: 12) {
                    MadeSleeve(made: m, size: 180)
                        .shadow(color: .black.opacity(0.4), radius: 14, y: 7)
                    if !m.blurb.isEmpty {
                        Text(m.blurb)
                            .font(.system(size: 13))
                            .foregroundColor(Theme.muted)
                            .multilineTextAlignment(.center)
                    }
                    PlayShuffleRow(enabled: !m.tracks.isEmpty) {
                        player.play(m.tracks, name: m.name)
                    } shuffle: {
                        player.play(m.tracks, name: m.name, shuffle: true)
                    } extra: {
                        if m.keepable {
                            CircleIconButton(icon: keeping ? "hourglass" : "plus", label: "Keep as a playlist") { keep(m) }
                        }
                    }
                }
                .frame(maxWidth: .infinity)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .padding(.vertical, 8)
                ForEach(Array(m.tracks.enumerated()), id: \.offset) { i, t in
                    Button { player.play(m.tracks, from: i, name: m.name) } label: {
                        TrackRow(track: t, playing: player.current?.id == t.id, dimmed: !player.isPlayable(t),
                                 subtitle: (m.whys[safe: i] ?? "").isEmpty ? nil : "\(t.artistLine) · \(m.whys[i])") {
                            TrackMenu(track: t)
                        }
                    }
                    .buttonStyle(.plain)
                    .rowStyle()
                    .contextMenu { TrackMenuItems(track: t) }
                }
            } else {
                EmptyNote(icon: "sparkles", title: "This list is not here any more",
                          detail: "The house makes its lists again overnight.")
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .refreshable {
            await store.refreshHome()
            await store.refreshMade()
        }
    }

    private func keep(_ m: Made) {
        guard !keeping else { return }
        keeping = true
        Task {
            do {
                _ = try await app.api.keepMade(m.slug)
                Haptics.done()
                AppModel.shared.say("Kept as a playlist", icon: "music.note.list")
                await store.refreshPlaylists()
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
            keeping = false
        }
    }
}

/// Everything played lately, newest first.
struct RecentView: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @State private var tracks: [Track]?
    @State private var error: String?

    var body: some View {
        List {
            if let list = tracks {
                if list.isEmpty {
                    EmptyNote(icon: "clock", title: "Nothing played yet")
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                }
                ForEach(Array(list.enumerated()), id: \.offset) { _, t in
                    Button { player.playNow(t) } label: {
                        TrackRow(track: t, playing: player.current?.id == t.id, dimmed: !player.isPlayable(t)) {
                            TrackMenu(track: t)
                        }
                    }
                    .buttonStyle(.plain)
                    .rowStyle()
                    .contextMenu { TrackMenuItems(track: t) }
                }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't load it", detail: e,
                          action: ("Try again", { Task { await load() } }))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            } else {
                SkeletonRows(count: 10)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle("Recently Played")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        .task { if tracks == nil { await load() } }
    }

    private func load() async {
        do {
            let v: Lossy<Track> = try await app.api.get("/history", query: ["limit": "200"])
            tracks = v.items
            error = nil
        } catch {
            self.error = APIError.from(error).message
        }
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}
