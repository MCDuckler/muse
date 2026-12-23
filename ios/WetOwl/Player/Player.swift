import AVFoundation
import Combine
import MediaPlayer
import UIKit

/// Elapsed time on its own, so only the views that show it redraw twice a second.
@MainActor
final class Clock: ObservableObject {
    @Published var elapsed: Double = 0
    @Published var duration: Double = 0
}

/// The phone's player.
///
/// The queue lives on the house (named queues, a cursor, rows anyone can add to); the
/// player plays it here. Everything the listener does happens at once on the phone
/// and is then sent to the house in order, one change at a time; the house's answer
/// is taken back without stopping what is playing.
///
/// AVQueuePlayer holds the song playing and the one after it, so the next one is
/// buffered and starts without a gap. Songs kept on the phone play from disk; songs the
/// house does not have yet play straight from YouTube (Tube), and through the house
/// where YouTube will not have it.
@MainActor
final class Player: ObservableObject {
    @Published private(set) var queue: QueueState?
    @Published private(set) var index: Int = 0
    @Published private(set) var current: Track?
    @Published private(set) var isPlaying = false
    @Published private(set) var isBuffering = false
    @Published private(set) var waitingFor: Track?
    @Published private(set) var sleepAt: Date?
    @Published private(set) var sleepAtEnd = false
    /// In somebody else's jam without sound: the room's song and clock on screen, the
    /// speaker out of it.
    @Published private(set) var silentRoom = false
    /// Whether the room is playing, for a phone following it without sound.
    @Published private(set) var roomPlaying = false
    /// Shuffle on (the desktop's toggle): the queue it was dealt for, and the order
    /// before, to put back when it goes off.
    @Published private(set) var shuffledFor: Int?
    private var unshuffledKeys: [String] = []
    /// Autoplay: a list run out goes on with a station from its last song (on unless
    /// switched off in Settings, as on the desktop).
    @Published var autoplay: Bool = UserDefaults.standard.object(forKey: Keys.autoplay) as? Bool ?? true {
        didSet { UserDefaults.standard.set(autoplay, forKey: Keys.autoplay) }
    }
    /// The station Autoplay started for a queue, topped up from then on.
    private var autoStation: [Int: Int] = [:]
    /// Autoplay asked (or told to hold off) for this queue already.
    private var autoplayed: Set<Int> = []
    let clock = Clock()
    /// The jam, when there is one; a guest's buttons reach the host through it.
    weak var room: Room?
    /// A phone call or another app has the sound.
    private(set) var interrupted = false

    private let api: API
    private let offline: Offline
    private let reach: Reachability
    private let outbox: Outbox
    private let av = AVQueuePlayer()

    private struct Slot {
        let index: Int
        let track: Track
        let local: Bool
        /// Playing straight from YouTube: which video, and how long it lasts.
        var video: String? = nil
        var seconds: Double? = nil
    }

    let tube = Tube()
    /// Which video each song still to be fetched comes from, and which were asked about.
    @Published private(set) var videos: [Int: String] = [:]
    private var askedVideos: Set<Int> = []
    /// Songs found elsewhere the house has given a number since, by the one they had.
    @Published private(set) var housed: [Int: Track] = [:]
    /// Songs that became this person's since they were listed.
    @Published private(set) var owned: Set<Int> = []
    /// A song put on whose address is being asked for: which asking.
    private var starting: Int?
    private var startings = 0

    private var slots: [ObjectIdentifier: Slot] = [:]
    private var itemWatch: [ObjectIdentifier: AnyCancellable] = [:]
    private var bag = Set<AnyCancellable>()
    private var timeObserver: Any?
    private var pendingSeek: (item: ObjectIdentifier, seconds: Double)?
    private var lastPlayCall = Date.distantPast
    private var wasPlayingBeforeInterruption = false
    private var failuresInRow = 0
    private var retried: Set<Int> = []

    // The listen being counted
    private var listenTrack: Int?
    private var listenItem: ObjectIdentifier?
    private var heard: Double = 0
    private var listenCompleted = false
    private var lastTickTime: Double?

    // The house
    private var ops: Task<Void, Never>?
    private var lastCursorSent: (index: Int, ms: Int, at: Date)?
    private var extendingAt: Int?
    private var recentredAt = Date.distantPast
    private var wantedWhenReady: (track: Track, during: Int?)?

    private var lastStateReport = Date.distantPast
    private var lastFollowSeek = Date.distantPast

    // Now playing on the lock screen
    private var artwork: MPMediaItemArtwork?
    private var artworkFor: Int?

    private(set) var demoMode = false

