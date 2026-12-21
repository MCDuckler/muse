import SwiftUI

struct NowPlayingView: View {
    enum Mode { case cover, lyrics, queue }

    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var live: Live
    @EnvironmentObject private var room: Room
    @Environment(\.dismiss) private var dismiss
    @State private var mode: Mode
    @State private var showDevices = false

    init(mode: Mode = .cover) {
        _mode = State(initialValue: mode)
    }

    var body: some View {
        GeometryReader { geo in
            VStack(spacing: 0) {
                header
                switch mode {
                case .cover:
                    cover(geo.size)
                        .transition(.opacity)
                case .lyrics:
                    if let t = player.current {
                        compactNow(t)
                        LyricsView(track: t)
                            .frame(maxHeight: .infinity)
                            .transition(.opacity)
                    }
                case .queue:
                    QueueList()
                        .frame(maxHeight: .infinity)
                        .transition(.opacity)
                }
                Scrubber()
                    .padding(.horizontal, 24)
                    .padding(.top, mode == .cover ? 14 : 8)
                TransportRow()
                    .padding(.horizontal, 20)
                    .padding(.vertical, 6)
                bottomRow
            }
        }
        .background(backdrop.ignoresSafeArea())
        .overlay(alignment: .bottom) {
            if let t = app.toast {
                ToastView(toast: t)
                    .padding(.bottom, 110)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .allowsHitTesting(false)
            }
        }
        .preferredColorScheme(.dark)
        .sheet(isPresented: $showDevices) { DevicesSheet().models(app) }
        .sheet(item: Binding(get: { app.nowPlayingOpen ? app.editing : nil }, set: { app.editing = $0 })) { t in
            EditDetailsSheet(track: t).models(app)
        }
        .sheet(item: Binding(get: { app.nowPlayingOpen ? app.adding : nil }, set: { app.adding = $0 })) { b in
            AddToPlaylistSheet(batch: b).models(app)
        }
        .sheet(isPresented: Binding(get: { app.nowPlayingOpen && app.showJam }, set: { app.showJam = $0 })) {
            JamSheet().models(app)
        }
    }

    private var backdrop: some View {
        LinearGradient(colors: [Theme.backdrop(player.current?.coverColor), Theme.ground],
                       startPoint: .top, endPoint: .bottom)
            .animation(.easeInOut(duration: 0.6), value: player.current?.coverColor)
    }

