import Foundation

/// Why a song's address could not be had from YouTube.
enum NoAddress: Error, Equatable {
    /// YouTube would not say (a bot check, a rate limit, an app it no longer knows).
    case refused(String)
    /// The song is not to be had: gone, private, not here, for signed-in adults only.
    case gone(String)
    /// It could not be reached.
    case net(String)
}

/// The app YouTube is asked as. What it takes changes now and then: the house can name
/// another (GET /search/tube), so that needs no new build.
struct TubeClient {
    var context: [String: Any]
    var number: String
    var userAgent: String

    static let builtIn: TubeClient = {
        let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15"
        return TubeClient(context: [
            "clientName": "VISIONOS", "clientVersion": "1.02", "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
            "userAgent": ua, "osName": "visionOS", "osVersion": "26.5.23O471", "hl": "en",
        ], number: "101", userAgent: ua)
    }()

    /// The house's word for it: `{"client": {"context": …, "number": …, "user_agent": …}}`.
    init?(house data: Data) {
        guard let o = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let c = o["client"] as? [String: Any], let ctx = c["context"] as? [String: Any],
              let n = c["number"] as? String, let ua = c["user_agent"] as? String else { return nil }
        self.init(context: ctx, number: n, userAgent: ua)
    }

    init(context: [String: Any], number: String, userAgent: String) {
        self.context = context
        self.number = number
        self.userAgent = userAgent
    }
}

/// Where a YouTube song's audio is, asked of YouTube by this phone on its own connection
/// and played from there while the house does not have the song. Nothing of the house (no
/// token, no name) goes to YouTube.
@MainActor
final class Tube {
    struct Address: Equatable {
        let url: URL
        /// What YouTube says it lasts. The file itself says twice that: it comes in
        /// pieces, and AVFoundation counts them on top of the header's length.
        let seconds: Double?
        let at: Date
    }

    enum Answer: Equatable {
        case at(URL, Double?)
        /// It wants a visitor's name with the question; the one it hands out, if it did.
        case nameVisitor(String?)
        case no(NoAddress)
    }

    private(set) var client = TubeClient.builtIn
    private var known: [String: Address] = [:]
    private var asking: [String: Task<Address, Error>] = [:]
    /// How often a video's address was no good. Twice, and it is left to the house.
    private var spoilt: [String: Int] = [:]
    private var visitor: (name: String, at: Date)?
    private var quietUntil = Date.distantPast

    private static let keep: TimeInterval = 3600
    private static let visitorFor: TimeInterval = 4 * 3600
    private static let quietFor: TimeInterval = 600

