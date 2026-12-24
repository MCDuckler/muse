import AVKit
import SwiftUI

struct RootView: View {
    @EnvironmentObject private var app: AppModel

    var body: some View {
        ZStack {
            Theme.ground.ignoresSafeArea()
            if app.signedIn {
                Shell()
                    .transition(.opacity)
            } else {
                LoginView()
                    .transition(.opacity)
            }
        }
        .animation(.easeInOut(duration: 0.25), value: app.signedIn)
    }
}

/// Four tabs, each with its own navigation kept alive; the player above the bar.
struct Shell: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var router: Router
    @State private var started = false

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                HomeView().tabbed(app.tab == .home)
                SearchView().tabbed(app.tab == .search)
                LibraryView().tabbed(app.tab == .library)
                DiscoverView().tabbed(app.tab == .discover)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            if player.hasSomething {
                MiniPlayer()
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            TabBar(selected: app.tab) { tab in
                if tab == app.tab {
                    withAnimation { router.popToRoot(tab) }
                } else {
                    app.tab = tab
                }
            }
        }
        .animation(.spring(response: 0.35, dampingFraction: 0.9), value: player.hasSomething)
        .ignoresSafeArea(.keyboard, edges: .bottom)
        .overlay(alignment: .bottom) {
            if let t = app.toast, !app.nowPlayingOpen {
                ToastView(toast: t)
                    .padding(.bottom, player.hasSomething ? 128 : 68)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .allowsHitTesting(false)
            }
        }
        .sheet(isPresented: $app.nowPlayingOpen) {
            NowPlayingView(mode: DemoScreen.name == "queue" ? .queue : (DemoScreen.name == "lyrics" ? .lyrics : .cover))
                .models(app)
        }
        .sheet(item: Binding(get: { app.nowPlayingOpen ? nil : app.editing }, set: { app.editing = $0 })) { t in
            EditDetailsSheet(track: t).models(app)
        }
        .sheet(item: Binding(get: { app.nowPlayingOpen ? nil : app.adding }, set: { app.adding = $0 })) { b in
            AddToPlaylistSheet(batch: b).models(app)
        }
        .sheet(isPresented: Binding(get: { app.showJam && !app.nowPlayingOpen }, set: { app.showJam = $0 })) {
            JamSheet().models(app)
        }
        .onAppear {
            guard !started else { return }
            started = true
            if app.demo { DemoScreen.setUp(app) }
            app.refresh(force: true)
        }
    }
}

/// Where each tab's stack goes when something is pushed onto it.
struct RouteView: View {
    let route: Route

    var body: some View {
        switch route {
        case .playlist(let r): PlaylistView(ref: r)
        case .artist(let n): ArtistView(name: n)
        case .album(let r): AlbumView(ref: r)
        case .artists: ArtistsList()
        case .albums: AlbumsGrid()
        case .songs: SongsList()
        case let .smart(id, name): SmartListView(id: id, name: name)
        case .found(let f): FoundListView(found: f)
        case let .made(slug, name): MadeListView(slug: slug, name: name)
        case .recent: RecentView()
        case .services: ServicesView()
        }
    }
}

extension View {
    /// Every shared model, for the root and for each sheet.
    func models(_ app: AppModel) -> some View {
        self.environmentObject(app)
            .environmentObject(app.player)
            .environmentObject(app.player.clock)
            .environmentObject(app.store)
            .environmentObject(app.offline)
            .environmentObject(app.reach)
            .environmentObject(app.router)
            .environmentObject(app.live)
            .environmentObject(app.room)
            .environmentObject(app.updates)
    }

    /// Shown, or kept alive but out of the way.
    func tabbed(_ on: Bool) -> some View {
        self.opacity(on ? 1 : 0)
            .allowsHitTesting(on)
            .accessibilityHidden(!on)
            .zIndex(on ? 1 : 0)
    }
}

struct TabBar: View {
    let selected: AppModel.Tab
    let pick: (AppModel.Tab) -> Void