    private var header: some View {
        HStack {
            Button { dismiss() } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(Theme.soft)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("Close")
            Spacer()
            if room.onAir, let j = room.jam {
                Button { app.showJam = true } label: {
                    VStack(spacing: 1) {
                        HStack(spacing: 5) {
                            LiveDot(size: 6)
                            Text(j.listening > 1 ? "JAM · \(j.listening) LISTENING" : "JAM")
                                .font(Theme.label(10))
                                .tracking(1.2)
                                .foregroundColor(Theme.red)
                        }
                        HStack(spacing: 4) {
                            Text(j.title)
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(Theme.soft)
                                .lineLimit(1)
                            if room.isGuest && !room.listening {
                                Image(systemName: "speaker.slash.fill")
                                    .font(.system(size: 10))
                                    .foregroundColor(Theme.muted)
                            }
                        }
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("\(j.title). Open the jam")
            } else {
                VStack(spacing: 1) {
                    HStack(spacing: 4) {
                        if player.sleepAt != nil || player.sleepAtEnd {
                            Image(systemName: "moon.fill").font(.system(size: 9))
                        }
                        Text("PLAYING FROM")
                            .font(Theme.label(10))
                            .tracking(1.2)
                    }
                    .foregroundColor(Theme.faint)
                    Text(player.queue?.name ?? "")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(Theme.soft)
                        .lineLimit(1)
                }
            }
            Spacer()
            Menu { menu } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(Theme.soft)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("More")
        }
        .padding(.horizontal, 8)
        .padding(.top, 6)
    }

    @ViewBuilder
    private var menu: some View {
        if let t = player.current {
            Section {
                Button { app.adding = TrackBatch(tracks: [t]) } label: {
                    Label("Add to a playlist…", systemImage: "text.badge.plus")
                }
                if let a = t.artists.first {
                    Button { app.goArtist(a) } label: { Label("Go to \(a)", systemImage: "music.mic") }
                }
                if let al = t.album, !al.isEmpty {
                    Button { app.goAlbum(of: t) } label: { Label("Go to the record", systemImage: "square.stack") }
                }
                Button { player.startStation(kind: "track", trackId: t.id) } label: {
                    Label("Start a station", systemImage: "dot.radiowaves.left.and.right")
                }
            }
        }
        Section {
            Button { app.showJam = true } label: {
                Label(room.inJam ? "The jam…" : "Listen together…", systemImage: "person.2")
            }
            if room.isGuest {
                Button { room.setListening(!room.listening) } label: {
                    Label(room.listening ? "Stop playing it here" : "Play it here too",
                          systemImage: room.listening ? "speaker.slash" : "speaker.wave.2")
                }
            }
        }
        Section {
            Menu {
                if player.sleepAt != nil || player.sleepAtEnd {
                    Button { player.cancelSleep() } label: { Label("Turn off", systemImage: "moon.zzz") }
                }
                ForEach([15, 30, 45, 60, 90], id: \.self) { m in
                    Button("\(m) minutes") { player.sleep(minutes: m) }
                }
                Button("End of this song") { player.sleepAtEndOfSong() }
            } label: {
                Label(sleepLabel, systemImage: "moon")
            }
            Button { player.toggleShuffle() } label: {
                Label(player.isShuffled ? "Shuffle Off" : "Shuffle", systemImage: "shuffle")
            }
        }
        Section {
            if let t = player.current {
                Button(role: .destructive) { player.notForMe(t) } label: {
                    Label("Not for me", systemImage: "hand.thumbsdown")
                }
            }
            Button { app.sendReport(reason: "asked from the player", manual: true) } label: {
                Label("Send playback report", systemImage: "ladybug")
            }
        }
    }

    private var sleepLabel: String {
        if player.sleepAtEnd { return "Sleep: end of song" }
        if let s = player.sleepAt {
            let m = max(1, Int((s.timeIntervalSinceNow / 60).rounded(.up)))
            return "Sleep: \(m) min left"
        }
        return "Sleep timer"
    }

    private func cover(_ size: CGSize) -> some View {
        let side = max(120, min(size.width - 48, size.height * 0.46))
        return VStack(spacing: 0) {
            Spacer(minLength: 6)
            if let t = player.current {
                CoverView(url: app.api.coverURL(t, small: false), color: t.coverColor, size: side, radius: 10)
                    .id(t.id)
                    .transition(.opacity.combined(with: .scale(scale: 0.97)))
                    .shadow(color: .black.opacity(0.45), radius: 24, y: 12)
                    .scaleEffect(player.looksPlaying ? 1 : 0.92)
                    .animation(.spring(response: 0.45, dampingFraction: 0.8), value: player.looksPlaying)
                    .animation(.easeInOut(duration: 0.3), value: t.id)
                    .gesture(
                        DragGesture(minimumDistance: 30).onEnded { v in
                            if v.translation.width < -60 { player.next() }
                            if v.translation.width > 60 { player.previous() }
                        }
                    )
                    .accessibilityLabel("Cover. Swipe for the next or the last song.")
                Spacer(minLength: 14)
                titleRow(t)
                    .padding(.horizontal, 24)
            } else {
                Spacer()
            }
        }
    }

    private func titleRow(_ t: Track) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(t.name)
                    .font(.system(size: 21, weight: .bold))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Button { app.goArtist(t.artists.first) } label: {
                    Text(t.artistLine)
                        .font(.system(size: 16))
                        .foregroundColor(Theme.muted)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .disabled(t.artists.isEmpty)
            }
            Spacer(minLength: 0)
            HeartButton(trackId: t.id)
        }
    }