    private static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 10
        c.httpShouldSetCookies = false
        c.urlCache = nil
        return URLSession(configuration: c)
    }()

    /// Pushed back on, YouTube is left alone for a while.
    var isQuiet: Bool { Date() < quietUntil }

    func use(_ c: TubeClient) {
        client = c
        visitor = nil
        quietUntil = .distantPast
    }

    func isHopeless(_ video: String) -> Bool { (spoilt[video] ?? 0) >= 2 }

    /// The address, if it is known already.
    func ready(_ video: String) -> Address? {
        guard let a = known[video], Date().timeIntervalSince(a.at) < Tube.keep else { return nil }
        return a
    }

    /// An address that did not play: the next question is asked afresh.
    func spoiled(_ video: String) {
        known[video] = nil
        visitor = nil
        spoilt[video, default: 0] += 1
    }

    /// Another connection: addresses are only good on the one they were given to.
    func moved() {
        known.removeAll()
        visitor = nil
        quietUntil = .distantPast
        spoilt.removeAll()
    }

    func address(_ video: String) async throws -> Address {
        if let a = ready(video) { return a }
        guard Tube.isVideo(video) else { throw NoAddress.gone("not a YouTube video") }
        if let t = asking[video] { return try await t.value }
        if isQuiet { throw NoAddress.refused("it asked for quiet") }
        let t = Task { try await self.ask(video) }
        asking[video] = t
        defer { asking[video] = nil }
        do {
            let a = try await t.value
            known[video] = a
            return a
        } catch let e as NoAddress {
            Log.shared.add("tube \(video): \(e)")
            if case .gone = e { spoilt[video] = 2 }
            throw e
        }
    }

    private func ask(_ video: String) async throws -> Address {
        var name = visitor.flatMap { Date().timeIntervalSince($0.at) < Tube.visitorFor ? $0.name : nil }
        // Without a visitor's name it refuses, and its refusal hands one out; the same
        // when it no longer takes the one it gave.
        for _ in 0..<3 {
            switch try await Tube.answer(client, video, name) {
            case .at(let url, let seconds):
                if let n = name, visitor?.name != n { visitor = (n, Date()) }
                return Address(url: url, seconds: seconds, at: Date())
            case .no(let e):
                if e == .refused("too many askings") { quietUntil = Date().addingTimeInterval(Tube.quietFor) }
                throw e
            case .nameVisitor(let given):
                guard let g = given, g != name else {
                    visitor = nil
                    quietUntil = Date().addingTimeInterval(Tube.quietFor)
                    throw NoAddress.refused("it takes this phone for a bot")
                }
                name = g
            }
        }
        visitor = nil
        quietUntil = Date().addingTimeInterval(Tube.quietFor)
        throw NoAddress.refused("it takes this phone for a bot")
    }

    nonisolated private static func answer(_ c: TubeClient, _ video: String, _ visitor: String?) async throws -> Answer {
        var ctx = c.context
        if let v = visitor { ctx["visitorData"] = v }
        var r = URLRequest(url: URL(string: "https://www.youtube.com/youtubei/v1/player?prettyPrint=false")!)
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.setValue(c.userAgent, forHTTPHeaderField: "User-Agent")
        r.setValue("https://www.youtube.com", forHTTPHeaderField: "Origin")
        r.setValue(c.number, forHTTPHeaderField: "X-YouTube-Client-Name")
        r.setValue(c.context["clientVersion"] as? String ?? "", forHTTPHeaderField: "X-YouTube-Client-Version")
        if let v = visitor { r.setValue(v, forHTTPHeaderField: "X-Goog-Visitor-Id") }
        r.httpBody = try? JSONSerialization.data(withJSONObject: [
            "context": ["client": ctx], "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
        ] as [String: Any])
        let data: Data
        let status: Int
        do {
            let (d, res) = try await session.data(for: r)
            data = d
            status = (res as? HTTPURLResponse)?.statusCode ?? 0
        } catch {
            return .no(.net(APIError.from(error).message))
        }
        if status == 429 { return .no(.refused("too many askings")) }
        if status >= 400 { return .no(.refused("it answered \(status)")) }
        return judge(data)
    }

    // MARK: Reading what it says

    nonisolated static func isVideo(_ s: String) -> Bool {
        s.utf8.count == 11 && s.utf8.allSatisfy {
            (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || $0 == 95 || $0 == 45
        }
    }

    /// Only YouTube's own audio servers, only over TLS.
    nonisolated static func isTheirs(_ u: URL) -> Bool {
        u.scheme == "https" && u.user == nil && u.port == nil && (u.host ?? "").hasSuffix(".googlevideo.com")
    }

    nonisolated static func judge(_ data: Data) -> Answer {
        guard let v = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            return .no(.refused("an answer that is not one"))
        }
        let p = v["playabilityStatus"] as? [String: Any]
        let status = p?["status"] as? String ?? ""
        let reason = p?["reason"] as? String ?? ""
        let low = reason.lowercased()
        switch status {
        case "OK":
            guard let (url, seconds) = pick(v) else { return .no(.refused("no audio in its answer")) }
            return .at(url, seconds)
        case "LOGIN_REQUIRED" where low.contains("bot"):
            return .nameVisitor((v["responseContext"] as? [String: Any])?["visitorData"] as? String)
        case "LOGIN_REQUIRED", "AGE_VERIFICATION_REQUIRED", "AGE_CHECK_REQUIRED":
            return .no(.gone(low.contains("private") ? "The video is private" : "YouTube wants an age-verified account for this one"))
        case "UNPLAYABLE", "ERROR", "CONTENT_CHECK_REQUIRED", "LIVE_STREAM_OFFLINE":
            return .no(.gone(reason.isEmpty ? "YouTube does not have it" : reason))
        default:
            return .no(.refused(status.isEmpty ? "an answer without words" : "\(status) \(reason)"))
        }
    }

    /// AAC in an m4a: the song's own language before a dub, as it is before evened out,
    /// the usual 128 kbit/s one, else the best.
    nonisolated private static func pick(_ v: [String: Any]) -> (URL, Double?)? {
        let all = (v["streamingData"] as? [String: Any])?["adaptiveFormats"] as? [[String: Any]] ?? []
        func rank(_ f: [String: Any]) -> [Int] {
            let own = (f["audioTrack"] as? [String: Any])?["audioIsDefault"] as? Bool ?? true
            let evened = f["isDrc"] as? Bool ?? false
            let usual = (f["itag"] as? NSNumber)?.intValue == 140
            return [own ? 1 : 0, evened ? 0 : 1, usual ? 1 : 0, (f["bitrate"] as? NSNumber)?.intValue ?? 0]
        }
        var best: (rank: [Int], url: URL, seconds: Double?)?
        for f in all {
            guard let m = f["mimeType"] as? String, m.hasPrefix("audio/mp4"), m.contains("mp4a"),
                  let s = f["url"] as? String, let u = URL(string: s), isTheirs(u) else { continue }
            let r = rank(f)
            if let b = best, !b.rank.lexicographicallyPrecedes(r) { continue }
            let ms = (f["approxDurationMs"] as? String).flatMap(Double.init)
            best = (r, u, ms.map { $0 / 1000 })
        }
        return best.map { ($0.url, $0.seconds) }
    }
}