    init(api: API, offline: Offline, reach: Reachability, outbox: Outbox) {
        self.api = api
        self.offline = offline
        self.reach = reach
        self.outbox = outbox
        av.automaticallyWaitsToMinimizeStalling = true
        av.actionAtItemEnd = .advance
        configureSession()
        observe()
        RemoteControls.install(self)
        restore()
        // Addresses are good on the connection they were given to.
        reach.$path.dropFirst().removeDuplicates().receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                self?.tube.moved()
                self?.askedVideos.removeAll()
            }
            .store(in: &bag)
    }

    // MARK: State everybody reads

    var hasSomething: Bool { current != nil }

    /// What the play button shows: this phone's player, or the room it follows quietly.
    var looksPlaying: Bool { silentRoom ? roomPlaying : isPlaying }

    /// The engine's position as of now, not as of the last tick.
    var livePosition: Double {
        guard av.currentItem != nil, pendingSeek == nil else { return clock.elapsed }
        let t = av.currentTime().seconds
        return t.isFinite ? t : clock.elapsed
    }

    /// Following somebody else's jam: this phone's buttons are requests to the host.
    private var asGuest: Bool { room?.isGuest == true }

    func isCurrent(index i: Int) -> Bool { queue != nil && i == index }

    func isPlayable(_ t: Track) -> Bool {
        if offline.has(t.id) { return true }
        guard reach.online else { return false }
        return t.isReady || video(of: t) != nil
    }

    /// Whether a row can be pressed at all: as [isPlayable], and also what may turn out to
    /// be once asked about.
    func isOffered(_ t: Track) -> Bool {
        if isPlayable(t) { return true }
        return reach.online && !t.isFailed && t.away?.unavailable == nil
    }

    /// The video a song the house does not have yet can be played from.
    private func video(of t: Track) -> String? {
        guard !t.isReady, !tube.isQuiet, let v = videos[t.id] ?? t.away?.video, !tube.isHopeless(v) else { return nil }
        return v
    }

    /// A row as it is now: the house's record of it, once it has one.
    func settled(_ t: Track) -> Track { t.isOutside ? housed[t.id] ?? t : t }

    func isOn(_ t: Track) -> Bool { current != nil && current?.id == settled(t).id }

    func isMine(_ t: Track) -> Bool {
        let s = settled(t)
        return owned.contains(s.id) || (s.mine ?? !s.isOutside)
    }

    func becameMine(_ id: Int) { owned.insert(id) }

    // MARK: Session

    private func configureSession() {
        do {
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, policy: .longFormAudio)
        } catch {
            Log.shared.add("session category: \(error)")
        }
    }

    private func activateSession() {
        do {
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            Log.shared.add("session active: \(error)")
        }
    }

    // MARK: Watching AVFoundation

    private func observe() {
        timeObserver = av.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600),
                                                  queue: .main) { [weak self] t in
            let s = t.seconds
            Task { @MainActor [weak self] in self?.tick(s) }
        }

        av.publisher(for: \.currentItem)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] item in self?.currentItemChanged(item) }
            .store(in: &bag)

        av.publisher(for: \.timeControlStatus)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] s in self?.statusChanged(s) }
            .store(in: &bag)

        NotificationCenter.default.publisher(for: .AVPlayerItemDidPlayToEndTime)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] n in
                guard let item = n.object as? AVPlayerItem else { return }
                self?.itemEnded(item)
            }
            .store(in: &bag)

        NotificationCenter.default.publisher(for: .AVPlayerItemFailedToPlayToEndTime)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] n in
                guard let item = n.object as? AVPlayerItem else { return }
                let e = n.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error
                self?.itemFailed(item, e?.localizedDescription ?? "failed to play to the end")
            }
            .store(in: &bag)

        NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] n in self?.interruption(n) }
            .store(in: &bag)

        NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] n in self?.routeChanged(n) }
            .store(in: &bag)

        NotificationCenter.default.publisher(for: AVAudioSession.mediaServicesWereResetNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                guard let self = self else { return }
                Log.shared.add("media services reset")
                self.configureSession()
                RemoteControls.install(self)
                self.start(at: self.index, position: self.clock.elapsed, autoplay: false)
            }
            .store(in: &bag)
    }

    private func tick(_ seconds: Double) {
        guard seconds.isFinite, !demoMode, starting == nil else { return }
        if let item = av.currentItem {
            let d = slots[ObjectIdentifier(item)]?.seconds ?? item.duration.seconds
            if d.isFinite, d > 0, abs(d - clock.duration) > 0.5 {
                clock.duration = d
                updateNowPlaying()
            }
        }
        if pendingSeek == nil { clock.elapsed = seconds }

        // Time heard of this song: player time that moved forward by a tick's worth.
        if av.rate > 0, let last = lastTickTime {
            let delta = seconds - last
            if delta > 0, delta < 1.5 { heard += delta }
        }
        lastTickTime = seconds

        if isPlaying, let last = lastCursorSent, Date().timeIntervalSince(last.at) > 15 {
            syncCursor()
        }

        // The sleep timer: the last ten seconds fade out, then it stops.
        if let s = sleepAt {
            let left = s.timeIntervalSinceNow
            if left <= 0 {
                sleepAt = nil
                pauseHere()
                room?.soundStoppedHere()
                av.volume = 1
                Log.shared.add("sleep timer: stopped")
            } else if left < 10 {
                av.volume = Float(max(0, left / 10))
            }
        }
    }

    private func statusChanged(_ s: AVPlayer.TimeControlStatus) {
        isBuffering = s == .waitingToPlayAtSpecifiedRate
        if s == .playing {
            failuresInRow = 0
        }
        // Stopped by something other than us (a route went away, the system): believe it,
        // but not in the moment after we asked it to play.
        if s == .paused, isPlaying, av.rate == 0, Date().timeIntervalSince(lastPlayCall) > 1.5,
           av.currentItem?.status == .readyToPlay {
            Log.shared.add("paused from outside")
            isPlaying = false
            syncCursor(force: true)
            updateNowPlaying()
            room?.playerMoved()
        }
    }

    private func interruption(_ n: Notification) {
        guard let info = n.userInfo,
              let raw = info[AVAudioSessionInterruptionTypeKey] as? UInt,
              let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        switch type {
        case .began:
            Log.shared.add("interruption began")
            interrupted = true
            wasPlayingBeforeInterruption = isPlaying
            if isPlaying {
                isPlaying = false
                updateNowPlaying()
            }
        case .ended:
            let opts = AVAudioSession.InterruptionOptions(rawValue: info[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            Log.shared.add("interruption ended resume=\(opts.contains(.shouldResume))")
            interrupted = false
            if asGuest {
                // The room went on without this phone; back to where it is now.
                if opts.contains(.shouldResume) { room?.rejoin() }
            } else if opts.contains(.shouldResume) && wasPlayingBeforeInterruption {
                playHere()
            }
            wasPlayingBeforeInterruption = false
        @unknown default:
            break
        }
    }

    private func routeChanged(_ n: Notification) {
        guard let raw = n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
              let reason = AVAudioSession.RouteChangeReason(rawValue: raw) else { return }
        // Headphones out: the system pauses AVPlayer; say so. Every other change (a
        // Bluetooth route settling, AirPlay) is left alone.
        if reason == .oldDeviceUnavailable {
            Log.shared.add("route gone")
            if isPlaying {
                av.pause()
                isPlaying = false
                syncCursor(force: true)
                updateNowPlaying()
                room?.playerMoved()
                room?.soundStoppedHere()
            }
        }
    }

    // MARK: Items

    private func makeItem(_ i: Int) -> AVPlayerItem? {
        guard let t = queue?.track(at: i) else { return nil }
        let local = offline.fileURL(t.id)
        var slot = Slot(index: i, track: t, local: local != nil)
        var options: [String: Any] = [:]
        let url: URL
        if let u = local ?? api.streamURL(t) {
            url = u
        } else if let v = video(of: t), let a = tube.ready(v) {
            url = a.url
            slot.video = v
            slot.seconds = a.seconds ?? (t.durationMs == nil ? nil : t.seconds)
            options["AVURLAssetHTTPHeaderFieldsKey"] = ["User-Agent": tube.client.userAgent]
        } else {
            return nil
        }
        if local == nil, slot.video == nil, let token = api.token {
            // The same header the app sends everywhere; the key in the URL is the spare.
            options["AVURLAssetHTTPHeaderFieldsKey"] = ["Authorization": "Bearer \(token)"]
        }
        let item = AVPlayerItem(asset: AVURLAsset(url: url, options: options))
        item.preferredForwardBufferDuration = local == nil ? 30 : 0
        // Its header says twice its length: stopped where it really ends.
        if let s = slot.seconds, slot.video != nil {
            item.forwardPlaybackEndTime = CMTime(seconds: s, preferredTimescale: 600)
        }
        let key = ObjectIdentifier(item)
        slots[key] = slot
        itemWatch[key] = item.publisher(for: \.status)
            .receive(on: DispatchQueue.main)
            .sink { [weak self, weak item] s in
                guard let self = self, let item = item else { return }
                self.itemStatus(item, s)
            }
        applyGain(item, t.gainDb)
        return item
    }

    /// The house measured how loud the record is; louder ones are turned down to meet
    /// the rest. Never up: that would clip.
    private func applyGain(_ item: AVPlayerItem, _ gainDb: Double?) {
        guard let g = gainDb, g < -0.1 else { return }
        let volume = Float(pow(10, g / 20))
        Task {
            guard let tracks = try? await item.asset.loadTracks(withMediaType: .audio),
                  let track = tracks.first else { return }
            let p = AVMutableAudioMixInputParameters(track: track)
            p.setVolume(volume, at: .zero)
            let mix = AVMutableAudioMix()
            mix.inputParameters = [p]
            item.audioMix = mix
        }
    }

    private func forget(_ item: AVPlayerItem) {
        let k = ObjectIdentifier(item)
        slots[k] = nil
        itemWatch[k] = nil
    }

    private func forgetAllBut(_ keep: [AVPlayerItem]) {
        let live = Set(keep.map { ObjectIdentifier($0) })
        for k in Array(slots.keys) where !live.contains(k) {
            slots[k] = nil
            itemWatch[k] = nil
        }
    }

    private func itemStatus(_ item: AVPlayerItem, _ s: AVPlayerItem.Status) {
        switch s {
        case .readyToPlay:
            if let p = pendingSeek, p.item == ObjectIdentifier(item), item === av.currentItem {
                pendingSeek = nil
                av.seek(to: CMTime(seconds: p.seconds, preferredTimescale: 600),
                        toleranceBefore: .zero, toleranceAfter: .zero)
                clock.elapsed = p.seconds
                updateNowPlaying()
            }
            if item === av.currentItem, let slot = slots[ObjectIdentifier(item)] {
                retried.remove(slot.track.id)
            }
        case .failed:
            itemFailed(item, item.error?.localizedDescription ?? "could not open")
        default:
            break
        }
    }

    private func itemEnded(_ item: AVPlayerItem) {
        guard slots[ObjectIdentifier(item)] != nil else { return }
        if ObjectIdentifier(item) == listenItem { listenCompleted = true }
        if sleepAtEnd, item === av.currentItem {
            // Asleep at the end of this song: stopped there, the next one waiting.
            sleepAtEnd = false
            av.actionAtItemEnd = .advance
            isPlaying = false
            if let n = nextIndex(), n != index {
                start(at: n, autoplay: false)
            } else {
                finishListen()
                updateNowPlaying()
            }
            Log.shared.add("sleep timer: end of song")
            room?.soundStoppedHere()
            return
        }
        // The last song of the queue: AVQueuePlayer runs dry and the current item
        // becomes nil, which currentItemChanged takes as the end.
    }

    private func itemFailed(_ item: AVPlayerItem, _ why: String) {
        guard let slot = slots[ObjectIdentifier(item)] else { return }
        Log.shared.add("item \(slot.track.id) failed (local=\(slot.local)): \(why)")
        guard item === av.currentItem else {
            // The one waiting its turn: dropped now, made again when it is next.
            av.remove(item)
            forget(item)
            if let v = slot.video {
                tube.spoiled(v)
                prepareNext()
            }
            return
        }
        failuresInRow += 1
        if failuresInRow >= 5 {
            av.pause()
            isPlaying = false
            updateNowPlaying()
            AppModel.shared.say("Can't play anything right now", icon: "exclamationmark.triangle")
            AppModel.shared.sendReport(reason: "five failures in a row")
            return
        }
        if let v = slot.video {
            // Another address, same place; no good twice, and the house fetches it.
            tube.spoiled(v)
            if tube.isHopeless(v) {
                throughTheHouse(slot.track)
            } else {
                start(at: slot.index, position: clock.elapsed, autoplay: isPlaying)
            }
            return
        }
        // Streamed and failing for the first time: maybe the key aged out. Fresh key,
        // same place.
        if !slot.local && !retried.contains(slot.track.id) && reach.online {
            retried.insert(slot.track.id)
            let at = clock.elapsed
            let play = isPlaying
            Task {
                try? await api.refreshStreamKey()
                guard self.index == slot.index else { return }
                self.start(at: slot.index, position: at, autoplay: play)
            }
            return
        }
        start(at: slot.index + 1, autoplay: isPlaying)
    }

    private func currentItemChanged(_ item: AVPlayerItem?) {
        guard !demoMode else { return }
        // KVO arrives a moment late: after removeAllItems + insert, the nil from the
        // removal shows up while the new item is already current. Only the present counts.
        guard item === av.currentItem else { return }
        lastTickTime = nil
        guard let item = item else {
            // Ran off the end of the queue.
            if isPlaying, slots.isEmpty == false {
                // Or the next one's address was not here in time.
                if let n = nextIndex(), n != index, let t = queue?.track(at: n), video(of: t) != nil {
                    start(at: n, autoplay: true)
                    return
                }
                finishListen()
                isPlaying = false
                clock.elapsed = 0
                forgetAllBut([])
                Log.shared.add("end of queue")
                syncCursor(force: true)
                updateNowPlaying()
            }
            return
        }
        guard let slot = slots[ObjectIdentifier(item)] else { return }
        if ObjectIdentifier(item) != listenItem {
            finishListen()
            listenTrack = slot.track.id
            listenItem = ObjectIdentifier(item)
        }
        if slot.index != index || current?.id != slot.track.id {
            index = slot.index
            current = queue?.track(at: slot.index) ?? slot.track
            clock.elapsed = 0
            clock.duration = slot.track.seconds
            syncCursor(force: true)
            updateNowPlaying()
            room?.playerMoved()
        }
        forgetAllBut(av.items())
        prepareNext()
        keepUp()
    }

    // MARK: Choosing what plays

    /// The first row from [i] on (or back, with [direction] -1) that can play here.
    private func playableIndex(from i: Int, direction: Int) -> Int? {
        guard let q = queue, !q.items.isEmpty else { return nil }
        var j = i
        var wrapped = false
        for _ in 0..<(q.items.count + 1) {
            if j > q.lastIndex {
                // Around again, only when the whole queue is here to go round.
                guard q.repeatMode == .all, !q.isWindowed, !wrapped else { return nil }
                j = q.windowFrom
                wrapped = true
            }
            if j < q.windowFrom { return nil }
            if let t = q.track(at: j), isPlayable(t) { return j }
            j += direction
        }
        return nil
    }

    private func nextIndex() -> Int? {
        guard let q = queue else { return nil }
        if q.repeatMode == .one, let t = q.track(at: index), isPlayable(t) { return index }
        return playableIndex(from: index + 1, direction: 1)
    }

    /// Make sure the item after the current one is the right one.
    private func prepareNext() {
        let items = av.items()
        guard let cur = av.currentItem else { return }
        let want = nextIndex()
        if items.count > 1, let slot = slots[ObjectIdentifier(items[1])], let w = want,
           slot.index == w, slot.track.id == queue?.track(at: w)?.id {
            return
        }
        for it in items.dropFirst() {
            av.remove(it)
            forget(it)
        }
        guard let w = want else { return }
        guard let item = makeItem(w) else {
            lookUp(w)
            return
        }
        if av.canInsert(item, after: cur) {
            av.insert(item, after: cur)
        } else {
            forget(item)
        }
        // And where the one after that is, so a skip finds it at once.
        if let n = playableIndex(from: w + 1, direction: 1), let t = queue?.track(at: n), let v = video(of: t) {
            Task { _ = try? await tube.address(v) }
        }
    }

    // MARK: Straight from YouTube

    /// The next song's address asked for, then the song put in line.
    private func lookUp(_ i: Int) {
        guard let t = queue?.track(at: i), let v = video(of: t) else { return }
        Task {
            do {
                _ = try await self.tube.address(v)
            } catch NoAddress.net {
                return      // asked again when the song before it is over
            } catch {}
            // Known now, or known to be no use: another song is next then.
            if self.av.currentItem != nil, self.tube.ready(v) != nil || self.video(of: t) == nil { self.prepareNext() }
        }
    }

    /// Row [i] is on but its address is not known yet: asked for, then played, if it is
    /// still what is wanted.
    private func startAway(_ t: Track, _ v: String) {
        startings += 1
        let mine = startings
        starting = mine
        isBuffering = true
        Task {
            var got = false
            do {
                _ = try await self.tube.address(v)
                got = true
            } catch {
                Log.shared.add("no address for \(t.id): \(error)")
            }
            guard self.starting == mine, self.current?.id == t.id else { return }
            self.starting = nil
            self.isBuffering = false
            if got {
                self.start(at: self.index, position: self.clock.elapsed, autoplay: self.isPlaying)
            } else {
                self.throughTheHouse(t)
            }
        }
    }

    /// YouTube will not give this phone the song on now: the house fetches it. Waited
    /// for, unless the app is away, where silence would have it put to sleep.
    private func throughTheHouse(_ t: Track) {
        let was = isPlaying
        if was, UIApplication.shared.applicationState != .active,
           let n = playableIndex(from: index + 1, direction: 1), n != index {
            start(at: n, autoplay: true)
            return
        }
        finishListen()
        av.removeAllItems()
        forgetAllBut([])
        isPlaying = false
        updateNowPlaying()
        guard was else { return }
        AppModel.shared.say("Getting it through the house. It plays when it's here.", icon: "arrow.down")
        waitUntilReady(t)
    }

    /// Songs found elsewhere given the house's numbers, and asked where each one still to
    /// be fetched comes from. A song the house would not take is nil.
    func house(_ tracks: [Track]) async -> [Track?] {
        let new = tracks.compactMap { t in t.isOutside && housed[t.id] == nil ? t.away : nil }
        var why: String?
        if !new.isEmpty {
            do {
                let answers = try await api.lineUp(new)
                for (a, one) in zip(new, answers) {
                    if let t = one.track {
                        api.lendCover(t.id, a.cover)
                        if let v = a.video, !t.isReady { videos[t.id] = v }
                        var t = t
                        t.mine = t.mine ?? false
                        housed[a.number] = t
                    } else {
                        why = one.why
                    }
                }
            } catch {
                why = APIError.from(error).message
            }
        }
        let out = tracks.map { t in t.isOutside ? housed[t.id] : t }
        if out.contains(where: { $0 == nil }), let w = why {
            AppModel.shared.say(w, icon: "exclamationmark.triangle")
        }
        await learnVideos(out.compactMap { $0 })
        return out
    }

    private func unasked(_ t: Track) -> Bool {
        t.id > 0 && !t.isReady && !t.isFailed && videos[t.id] == nil && !askedVideos.contains(t.id) && !offline.has(t.id)
    }

    private func learnVideos(_ tracks: [Track]) async {
        let ids = Array(tracks.filter(unasked).map(\.id).prefix(100))
        guard !ids.isEmpty, reach.online, !demoMode else { return }
        askedVideos.formUnion(ids)
        do {
            videos.merge(try await api.videos(ids)) { _, new in new }
        } catch {
            // Not again at once: whoever asked would come straight back here.
            Task {
                try? await Task.sleep(nanoseconds: 30_000_000_000)
                self.askedVideos.subtract(ids)
            }
            Log.shared.add("videos: \(APIError.from(error).message)")
        }
    }

    /// The songs coming up that the house is still to fetch: where they come from.
    private func learnAhead() {
        guard let q = queue, !demoMode else { return }
        let ahead = Array(q.items.dropFirst(max(0, index - q.windowFrom)).prefix(60))
        guard ahead.contains(where: unasked) else { return }
        Task {
            await self.learnVideos(ahead)
            if self.av.currentItem != nil { self.prepareNext() }
        }
    }

    /// Whether these have to be asked about before they can be queued; if so they are,
    /// and [then] gets them.
    private func settle(_ tracks: [Track], first: Track?, _ then: @escaping ([Track?]) -> Void) -> Bool {
        guard reach.online, !demoMode,
              tracks.contains(where: { $0.isOutside }) || (first.map(unasked) ?? false) else { return false }
        // Its address meanwhile: both are here at about the same time.
        if let v = first.flatMap({ video(of: $0) }) { Task { _ = try? await self.tube.address(v) } }
        Task { then(await self.house(tracks)) }
        return true
    }

    /// Songs likely to be pressed next: their addresses asked for ahead.
    func expect(_ tracks: [Track]) {
        guard reach.online, !demoMode else { return }
        for v in tracks.map(settled).compactMap({ video(of: $0) }).prefix(2) {
            Task { _ = try? await self.tube.address(v) }
        }
    }

    /// Put row [i] on (or the first playable after it), at [position] seconds.
    private func start(at i: Int, position: Double = 0, autoplay: Bool, direction: Int = 1) {
        guard !demoMode else { return }
        finishListen()
        if starting != nil {
            starting = nil
            isBuffering = false
        }
        guard let q = queue else { return }
        guard let target = playableIndex(from: i, direction: direction) else {
            av.removeAllItems()
            forgetAllBut([])
            index = max(q.windowFrom, min(i, q.lastIndex))
            current = q.track(at: index)
            isPlaying = false
            clock.elapsed = 0
            updateNowPlaying()
            if !q.items.isEmpty {
                AppModel.shared.say(reach.online ? "Nothing further can play yet" : "Offline: nothing kept on the phone here",
                                    icon: "wifi.slash")
            }
            return
        }
        index = target
        current = q.track(at: target)
        clock.duration = current?.seconds ?? 0
        clock.elapsed = position
        av.removeAllItems()
        forgetAllBut([])
        pendingSeek = nil
        guard let item = makeItem(target) else {
            isPlaying = autoplay
            if autoplay { activateSession() }
            if let t = current, let v = video(of: t) { startAway(t, v) }
            syncCursor(force: true)
            updateNowPlaying()
            keepUp()
            return
        }
        av.insert(item, after: nil)
        listenTrack = current?.id
        listenItem = ObjectIdentifier(item)
        if position > 1 { pendingSeek = (ObjectIdentifier(item), position) }
        prepareNext()
        if autoplay {
            playHere()
        } else {
            isPlaying = false
        }
        syncCursor(force: true)
        updateNowPlaying()
        keepUp()
        room?.playerMoved()
    }

    // MARK: Transport

    // The buttons, wherever they are pressed (the screen, the lock screen, headphones,
    // another device). In somebody else's jam they ask the host's player instead.

    func play() {
        if asGuest { room?.ask("play"); return }
        playHere()
    }

    func pause() {
        if asGuest { room?.ask("pause"); return }
        pauseHere()
    }

    func toggle() {
        if asGuest {
            room?.ask(looksPlaying ? "pause" : "play")
            return
        }
        Haptics.tap()
        isPlaying ? pauseHere() : playHere()
    }

    func next() {
        if asGuest { room?.ask("next"); return }
        nextHere()
    }

    func previous() {
        if asGuest { room?.ask("previous"); return }
        previousHere()
    }

    func seek(to seconds: Double) {
        if asGuest {
            room?.ask("seek", positionMs: Int(max(0, seconds) * 1000))
            return
        }
        seekHere(seconds)
    }

    // This phone's own player, whatever a room says.

    func playHere() {
        guard queue != nil, !demoMode else { return }
        if starting != nil {
            isPlaying = true
            updateNowPlaying()
            return
        }
        if av.currentItem == nil {
            start(at: index, position: clock.elapsed, autoplay: true)
            return
        }
        activateSession()
        lastPlayCall = Date()
        av.play()
        isPlaying = true
        updateNowPlaying()
        reportState(force: true)
        room?.playerMoved()
    }

    func pauseHere() {
        av.pause()
        isPlaying = false
        syncCursor(force: true)
        updateNowPlaying()
        room?.playerMoved()
    }

    private func nextHere() {
        guard queue != nil else { return }
        if let n = playableIndex(from: index + 1, direction: 1) {
            start(at: n, autoplay: isPlaying)
        }
    }

    private func previousHere() {
        guard queue != nil else { return }
        if clock.elapsed > 3 {
            seekHere(0)
        } else if let p = playableIndex(from: index - 1, direction: -1) {
            start(at: p, autoplay: isPlaying, direction: -1)
        } else {
            seekHere(0)
        }
    }

    private func seekHere(_ seconds: Double) {
        let s = max(0, seconds)
        clock.elapsed = s
        guard let item = av.currentItem else {
            return
        }
        if item.status == .readyToPlay {
            av.seek(to: CMTime(seconds: s, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
                Task { @MainActor [weak self] in self?.updateNowPlaying() }
            }
        } else {
            pendingSeek = (ObjectIdentifier(item), s)
        }
        lastTickTime = nil
        syncCursor(force: true)
        room?.playerMoved()
    }

    /// A row of the queue tapped. A guest's goes next for everybody and is skipped to.
    func jump(to i: Int) {
        if asGuest {
            guard i != index, let t = queue?.track(at: i) else { return }
            Haptics.tap()
            let target = RoomClock.nextSlot(for: i, playing: index)
            if i != target { move(from: i, to: target) }
            enqueue { [weak self] in await self?.room?.send("next", trackId: t.id) }
            return
        }
        Haptics.tap()
        start(at: i, autoplay: true)
    }

    // MARK: Listens

    private func finishListen() {
        guard let t = listenTrack else { return }
        let ms = Int(heard * 1000)
        // Three seconds make it this person's (as on the desktop, and in the house's rule).
        if ms >= 3000 || listenCompleted {
            owned.insert(t)
            outbox.add(Outbox.Listen(trackId: t, ms: ms, completed: listenCompleted))
            let api = self.api
            let outbox = self.outbox
            Task { await outbox.flush(api) }
        }
        listenTrack = nil
        listenItem = nil
        heard = 0
        listenCompleted = false
    }

    // MARK: The house's queue

    /// Run house changes one at a time, in the order they were asked for.
    private func enqueue(_ op: @escaping @MainActor () async -> Void) {
        let previous = ops
        ops = Task { @MainActor in
            await previous?.value
            await op()
        }
    }

    private func syncCursor(force: Bool = false) {
        guard let q = queue, q.id > 0, !demoMode else { return }
        // A guest's place is the host's to keep: two players writing one cursor drag
        // each other back.
        if asGuest {
            reportState(force: force)
            return
        }
        let ms = Int(clock.elapsed * 1000)
        if !force, let l = lastCursorSent, l.index == index, abs(l.ms - ms) < 3000 { return }
        lastCursorSent = (index, ms, Date())
        var saved = q
        saved.cursorIndex = index
        saved.positionMs = ms
        remember(saved, quietly: true)
        let id = q.id
        let i = index
        Task { try? await api.setCursor(id, index: i, positionMs: ms) }
        reportState(force: force)
    }

    /// This device's state for the house's device list (what plays where).
    private func reportState(force: Bool = false) {
        guard !demoMode, current != nil else { return }
        if !force && Date().timeIntervalSince(lastStateReport) < 10 { return }
        lastStateReport = Date()
        let playing = isPlaying
        let tid = current?.id
        let qid = (queue?.id ?? 0) > 0 ? queue?.id : nil
        let ms = Int(clock.elapsed * 1000)
        let item = current?.itemId
        Task { try? await api.reportState(playing: playing, trackId: tid, queueId: qid, positionMs: ms, itemId: item) }
    }

    /// Take the house's queue as the truth without interrupting the song playing.
    private func adopt(_ fresh: QueueState) {
        guard let q = queue, fresh.id == q.id || q.id < 0 else {
            if queue == nil { queue = fresh; remember(fresh) }
            return
        }
        guard let cur = current else {
            queue = fresh
            index = fresh.cursorIndex
            current = fresh.track(at: index)
            remember(fresh)
            return
        }
        var at = index
        if fresh.track(at: at)?.id != cur.id {
            at = fresh.nearest(trackId: cur.id, around: index) ?? min(index, max(0, fresh.total - 1))
        }
        queue = fresh
        index = at
        current = fresh.track(at: at) ?? cur
        // The item playing now belongs to the new row number.
        if let item = av.currentItem, let slot = slots[ObjectIdentifier(item)], slot.track.id == cur.id {
            slots[ObjectIdentifier(item)] = Slot(index: at, track: slot.track, local: slot.local, video: slot.video, seconds: slot.seconds)
        }
        remember(fresh)
        AppModel.shared.store.noteQueues(fresh)
        prepareNext()
        learnAhead()
        updateNowPlaying()
    }

    /// The queue on disk for the next start: at most a window of it around the song
    /// playing, written off the main thread.
    private func remember(_ q: QueueState, quietly: Bool = false) {
        guard q.id > 0 else { return }
        // Following a jam is not choosing its queue: the next start is on this phone's own.
        if !asGuest { UserDefaults.standard.set(q.id, forKey: Keys.activeQueue) }
        var snap = q
        let keep = 600
        if snap.items.count > keep {
            let here = index - snap.windowFrom
            let lo = max(0, min(here - keep / 2, snap.items.count - keep))
            snap.items = Array(snap.items[lo..<(lo + keep)])
            snap.windowFrom += lo
        }
        let key = "queue-\(q.id)"
        DispatchQueue.global(qos: .utility).async {
            if let d = API.encode(snap) { DiskCache.write(key, d) }
        }
    }

    /// The queue as the phone last knew it, on screen at once and ready to play.
    func restore() {
        let id = UserDefaults.standard.integer(forKey: Keys.activeQueue)
        guard id > 0, let d = DiskCache.read("queue-\(id)"), let q: QueueState = try? API.decode(d) else { return }
        queue = q
        index = q.cursorIndex
        current = q.track(at: index)
        clock.elapsed = Double(q.positionMs) / 1000
        clock.duration = current?.seconds ?? 0
        updateNowPlaying()
    }

    /// Back from the background or a fresh start: what does the house say?
    func resync() {
        guard let q = queue, q.id > 0, !demoMode else { return }
        let id = q.id
        enqueue { [weak self] in
            guard let self = self, let fresh = try? await self.api.queue(id, around: self.index) else { return }
            guard self.queue?.id == id else { return }
            if !self.isPlaying && self.av.currentItem == nil {
                // Not playing here: follow the house, which may have moved on elsewhere.
                self.queue = fresh
                self.index = fresh.cursorIndex
                self.current = fresh.track(at: fresh.cursorIndex)
                self.clock.elapsed = Double(fresh.positionMs) / 1000
                self.clock.duration = self.current?.seconds ?? 0
                self.remember(fresh)
                self.updateNowPlaying()
            } else if fresh.rev != self.queue?.rev || fresh.total != self.queue?.total {
                self.adopt(fresh)
            }
            if self.asGuest { self.room?.rejoin() }
        }
    }

    /// Near the end of a station: more. Near the edge of a long queue's window: the
    /// next part.
    private func keepUp() {
        guard let q = queue, q.id > 0, !demoMode else { return }
        learnAhead()
        if let sid = q.station?.id ?? autoStation[q.id], q.total - 1 - index < 5, extendingAt != index {
            extendingAt = index
            let id = q.id
            enqueue { [weak self] in
                guard let self = self else { return }
                if let fresh = try? await self.api.extendStation(sid, queueId: id), self.queue?.id == id {
                    self.adopt(fresh)
                }
            }
        }
        if autoplay, !asGuest, !q.isStation, autoStation[q.id] == nil, !autoplayed.contains(q.id),
           q.repeatMode == .off, q.windowFrom + q.items.count >= q.total, q.total - 1 - index <= 2,
           let seed = q.items.last(where: { $0.id > 0 })?.id {
            autoplayed.insert(q.id)
            let id = q.id
            enqueue { [weak self] in
                guard let self = self else { return }
                do {
                    let p = try await self.api.startStation(kind: "track", trackId: seed)
                    guard let sid = p.station?.id, self.queue?.id == id else { return }
                    self.autoStation[id] = sid
                    if let fresh = try await self.api.extendStation(sid, queueId: id), self.queue?.id == id {
                        self.adopt(fresh)
                    }
                } catch {
                    Log.shared.add("autoplay: \(APIError.from(error).message)")
                }
            }
        }
        if q.isWindowed, Date().timeIntervalSince(recentredAt) > 5 {
            let nearStart = q.windowFrom > 0 && index - q.windowFrom < 60
            let nearEnd = q.windowFrom + q.items.count < q.total && q.lastIndex - index < 60
            if nearStart || nearEnd {
                recentredAt = Date()
                let id = q.id
                let at = index
                enqueue { [weak self] in
                    guard let self = self else { return }
                    if let fresh = try? await self.api.queue(id, around: at), self.queue?.id == id {
                        self.adopt(fresh)
                    }
                }
            }
        }
    }

    /// The queue to add to; made ("Now") when there is none.
    private func ensureQueue(named name: String, stationId: Int? = nil) async throws -> QueueState {
        let store = AppModel.shared.store
        if store.queues.isEmpty { await store.refreshQueues() }
        if let found = store.queues.first(where: { $0.name == name && $0.sharedFrom == nil }) {
            return found
        }
        do {
            let made = try await api.createQueue(name, stationId: stationId)
            await store.refreshQueues()
            return made
        } catch let e as APIError where e.status == 409 {
            await store.refreshQueues()
            if let found = store.queues.first(where: { $0.name == name }) { return found }
            throw e
        }
    }

    /// Play these songs, as the queue called [name] (a playlist's own queue), from
    /// [from]. Sound starts at once; the house is told after.
    func play(_ tracks: [Track], from: Int = 0, name: String, shuffle: Bool = false, stationId: Int? = nil) {
        guard !tracks.isEmpty else { return }
        let picked = max(0, min(from, tracks.count - 1))
        if settle(tracks, first: shuffle ? nil : tracks[picked], { [weak self] out in
            // (what the house would not take is left out; the one picked, and nothing plays)
            guard let self = self, shuffle || out[picked] != nil else { return }
            self.play(out.compactMap { $0 }, from: out[..<picked].compactMap { $0 }.count, name: name, shuffle: shuffle, stationId: stationId)
        }) { return }
        if asGuest {
            // In somebody's jam: what is started is for the room, one song at a time.
            let pick = shuffle ? tracks.filter { isPlayable($0) }.randomElement() ?? tracks[0]
                               : tracks[max(0, min(from, tracks.count - 1))]
            room?.putOn(pick)
            return
        }
        // A list played anew: Autoplay may start again, shuffle starts off.
        autoplayed.removeAll()
        autoStation.removeAll()
        shuffledFor = nil
        Haptics.tap()
        var list = tracks
        var at = max(0, min(from, tracks.count - 1))
        if shuffle {
            list.shuffle()
            at = 0
            if let firstOK = list.firstIndex(where: { isPlayable($0) }) { list.swapAt(0, firstOK) }
        }
        let known = AppModel.shared.store.queues.first(where: { $0.name == name && $0.sharedFrom == nil })
        let provisional = QueueState(id: known?.id ?? -1, name: name, items: list, cursorIndex: at)
        queue = provisional
        start(at: at, autoplay: true)
        let ids = list.map { $0.id }
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                var target = try await self.ensureQueue(named: name, stationId: stationId)
                var state: QueueState
                do {
                    state = try await self.api.replaceQueueUnconditionally(target.id, trackIds: ids, cursor: self.index)
                } catch let e as APIError where e.status == 404 {
                    await AppModel.shared.store.refreshQueues()
                    target = try await self.ensureQueue(named: name, stationId: stationId)
                    state = try await self.api.replaceQueueUnconditionally(target.id, trackIds: ids, cursor: self.index)
                }
                guard self.queue?.name == name else { return }
                self.adopt(state)
                self.syncCursor(force: true)
                // Songs not fetched yet: the whole queue ahead of everything else.
                if tracks.contains(where: { !$0.isReady }) {
                    try? await self.api.prioritise(state.id)
                }
                await AppModel.shared.store.refreshQueues()
            } catch {
                Log.shared.add("play list: \(error)")
                AppModel.shared.say("Playing here; the house didn't take the queue", icon: "exclamationmark.triangle")
            }
        }
    }

    /// One song, now, keeping the rest of the queue: in after the one playing.
    func playNow(_ t: Track) {
        if let why = t.away?.unavailable {
            AppModel.shared.say(why, icon: "exclamationmark.triangle")
            return
        }
        if settle([t], first: t, { [weak self] out in if let t = out[0] { self?.playNow(t) } }) { return }
        if asGuest {
            room?.putOn(t)
            return
        }
        guard isPlayable(t) else {
            AppModel.shared.say("Getting it. It plays when it's here.", icon: "arrow.down")
            add(t, next: true, quietly: true)
            waitUntilReady(t)
            return
        }
        guard let q = queue, q.id > 0 else {
            play([t], name: "Now")
            return
        }
        Haptics.tap()
        var local = q
        let at = min(index + 1, local.windowFrom + local.items.count)
        local.insert([t], at: at)
        queue = local
        start(at: at, autoplay: true)
        let id = q.id
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                try? await self.api.setCursor(id, index: at - 1, positionMs: 0)
                var state = try await self.api.addToQueue(id, trackIds: [t.id], next: true)
                // "Next" goes after other songs put on next; this one plays now, so up it comes.
                if let landed = state.nearest(trackId: t.id, around: at), landed != at {
                    state = try await self.api.moveInQueue(id, from: landed, to: at)
                }
                guard self.queue?.id == id else { return }
                self.adopt(state)
                self.syncCursor(force: true)
            } catch {
                Log.shared.add("play now: \(error)")
            }
        }
    }

    /// Play next / add to the end.
    /// Several songs (a playlist, an album, a picked few) put next or on the end, in
    /// their order. Nothing playing: they play as their own list.
    func addAll(_ tracks: [Track], next: Bool, name: String = "Now") {
        if settle(tracks, first: nil, { [weak self] out in self?.addAll(out.compactMap { $0 }, next: next, name: name) }) { return }
        let list = tracks.filter { $0.id > 0 }
        guard !list.isEmpty else { return }
        if list.count == 1 { add(list[0], next: next); return }
        guard let q = queue, q.id > 0 else {
            play(list, name: name)
            return
        }
        Haptics.tap()
        var local = q
        local.insert(list, at: next ? index + 1 : local.windowFrom + local.items.count)
        if !local.isWindowed || next { queue = local; prepareNext() }
        AppModel.shared.say(next ? "\(list.count) songs play next" : "\(list.count) songs added to the queue",
                            icon: next ? "text.insert" : "text.append")
        let id = q.id
        let i = index
        let ms = Int(clock.elapsed * 1000)
        let guest = asGuest
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                if next && !guest { try? await self.api.setCursor(id, index: i, positionMs: ms) }
                let state = try await self.api.addToQueue(id, trackIds: list.map(\.id), next: next)
                guard self.queue?.id == id else { return }
                self.adopt(state)
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    func add(_ t: Track, next: Bool, quietly: Bool = false) {
        if settle([t], first: t, { [weak self] out in if let t = out[0] { self?.add(t, next: next, quietly: quietly) } }) { return }
        guard let q = queue, q.id > 0 else {
            if isPlayable(t) { play([t], name: "Now") } else if !quietly { AppModel.shared.say("Getting it…", icon: "arrow.down") }
            return
        }
        Haptics.tap()
        var local = q
        local.insert([t], at: next ? index + 1 : local.windowFrom + local.items.count)
        if !local.isWindowed || next { queue = local; prepareNext() }
        if !quietly { AppModel.shared.say(next ? "Plays next" : "Added to the queue", icon: next ? "text.insert" : "text.append") }
        let id = q.id
        let i = index
        let ms = Int(clock.elapsed * 1000)
        let guest = asGuest
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                if next && !guest { try? await self.api.setCursor(id, index: i, positionMs: ms) }
                let state = try await self.api.addToQueue(id, trackIds: [t.id], next: next)
                guard self.queue?.id == id else { return }
                self.adopt(state)
            } catch {
                Log.shared.add("add: \(error)")
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    /// A song the house is still fetching: put it on when it arrives, unless the
    /// listener has moved on to something else by then.
    private func waitUntilReady(_ t: Track) {
        wantedWhenReady = (t, current?.id)
        waitingFor = t
        Task {
            for _ in 0..<60 {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                guard let w = self.wantedWhenReady, w.track.id == t.id else { return }
                guard let fresh = try? await self.api.track(t.id) else { continue }
                if fresh.isFailed {
                    self.wantedWhenReady = nil
                    self.waitingFor = nil
                    AppModel.shared.say("Couldn't get \(fresh.name)", icon: "exclamationmark.triangle")
                    return
                }
                if fresh.isReady {
                    self.wantedArrived(fresh)
                    return
                }
            }
            self.wantedWhenReady = nil
            self.waitingFor = nil
        }
    }

    private func wantedArrived(_ fresh: Track) {
        guard let w = wantedWhenReady, w.track.id == fresh.id else { return }
        wantedWhenReady = nil
        waitingFor = nil
        guard current?.id == w.during else { return }
        playNowFetched(fresh)
    }

    /// It was put on next while it was fetched; now it is here, it plays.
    private func playNowFetched(_ t: Track) {
        guard let q = queue else {
            playNow(t)
            return
        }
        if let i = q.nearest(trackId: t.id, around: index + 1) {
            var local = q
            let slot = i - local.windowFrom
            if local.items.indices.contains(slot) { local.items[slot] = mergeRow(local.items[slot], t) }
            queue = local
            start(at: i, autoplay: true)
        } else {
            playNow(t)
        }
    }

    private func mergeRow(_ row: Track, _ fresh: Track) -> Track {
        var r = fresh
        r.itemId = row.itemId
        r.pos = row.pos
        r.origin = row.origin
        return r
    }

    func remove(at i: Int) {
        guard var q = queue, q.id > 0 else { return }
        // Playing for everybody: skipped first, by whoever is keeping time.
        if asGuest && i == index { return }
        if i == index {
            if let n = playableIndex(from: i + 1, direction: 1) {
                start(at: n, autoplay: isPlaying)
            }
        }
        let playingIndex = index
        q.remove(at: i)
        queue = q
        if i < playingIndex { index -= 1 }
        if let item = av.currentItem, let slot = slots[ObjectIdentifier(item)] {
            slots[ObjectIdentifier(item)] = Slot(index: index, track: slot.track, local: slot.local, video: slot.video, seconds: slot.seconds)
        }
        prepareNext()
        let id = q.id
        enqueue { [weak self] in
            guard let self = self else { return }
            if let state = try? await self.api.removeFromQueue(id, at: i), self.queue?.id == id {
                self.adopt(state)
            }
        }
    }

    /// A drag in the queue: [from] to [to], `to` counted with the row lifted out.
    func move(from: Int, to: Int) {
        guard var q = queue, q.id > 0, from != to else { return }
        let playing = current?.id
        q.move(from: from, to: to)
        queue = q
        if from == index {
            index = to
        } else if from < index && to >= index {
            index -= 1
        } else if from > index && to <= index {
            index += 1
        }
        if let item = av.currentItem, let slot = slots[ObjectIdentifier(item)], slot.track.id == playing {
            slots[ObjectIdentifier(item)] = Slot(index: index, track: slot.track, local: slot.local, video: slot.video, seconds: slot.seconds)
        }
        prepareNext()
        let id = q.id
        enqueue { [weak self] in
            guard let self = self else { return }
            if let state = try? await self.api.moveInQueue(id, from: from, to: to), self.queue?.id == id {
                self.adopt(state)
            }
        }
    }

    /// Shuffle on or off, as the desktop's toggle: on deals what is coming (the house
    /// rearranges the rows); off puts it back in the order it had before.
    var isShuffled: Bool { shuffledFor != nil && shuffledFor == queue?.id }

    func toggleShuffle() {
        guard let q = queue, q.id > 0 else { return }
        Haptics.tap()
        let id = q.id
        let i = index
        let ms = Int(clock.elapsed * 1000)
        let guest = asGuest
        if isShuffled {
            shuffledFor = nil
            let rows = q.unshuffled(at: i, before: unshuffledKeys)
            unshuffledKeys = []
            // Only a whole queue can be written back; a long one stays as dealt.
            guard !q.isWindowed, !guest else { return }
            var local = q
            local.items = rows
            queue = local
            prepareNext()
            enqueue { [weak self] in
                guard let self = self else { return }
                if let state = try? await self.api.replaceQueueRows(id, rows: rows, cursor: i), self.queue?.id == id {
                    self.adopt(state)
                }
            }
            return
        }
        shuffledFor = id
        unshuffledKeys = q.items.map(QueueState.key)
        enqueue { [weak self] in
            guard let self = self else { return }
            if !guest { try? await self.api.setCursor(id, index: i, positionMs: ms) }
            if let state = try? await self.api.shuffleQueue(id), self.queue?.id == id {
                self.adopt(state)
            }
        }
    }

    /// The old one-shot shuffle, kept for the Now Playing menu: the same toggle.
    func shuffleUpcoming() { toggleShuffle() }

    /// Clear Up Next: everything after the song playing taken off; with [radioOnly],
    /// only what a station or Autoplay put there. Autoplay holds off for this queue
    /// afterwards, as on the desktop.
    func clearUpNext(radioOnly: Bool) {
        guard let q = queue, q.id > 0, !asGuest else { return }
        Haptics.tap()
        let id = q.id
        let i = index
        autoplayed.insert(id)
        if radioOnly { autoStation[id] = nil }
        shuffledFor = nil
        if q.isWindowed {
            // Only part of it here: the house takes out the station's rows itself.
            guard radioOnly else { return }
            enqueue { [weak self] in
                guard let self = self else { return }
                if let state = try? await self.api.clearQueue(id, origin: "radio"), self.queue?.id == id {
                    self.adopt(state)
                }
            }
            AppModel.shared.say("Autoplay's songs taken off", icon: "infinity")
            return
        }
        let rows = q.keptByClear(at: i, radioOnly: radioOnly)
        var local = q
        local.items = rows
        local.total = rows.count
        queue = local
        prepareNext()
        enqueue { [weak self] in
            guard let self = self else { return }
            if let state = try? await self.api.replaceQueueRows(id, rows: rows, cursor: i), self.queue?.id == id {
                self.adopt(state)
            }
        }
        AppModel.shared.say(radioOnly ? "Autoplay's songs taken off" : "Up Next cleared", icon: "text.badge.minus")
    }

    /// Can Clear Up Next run here (a long queue's slice can't be cut short)?
    var canClearUpNext: Bool {
        guard let q = queue, q.id > 0, !asGuest else { return false }
        return !q.isWindowed && q.total > index + 1
    }

    /// The row at [i] moved to play right after the song playing.
    func playNext(at i: Int) {
        guard i > index + 1 else { return }
        move(from: i, to: index + 1)
    }

    /// The queue kept as a playlist on the house.
    func saveQueueAsPlaylist(name: String) {
        guard let q = queue, q.id > 0 else { return }
        let id = q.id
        let n = name.trimmingCharacters(in: .whitespaces).isEmpty ? q.name : name
        Task {
            do {
                let p = try await api.saveQueueAsPlaylist(id, name: n)
                AppModel.shared.say("Saved as \(p.name)", icon: "music.note.list")
                await AppModel.shared.store.refreshPlaylists()
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    func cycleRepeat() {
        guard var q = queue else { return }
        Haptics.tap()
        q.repeatMode = q.repeatMode.next
        queue = q
        prepareNext()
        guard q.id > 0 else { return }
        let id = q.id
        let mode = q.repeatMode
        enqueue { [weak self] in
            guard let self = self else { return }
            _ = try? await self.api.setRepeat(id, mode)
        }
    }

    /// Switch to another of the listener's queues, where it was left.
    func switchTo(_ id: Int) {
        guard id != queue?.id, !asGuest else { return }
        Haptics.tap()
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                let q = try await self.api.queue(id)
                self.queue = q
                self.remember(q)
                self.start(at: q.cursorIndex, position: Double(q.positionMs) / 1000, autoplay: true)
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    // MARK: The house, other devices, the sleep timer

    /// Another device changed this queue.
    func houseChanged(queue id: Int, rev: Int?) {
        guard let q = queue, q.id == id, rev != q.rev else { return }
        resync()
    }

    /// A song the house was fetching has arrived: playable from now on, here too.
    func trackReady(_ id: Int) {
        for (n, t) in housed where t.id == id && !t.isReady {
            housed[n]?.streamUrl = "/tracks/\(id)/stream"
            housed[n]?.state = "ready"
        }
        if var q = queue {
            var changed = false
            for i in q.items.indices where q.items[i].id == id && q.items[i].streamUrl == nil {
                q.items[i].streamUrl = "/tracks/\(id)/stream"
                q.items[i].state = "ready"
                changed = true
            }
            if changed {
                queue = q
                if current?.id == id { current = q.track(at: index) }
                if av.currentItem != nil { prepareNext() }
            }
        }
        if wantedWhenReady?.track.id == id {
            Task {
                if let fresh = try? await api.track(id), fresh.isReady { self.wantedArrived(fresh) }
            }
        }
    }

    /// Another device took the music.
    func yieldToOther() {
        guard isPlaying else { return }
        pauseHere()
        AppModel.shared.say("Playing on another device now", icon: "hifispeaker.2")
    }

    /// Asked by another device.
    func perform(_ action: String, queueId: Int?, trackId: Int?, positionMs: Int) {
        switch action {
        case "play": play()
        case "pause", "stop": pause()
        case "next": next()
        case "previous": previous()
        case "seek": seek(to: Double(positionMs) / 1000)
        case "take":
            if let q = queueId, let t = trackId {
                takeOver(queueId: q, trackId: t, positionMs: positionMs)
            } else {
                play()
            }
        default: break
        }
    }

    /// Play this queue from this song and place: handed over from another device.
    func takeOver(queueId: Int, trackId: Int, positionMs: Int) {
        if asGuest, queueId != queue?.id {
            AppModel.shared.say("Leave the jam first", icon: "person.2")
            return
        }
        Haptics.done()
        enqueue { [weak self] in
            guard let self = self else { return }
            do {
                let q = try await self.api.queue(queueId)
                self.queue = q
                self.remember(q)
                let at = q.nearest(trackId: trackId, around: q.cursorIndex) ?? q.cursorIndex
                self.start(at: at, position: Double(positionMs) / 1000, autoplay: true)
                await AppModel.shared.store.refreshQueues()
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    /// A station written from a song, an act or a record, put on at once.
    func startStation(kind: String, trackId: Int? = nil, artist: String? = nil, album: String? = nil) {
        Haptics.tap()
        AppModel.shared.say("Writing a station…", icon: "dot.radiowaves.left.and.right")
        Task {
            do {
                let p = try await api.startStation(kind: kind, trackId: trackId, artist: artist, album: album)
                let items = p.tracks ?? []
                await self.learnVideos(items)
                guard items.contains(where: { self.isPlayable($0) }) else {
                    AppModel.shared.say("The station is being fetched; try it in a moment", icon: "arrow.down")
                    return
                }
                self.play(items, name: p.name, stationId: p.station?.id)
                await AppModel.shared.store.refreshPlaylists()
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    /// Never offered again; skipped now if it is on.
    func notForMe(_ t: Track) {
        Haptics.tap()
        if current?.id == t.id { next() }
        Task {
            do {
                try await api.dislike(t.id)
                AppModel.shared.say("Won't be offered again", icon: "hand.thumbsdown")
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    func sleep(minutes: Int) {
        Haptics.tap()
        cancelSleep(quietly: true)
        sleepAt = Date().addingTimeInterval(Double(minutes) * 60)
        AppModel.shared.say("Stops in \(minutes) min", icon: "moon.fill")
    }

    func sleepAtEndOfSong() {
        Haptics.tap()
        cancelSleep(quietly: true)
        sleepAtEnd = true
        av.actionAtItemEnd = .pause
        AppModel.shared.say("Stops at the end of this song", icon: "moon.fill")
    }

    func cancelSleep(quietly: Bool = false) {
        sleepAt = nil
        sleepAtEnd = false
        av.actionAtItemEnd = .advance
        av.volume = 1
        if !quietly { AppModel.shared.say("Sleep timer off", icon: "moon") }
    }

    /// Everything off: signed out.
    func reset() {
        autoplayed.removeAll()
        autoStation.removeAll()
        shuffledFor = nil
        starting = nil
        videos = [:]
        askedVideos = []
        housed = [:]
        owned = []
        av.pause()
        av.removeAllItems()
        forgetAllBut([])
        queue = nil
        current = nil
        index = 0
        isPlaying = false
        silentRoom = false
        roomPlaying = false
        clock.elapsed = 0
        clock.duration = 0
        UserDefaults.standard.removeObject(forKey: Keys.activeQueue)
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    }

    func willResignActive() {
        syncCursor(force: true)
    }

    // MARK: Jams

    enum Following { case same, moved, missing, cantPlay }

    /// The host carrying out what somebody in the room asked for.
    func obey(_ action: String, positionMs: Int, trackId: Int?) {
        switch action {
        case "play": if !isPlaying { playHere() }
        case "pause": if isPlaying { pauseHere() }
        case "previous": previousHere()
        case "seek": seekHere(Double(positionMs) / 1000)
        case "next":
            guard let t = trackId, let q = queue, q.id > 0 else {
                nextHere()
                return
            }
            // A guest picked a song and put it next: the queue first, so it is here.
            let id = q.id
            enqueue { [weak self] in
                guard let self = self else { return }
                if let fresh = try? await self.api.queue(id, around: self.index), self.queue?.id == id {
                    self.adopt(fresh)
                }
                if let row = self.queue?.nearest(trackId: t, around: self.index + 1), row > self.index,
                   let picked = self.queue?.track(at: row), self.isPlayable(picked) {
                    self.start(at: row, autoplay: true)
                } else {
                    self.nextHere()
                }
            }
        default:
            break
        }
    }

    /// Be where the room is: its song, at [at] seconds, playing or not. With [sound]
    /// off, the song and the clock on screen only.
    func followRoom(trackId: Int, itemId: Int?, at: Double, playing: Bool, sound: Bool) -> Following {
        guard !demoMode, let q = queue else { return .same }
        roomPlaying = playing
        let byRow = itemId.flatMap { q.index(ofItem: $0) }
        guard let row = byRow ?? q.nearest(trackId: trackId, around: index) else { return .missing }
        let here = q.track(at: row)
        let playable = here.map { isPlayable($0) } ?? false
        if !sound || !playable {
            if av.currentItem != nil || isPlaying { silenceForRoom() }
            silentRoom = true
            if index != row || current?.id != trackId {
                index = row
                current = here
                clock.duration = here?.seconds ?? 0
                updateNowPlaying()
            }
            clock.elapsed = at
            return sound && !playable ? .cantPlay : .same
        }
        silentRoom = false
        let onAnother = index != row || current?.id != trackId || av.currentItem == nil
        if onAnother {
            // Ran into the next song a moment before the host: wait for it.
            if playing, av.currentItem != nil, row == index - 1,
               RoomClock.justAhead(hostOn: here?.seconds ?? 0, hostAt: at, hereAt: livePosition) {
                return .same
            }
            start(at: row, position: at, autoplay: playing)
            return .moved
        }
        if !playing {
            if isPlaying {
                av.pause()
                isPlaying = false
                updateNowPlaying()
            }
            if abs(livePosition - at) > 0.4 { seekHere(at) }
            return .same
        }
        var result = Following.same
        if abs(livePosition - at) > 1.5, Date().timeIntervalSince(lastFollowSeek) > 6 {
            lastFollowSeek = Date()
            seekHere(at)
            result = .moved
        }
        if !isPlaying {
            activateSession()
            lastPlayCall = Date()
            av.play()
            isPlaying = true
            updateNowPlaying()
        }
        return result
    }

    /// The room's queue, on this phone, nothing playing yet.
    func enterRoom(_ q: QueueState) {
        guard !demoMode else { return }
        starting = nil
        finishListen()
        av.pause()
        av.removeAllItems()
        forgetAllBut([])
        pendingSeek = nil
        isPlaying = false
        queue = q
        index = q.cursorIndex
        current = q.track(at: index)
        clock.duration = current?.seconds ?? 0
        clock.elapsed = Double(q.positionMs) / 1000
        silentRoom = true
        remember(q)
        updateNowPlaying()
    }

    /// Following without sound from here on.
    func silenceForRoom() {
        starting = nil
        finishListen()
        av.pause()
        av.removeAllItems()
        forgetAllBut([])
        pendingSeek = nil
        isPlaying = false
        silentRoom = true
        updateNowPlaying()
    }

    /// Out of the room: this phone's own queue back, where it was left, not playing.
    func leaveRoom() {
        starting = nil
        finishListen()
        av.pause()
        av.removeAllItems()
        forgetAllBut([])
        pendingSeek = nil
        isPlaying = false
        silentRoom = false
        roomPlaying = false
        queue = nil
        current = nil
        index = 0
        clock.elapsed = 0
        clock.duration = 0
        restore()
        updateNowPlaying()
        Task {
            // Once the room has let go (asGuest is false by then).
            try? await Task.sleep(nanoseconds: 100_000_000)
            self.resync()
        }
    }

    func showRoomTime(_ s: Double) {
        guard silentRoom else { return }
        clock.elapsed = s
    }

    func setRoomPlaying(_ on: Bool) {
        roomPlaying = on
    }

    // MARK: Lock screen

    func updateNowPlaying() {
        guard let t = current else {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            return
        }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: t.name,
            MPMediaItemPropertyArtist: t.artistLine,
            MPMediaItemPropertyPlaybackDuration: clock.duration > 0 ? clock.duration : t.seconds,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: clock.elapsed,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1.0 : 0.0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
        ]
        if let a = t.album { info[MPMediaItemPropertyAlbumTitle] = a }
        if let q = queue {
            info[MPNowPlayingInfoPropertyPlaybackQueueIndex] = index
            info[MPNowPlayingInfoPropertyPlaybackQueueCount] = q.total
        }
        if artworkFor == t.id, let art = artwork {
            info[MPMediaItemPropertyArtwork] = art
        } else if let url = api.coverURL(t, small: false) {
            let id = t.id
            Task {
                guard let img = await ImagePipeline.shared.image(url, pixels: 600) else { return }
                guard self.current?.id == id else { return }
                self.artwork = MPMediaItemArtwork(boundsSize: img.size) { _ in img }
                self.artworkFor = id
                self.updateNowPlaying()
            }
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    // MARK: Screenshots

    /// Demo mode: a queue shown as if playing, no sound.
    func showcase(_ q: QueueState, index i: Int, elapsed: Double, playing: Bool) {
        demoMode = true
        queue = q
        index = i
        current = q.track(at: i)
        clock.duration = current?.seconds ?? 0
        clock.elapsed = elapsed
        isPlaying = playing
    }
}

extension API {
    /// Replace without the rev check: "play this list now" means exactly this list.
    func replaceQueueUnconditionally(_ id: Int, trackIds: [Int], cursor: Int) async throws -> QueueState {
        try await send("PUT", "/queues/\(id)", json: ["items": trackIds, "cursor_index": cursor])
    }
}

/// The lock screen's, headphones' and Control Centre's buttons.
enum RemoteControls {
    @MainActor
    static func install(_ player: Player) {
        let c = MPRemoteCommandCenter.shared()
        for cmd in [c.playCommand, c.pauseCommand, c.togglePlayPauseCommand, c.nextTrackCommand,
                    c.previousTrackCommand, c.changePlaybackPositionCommand] {
            cmd.removeTarget(nil)
            cmd.isEnabled = true
        }
        c.playCommand.addTarget { [weak player] _ in
            Task { @MainActor [weak player] in player?.play() }
            return .success
        }
        c.pauseCommand.addTarget { [weak player] _ in
            Task { @MainActor [weak player] in player?.pause() }
            return .success
        }
        c.togglePlayPauseCommand.addTarget { [weak player] _ in
            Task { @MainActor [weak player] in player?.toggle() }
            return .success
        }
        c.nextTrackCommand.addTarget { [weak player] _ in
            Task { @MainActor [weak player] in player?.next() }
            return .success
        }
        c.previousTrackCommand.addTarget { [weak player] _ in
            Task { @MainActor [weak player] in player?.previous() }
            return .success
        }
        c.changePlaybackPositionCommand.addTarget { [weak player] e in
            guard let e = e as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            let t = e.positionTime
            Task { @MainActor [weak player] in player?.seek(to: t) }
            return .success
        }
        for cmd in [c.skipForwardCommand, c.skipBackwardCommand, c.seekForwardCommand, c.seekBackwardCommand,
                    c.changeRepeatModeCommand, c.changeShuffleModeCommand, c.likeCommand, c.dislikeCommand,
                    c.bookmarkCommand, c.ratingCommand, c.changePlaybackRateCommand] {
            cmd.isEnabled = false
        }
    }
}