    /// The song, small, above the lyrics.
    private func compactNow(_ t: Track) -> some View {
        HStack(spacing: 12) {
            CoverView(url: app.api.coverURL(t, small: true), color: t.coverColor, size: 48, radius: 5)
            VStack(alignment: .leading, spacing: 2) {
                Text(t.name)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Text(t.artistLine)
                    .font(.system(size: 14))
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            HeartButton(trackId: t.id)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 6)
    }

    private var bottomRow: some View {
        HStack(spacing: 6) {
            AirPlayButton()
                .frame(width: 40, height: 44)
            modeButton(icon: "hifispeaker.2", on: false, label: "Devices") { showDevices = true }
                .overlay(alignment: .topTrailing) {
                    if live.others.contains(where: { $0.playing }) {
                        Circle().fill(Theme.ok).frame(width: 7, height: 7).offset(x: -6, y: 8)
                    }
                }
            modeButton(icon: room.inJam ? "person.2.fill" : "person.2", on: false, label: "Jam") { app.showJam = true }
                .overlay(alignment: .topTrailing) {
                    if room.inJam {
                        Circle().fill(Theme.red).frame(width: 7, height: 7).offset(x: -6, y: 8)
                    }
                }
            Spacer()
            if let w = player.waitingFor {
                HStack(spacing: 6) {
                    ProgressView().scaleEffect(0.7).tint(Theme.muted)
                    Text("Getting \(w.name)")
                        .font(.system(size: 12))
                        .foregroundColor(Theme.muted)
                        .lineLimit(1)
                }
                Spacer()
            }
            modeButton(icon: "quote.bubble", on: mode == .lyrics, label: "Lyrics") { flip(.lyrics) }
            modeButton(icon: "list.bullet", on: mode == .queue, label: "Queue") { flip(.queue) }
        }
        .padding(.horizontal, 18)
        .padding(.bottom, 6)
    }

    private func flip(_ m: Mode) {
        Haptics.tap()
        withAnimation(.easeInOut(duration: 0.22)) { mode = mode == m ? .cover : m }
    }

    private func modeButton(icon: String, on: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 17, weight: .semibold))
                .foregroundColor(on ? Theme.ground : Theme.soft)
                .frame(width: 36, height: 32)
                .background(RoundedRectangle(cornerRadius: 8).fill(on ? Theme.high : Color.clear))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct HeartButton: View {
    let trackId: Int
    @EnvironmentObject private var store: Store

    var body: some View {
        let on = store.isFavourite(trackId)
        Button { store.toggleFavourite(trackId) } label: {
            Image(systemName: on ? "heart.fill" : "heart")
                .font(.system(size: 22, weight: .semibold))
                .foregroundColor(on ? Theme.red : Theme.soft)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
        .accessibilityLabel(on ? "Remove from Favourites" : "Add to Favourites")
    }
}

struct Scrubber: View {
    @EnvironmentObject private var clock: Clock
    @EnvironmentObject private var player: Player
    @State private var dragging: Double?

    var body: some View {
        let duration = max(clock.duration, 0.1)
        let value = dragging ?? clock.elapsed
        let f = CGFloat(min(max(value / duration, 0), 1))
        VStack(spacing: 4) {
            GeometryReader { g in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.white.opacity(0.16))
                    Capsule().fill(Theme.high).frame(width: max(6, g.size.width * f))
                }
                .frame(height: dragging == nil ? 4 : 8)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { v in
                            let x = min(max(v.location.x / max(g.size.width, 1), 0), 1)
                            dragging = Double(x) * duration
                        }
                        .onEnded { _ in
                            if let d = dragging { player.seek(to: d) }
                            dragging = nil
                        }
                )
                .animation(.easeOut(duration: 0.15), value: dragging == nil)
            }
            .frame(height: 26)
            HStack {
                Text(formatTime(value))
                Spacer()
                Text("-" + formatTime(max(0, duration - value)))
            }
            .font(.system(size: 12, weight: .medium).monospacedDigit())
            .foregroundColor(Theme.muted)
        }
        .accessibilityElement()
        .accessibilityLabel("Position")
        .accessibilityValue(formatTime(value))
    }
}

