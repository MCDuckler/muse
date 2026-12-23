import AVFoundation
import XCTest
@testable import WetOwl

/// Songs as YouTube sends them (an m4a in pieces, its index at the front) through the
/// system's player.
@MainActor
final class TubeTests: XCTestCase {
    private func wait(_ seconds: Double, for ok: () -> Bool) async -> Bool {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if ok() { return true }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
        return ok()
    }

    /// Two of them in a queue: each stops where it really ends, and the next goes on.
    func testAFileInPiecesPlaysToItsEndAndTheNextFollows() async throws {
        let file = try XCTUnwrap(Bundle(for: TubeTests.self).url(forResource: "pieces", withExtension: "m4a"))
        let items = (0..<2).map { _ in AVPlayerItem(asset: AVURLAsset(url: file)) }
        for i in items { i.forwardPlaybackEndTime = CMTime(seconds: 4, preferredTimescale: 600) }
        let p = AVQueuePlayer(items: items)
        p.isMuted = true
        let ready = await wait(20) { items[0].status == .readyToPlay }
        XCTAssertTrue(ready, "\(String(describing: items[0].error))")
        print("TUBE pieces: the file is 4 s, the item says \(items[0].duration.seconds)")
        await p.seek(to: CMTime(seconds: 3, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        p.play()
        let started = await wait(10) { p.currentTime().seconds > 3.2 || p.currentItem === items[1] }
        try XCTSkipUnless(started, "no sound output on this machine")
        let moved = await wait(10) { p.currentItem === items[1] }
        XCTAssertTrue(moved, "the second one follows; at \(p.currentTime().seconds)")
    }

    /// The real thing, where this machine may ask YouTube (a data centre often may not).
    func testASongStraightFromYouTube() async throws {
        let tube = Tube()
        let a: Tube.Address
        do {
            a = try await tube.address("aqz-KE-bpKQ")
        } catch {
            print("TUBE live: \(error)")
            throw XCTSkip("YouTube would not say: \(error)")
        }
        let item = AVPlayerItem(asset: AVURLAsset(url: a.url, options: ["AVURLAssetHTTPHeaderFieldsKey": ["User-Agent": tube.client.userAgent]]))
        let p = AVPlayer(playerItem: item)
        p.isMuted = true
        let from = Date()
        p.play()
        let ok = await wait(20) { item.status != .unknown }
        print("TUBE live: status \(item.status.rawValue) after \(Date().timeIntervalSince(from)) s, item \(item.duration.seconds) s, YouTube \(a.seconds ?? -1) s, \(String(describing: item.error))")
        XCTAssertTrue(ok)
        XCTAssertEqual(item.status, .readyToPlay)
    }
}
