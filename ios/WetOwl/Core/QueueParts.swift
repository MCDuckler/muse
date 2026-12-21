import Foundation

/// Where a row of a queue came from, as the desktop app (Lumen) sections its queue panel:
/// a Play Next, the list itself, or what a station / Autoplay put on the end.
enum QueueOrigin: Hashable {
    case next, list, radio

    init(house: String?) {
        switch house {
        case "next": self = .next
        case "radio", "station": self = .radio
        default: self = .list
        }
    }

    /// The house's word for it, for a queue written back whole.
    var house: String {
        switch self {
        case .next: return "next"
        case .list: return "user"
        case .radio: return "radio"
        }
    }
}

/// A row of the queue with its whole-queue index.
struct QueueRow: Identifiable {
    let index: Int
    let track: Track
    var id: Int { index }
}

/// One run of rows of the same origin after the song playing.
struct QueueSection: Identifiable {
    let origin: QueueOrigin
    let rows: [QueueRow]
    var id: Int { rows.first?.index ?? -1 }
}

extension QueueState {
    /// The rows before [index] this window holds (what has played), oldest first.
    func history(before index: Int) -> [QueueRow] {
        items.enumerated().compactMap { i, t in
            let abs = i + windowFrom
            return abs < index ? QueueRow(index: abs, track: t) : nil
        }
    }

    /// What comes after [index], cut where the origin changes (Lumen's sections).
    func sections(after index: Int) -> [QueueSection] {
        var out: [QueueSection] = []
        var run: [QueueRow] = []
        var origin: QueueOrigin?
        for (i, t) in items.enumerated() {
            let abs = i + windowFrom
            guard abs > index else { continue }
            let o = QueueOrigin(house: t.origin)
            if o != origin, let prev = origin, !run.isEmpty {
                out.append(QueueSection(origin: prev, rows: run))
                run = []
            }
            origin = o
            run.append(QueueRow(index: abs, track: t))
        }
        if let o = origin, !run.isEmpty { out.append(QueueSection(origin: o, rows: run)) }
        return out
    }

    var hasRadio: Bool { items.contains { QueueOrigin(house: $0.origin) == .radio } }

    /// The rows kept by a clear: everything up to the song playing, and with
    /// [radioOnly] also what after it was not put there by a station.
    func keptByClear(at index: Int, radioOnly: Bool) -> [Track] {
        items.enumerated().compactMap { i, t in
            let abs = i + windowFrom
            if abs <= index { return t }
            return radioOnly && QueueOrigin(house: t.origin) != .radio ? t : nil
        }
    }

    /// A row's name that survives a reorder (the house keeps item ids through one).
    static func key(_ t: Track) -> String { t.itemId.map { "i\($0)" } ?? "t\(t.id)" }

    /// The rows after [index] put back in the order [before] (keys) had them; rows
    /// added since go on the end in the order they are in now.
    func unshuffled(at index: Int, before: [String]) -> [Track] {
        let rank = Dictionary(before.enumerated().map { ($1, $0) }, uniquingKeysWith: { a, _ in a })
        let cut = max(0, min(index - windowFrom + 1, items.count))
        let head = Array(items[..<cut])
        let rest = items[cut...].enumerated().sorted { a, b in
            let ra = rank[QueueState.key(a.element)] ?? Int.max
            let rb = rank[QueueState.key(b.element)] ?? Int.max
            return ra != rb ? ra < rb : a.offset < b.offset
        }.map(\.element)
        return head + rest
    }

    /// The window as the house's PUT takes it, origins kept.
    static func body(_ rows: [Track]) -> [[String: Any]] {
        rows.map { ["track_id": $0.id, "origin": QueueOrigin(house: $0.origin).house] }
    }
}