struct TransportRow: View {
    @EnvironmentObject private var player: Player

    var body: some View {
        let mode = player.queue?.repeatMode ?? .off
        HStack {
            Button { player.toggleShuffle() } label: {
                Image(systemName: "shuffle")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(player.isShuffled ? Theme.high : Theme.faint)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(player.isShuffled ? Color.white.opacity(0.12) : Color.clear).frame(width: 34, height: 34))
            }
            .accessibilityLabel(player.isShuffled ? "Shuffle on" : "Shuffle off")
            Spacer()
            Button { player.previous() } label: {
                Image(systemName: "backward.fill")
                    .font(.system(size: 28))
                    .foregroundColor(Theme.high)
                    .frame(width: 56, height: 56)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("Previous")
            Spacer()
            Button { player.toggle() } label: {
                ZStack {
                    Circle().fill(Theme.high)
                    if player.isPlaying && player.isBuffering {
                        ProgressView().tint(Theme.ground)
                    } else {
                        Image(systemName: player.looksPlaying ? "pause.fill" : "play.fill")
                            .font(.system(size: 28, weight: .semibold))
                            .foregroundColor(Theme.ground)
                            .offset(x: player.looksPlaying ? 0 : 2)
                    }
                }
                .frame(width: 68, height: 68)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel(player.looksPlaying ? "Pause" : "Play")
            Spacer()
            Button { player.next() } label: {
                Image(systemName: "forward.fill")
                    .font(.system(size: 28))
                    .foregroundColor(Theme.high)
                    .frame(width: 56, height: 56)
            }
            .buttonStyle(PressStyle())
            .accessibilityLabel("Next")
            Spacer()
            Button { player.cycleRepeat() } label: {
                Image(systemName: mode == .one ? "repeat.1" : "repeat")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(mode == .off ? Theme.faint : Theme.high)
                    .frame(width: 44, height: 44)
                    .background(Circle().fill(mode == .off ? Color.clear : Color.white.opacity(0.12)).frame(width: 34, height: 34))
            }
            .accessibilityLabel("Repeat \(mode.rawValue)")
        }
    }
}

/// The queue, laid out as the desktop app's Playing Next panel: what has played (folded
/// away), the Play Nexts, the rest of the list, what Autoplay or a station put on the
/// end. Tap to go there, hold for the row's menu, drag to move, swipe to take off. The
/// head holds Shuffle, Repeat, Autoplay and the queue's menu.
struct QueueList: View {
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var room: Room
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var app: AppModel

    @State private var showHistory = false
    @State private var naming = false
    @State private var saveName = ""