    var body: some View {
        HStack(spacing: 0) {
            item(.home, "Home", "house", "house.fill")
            item(.search, "Search", "magnifyingglass", "magnifyingglass")
            item(.library, "Library", "square.stack", "square.stack.fill")
            item(.discover, "Discover", "sparkles", "sparkles")
        }
        .frame(height: 49)
        .background(
            Theme.ground
                .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 0.5) }
                .ignoresSafeArea(edges: .bottom)
        )
    }

    private func item(_ tab: AppModel.Tab, _ title: String, _ icon: String, _ on: String) -> some View {
        let isOn = selected == tab
        return Button {
            Haptics.tap()
            pick(tab)
        } label: {
            VStack(spacing: 3) {
                Image(systemName: isOn ? on : icon)
                    .font(.system(size: 20, weight: isOn ? .semibold : .regular))
                    .frame(height: 24)
                Text(title)
                    .font(.system(size: 10, weight: .medium))
            }
            .foregroundColor(isOn ? Theme.high : Theme.faint)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

struct MiniPlayer: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var room: Room

    var body: some View {
        if let t = player.current {
            HStack(spacing: 12) {
                CoverView(url: app.api.coverURL(t, small: true), color: t.coverColor, size: 42, radius: 5)
                VStack(alignment: .leading, spacing: 1) {
                    Text(t.name)
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(Theme.text)
                        .lineLimit(1)
                    HStack(spacing: 5) {
                        if room.onAir {
                            Image(systemName: "person.2.fill")
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundColor(Theme.red)
                                .accessibilityLabel("In a jam")
                        }
                        Text(t.artistLine)
                            .font(.system(size: 13))
                            .foregroundColor(Theme.muted)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                Button { player.toggle() } label: {
                    ZStack {
                        if player.isPlaying && player.isBuffering {
                            ProgressView().tint(Theme.high)
                        } else {
                            Image(systemName: player.looksPlaying ? "pause.fill" : "play.fill")
                                .font(.system(size: 22, weight: .semibold))
                        }
                    }
                    .foregroundColor(Theme.high)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(PressStyle())
                .accessibilityLabel(player.looksPlaying ? "Pause" : "Play")
                Button { player.next() } label: {
                    Image(systemName: "forward.fill")
                        .font(.system(size: 19, weight: .semibold))
                        .foregroundColor(Theme.soft)
                        .frame(width: 40, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(PressStyle())
                .accessibilityLabel("Next")
            }
            .padding(.leading, 10)
            .padding(.trailing, 6)
            .frame(height: 60)
            .background(Theme.panel)
            .overlay(alignment: .top) { MiniProgress() }
            .contentShape(Rectangle())
            .onTapGesture { app.nowPlayingOpen = true }
            .gesture(
                DragGesture(minimumDistance: 14).onEnded { v in
                    let dx = v.translation.width
                    let dy = v.translation.height
                    if abs(dx) > abs(dy), abs(dx) > 50 {
                        Haptics.tap()
                        if dx < 0 { player.next() } else { player.previous() }
                    } else if dy < -24 {
                        app.nowPlayingOpen = true
                    }
                }
            )
            .accessibilityElement(children: .contain)
        }
    }
}

/// The thin line along the mini player's top: how far into the song.
struct MiniProgress: View {
    @EnvironmentObject private var clock: Clock

    var body: some View {
        GeometryReader { g in
            let f = clock.duration > 0 ? min(max(clock.elapsed / clock.duration, 0), 1) : 0
            ZStack(alignment: .leading) {
                Rectangle().fill(Theme.line)
                Rectangle().fill(Theme.high.opacity(0.85)).frame(width: g.size.width * CGFloat(f))
            }
        }
        .frame(height: 2)
    }
}

struct AirPlayButton: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = UIColor(Theme.muted)
        v.activeTintColor = UIColor(Theme.high)
        v.prioritizesVideoDevices = false
        return v
    }

    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}