    var body: some View {
        if let q = player.queue {
            let history = q.history(before: player.index)
            let sections = q.sections(after: player.index)
            VStack(spacing: 0) {
            // The head stays put, as on the desktop: name, toggles, the queue's menu.
            queueHeader(q)
                .padding(.leading, 16)
                .padding(.trailing, 8)
                .padding(.bottom, 4)
            ScrollViewReader { proxy in
                List {
                    if !history.isEmpty {
                        Button {
                            withAnimation(.easeInOut(duration: 0.2)) { showHistory.toggle() }
                        } label: {
                            HStack(spacing: 5) {
                                sectionTitle("History · \(history.count)")
                                Image(systemName: showHistory ? "chevron.down" : "chevron.right")
                                    .font(.system(size: 10, weight: .bold))
                                    .foregroundColor(Theme.faint)
                                Spacer()
                            }
                            .frame(minHeight: 32)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .sectionRow()
                        if showHistory {
                            ForEach(history.reversed()) { r in
                                row(q, r.index, r.track, past: true)
                            }
                        }
                    }
                    if let t = q.track(at: player.index) {
                        sectionTitle("Now Playing").sectionRow().id("now")
                        row(q, player.index, t, past: false)
                    }
                    ForEach(sections) { sec in
                        sectionTitle(title(sec.origin, q)).sectionRow()
                        ForEach(sec.rows) { r in
                            row(q, r.index, r.track, past: false)
                        }
                        .onMove { from, to in
                            guard let f = from.first else { return }
                            // List counts the destination before the row is lifted out;
                            // the house counts it after.
                            let first = sec.rows.first?.index ?? 0
                            let dest = to > f ? to - 1 : to
                            player.move(from: first + f, to: first + dest)
                        }
                    }
                    if sections.isEmpty {
                        Text(player.autoplay && q.id > 0 && !room.isGuest
                             ? "Nothing after this one: Autoplay puts a station on near the end."
                             : "Nothing after this one. Play Next or Add to Queue puts songs here.")
                            .font(.system(size: 13))
                            .foregroundColor(Theme.muted)
                            .padding(.vertical, 12)
                            .sectionRow()
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .environment(\.defaultMinListRowHeight, 30)
                .onAppear { proxy.scrollTo("now", anchor: .top) }
            }
            }
            .alert("Save as Playlist", isPresented: $naming) {
                TextField("Name", text: $saveName)
                Button("Save") { player.saveQueueAsPlaylist(name: saveName) }
                Button("Cancel", role: .cancel) {}
            }
        } else {
            EmptyNote(icon: "list.bullet", title: "Nothing queued")
        }
    }

    private func title(_ o: QueueOrigin, _ q: QueueState) -> String {
        switch o {
        case .next: return "Playing Next"
        case .list: return "Continue from \(q.name)"
        case .radio: return q.isStation ? "From the Station" : "Autoplay"
        }
    }

    private func sectionTitle(_ s: String) -> some View {
        Text(s.uppercased())
            .font(Theme.label(10))
            .tracking(1.1)
            .foregroundColor(Theme.faint)
            .lineLimit(1)
            .padding(.top, 8)
    }

    private func row(_ q: QueueState, _ i: Int, _ t: Track, past: Bool) -> some View {
        let playing = i == player.index
        let canTakeOff = !past && !(room.isGuest && playing)
        return Button { player.jump(to: i) } label: {
            TrackRow(track: t, playing: playing, dimmed: past || !player.isPlayable(t)) {
                if QueueOrigin(house: t.origin) == .next && !past && !playing {
                    Image(systemName: "text.line.first.and.arrowtriangle.forward")
                        .font(.system(size: 11))
                        .foregroundColor(Theme.faint)
                        .accessibilityLabel("Play Next")
                }
            }
        }
        .buttonStyle(.plain)
        .opacity(past ? 0.6 : 1)
        .listRowBackground(playing ? Color.white.opacity(0.06) : Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 12))
        .moveDisabled(past || playing)
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            if canTakeOff {
                Button(role: .destructive) { player.remove(at: i) } label: {
                    Label("Take Off", systemImage: "minus.circle")
                }
            }
        }
        .contextMenu {
            if !playing {
                Button { player.jump(to: i) } label: { Label("Play Now", systemImage: "play") }
            }
            if !past && i > player.index + 1 {
                Button { player.playNext(at: i) } label: {
                    Label("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward")
                }
            }
            if canTakeOff {
                Button(role: .destructive) { player.remove(at: i) } label: {
                    Label("Take off Up Next", systemImage: "minus.circle")
                }
            }
            Divider()
            if let album = t.album, !album.isEmpty {
                Button { app.go(.album(AlbumRef(name: album, artist: t.artists.first ?? "", remoteId: nil))) } label: {
                    Label("Go to Album", systemImage: "square.stack")
                }
            }
            if let artist = t.artists.first, !artist.isEmpty {
                Button { app.go(.artist(artist)) } label: { Label("Go to Artist", systemImage: "music.mic") }
            }
        }
    }

    private func queueHeader(_ q: QueueState) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                if room.isGuest, let j = room.jam {
                    VStack(alignment: .leading, spacing: 1) {
                        HStack(spacing: 5) {
                            LiveDot(size: 6)
                            Text("\(j.hostName.uppercased())'S JAM")
                                .font(Theme.label(10))
                                .tracking(1.1)
                                .foregroundColor(Theme.red)
                        }
                        Text(q.name)
                            .font(.system(size: 17, weight: .bold))
                            .foregroundColor(Theme.text)
                            .lineLimit(1)
                    }
                } else {
                    queueSwitcher(q)
                }
                Spacer(minLength: 8)
            }
            HStack(spacing: 4) {
                Text(q.id > 0 ? "\(player.index + 1) of \(q.total) · kept on your account"
                              : "\(player.index + 1) of \(q.total) · on this iPhone only")
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundColor(Theme.muted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                Spacer(minLength: 4)
                toggle("shuffle", on: player.isShuffled, label: "Shuffle what comes next") { player.toggleShuffle() }
                toggle(q.repeatMode == .one ? "repeat.1" : "repeat", on: q.repeatMode != .off,
                       label: "Repeat \(q.repeatMode.rawValue)") { player.cycleRepeat() }
                toggle("infinity", on: player.autoplay,
                       label: "Autoplay: when the list runs out, a station from its last song plays on") {
                    Haptics.tap()
                    player.autoplay.toggle()
                }
                .disabled(room.isGuest)
                Menu { queueMenu(q) } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(Theme.soft)
                        .frame(width: 36, height: 36)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("The queue")
            }
        }
    }

    private func toggle(_ icon: String, on: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 15, weight: .semibold))
                .foregroundColor(on ? Theme.high : Theme.faint)
                .frame(width: 36, height: 36)
                .background(Circle().fill(on ? Color.white.opacity(0.12) : Color.clear).frame(width: 30, height: 30))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    @ViewBuilder
    private func queueMenu(_ q: QueueState) -> some View {
        Button {
            saveName = q.name
            naming = true
        } label: { Label("Save as Playlist", systemImage: "music.note.list") }
        .disabled(q.id <= 0)
        Button { player.clearUpNext(radioOnly: false) } label: {
            Label("Clear Up Next", systemImage: "text.badge.minus")
        }
        .disabled(!player.canClearUpNext)
        if q.hasRadio {
            Button { player.clearUpNext(radioOnly: true) } label: {
                Label("Clear Autoplay Songs", systemImage: "infinity")
            }
            .disabled(room.isGuest)
        }
        let others = store.queues.filter { $0.sharedFrom == nil }
        if !room.isGuest, others.count > 1 || (others.count == 1 && others[0].id != q.id) {
            Divider()
            Menu("Play Another Queue") {
                ForEach(others.prefix(16)) { other in
                    Button { player.switchTo(other.id) } label: {
                        let n = other.id == q.id ? q.total : other.total
                        if other.id == q.id {
                            Label("\(other.name) · \(n) songs", systemImage: "checkmark")
                        } else {
                            Text("\(other.name) · \(n) songs")
                        }
                    }
                }
            }
        }
    }

    private func queueSwitcher(_ q: QueueState) -> some View {
        Menu {
            ForEach(store.queues) { other in
                Button {
                    player.switchTo(other.id)
                } label: {
                    if other.id == q.id {
                        Label(other.name, systemImage: "checkmark")
                    } else {
                        Text(other.sharedFrom.map { "\(other.name) (\($0))" } ?? other.name)
                    }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(q.name)
                    .font(.system(size: 17, weight: .bold))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundColor(Theme.muted)
            }
        }
    }
}

private extension View {
    /// A section head or note inside the queue list: no background, no separator, not moved.
    func sectionRow() -> some View {
        self.listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 8))
            .moveDisabled(true)
    }
}
