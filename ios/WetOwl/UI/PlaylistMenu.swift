import PhotosUI
import SwiftUI

/// What a playlist's menu asked for that needs a dialog: a name, a yes, a picture.
@MainActor
final class PlaylistAsk: ObservableObject {
    @Published var renaming: Playlist?
    @Published var deleting: Playlist?
    @Published var covering: Playlist?
    /// To be kept on Spotify as well, what that takes first; or each its own again.
    @Published var keeping: Playlist?
    @Published var lettingGo: Playlist?
    var keepPlan: KeepPlan?
    /// A new folder; `.some(id)` files that playlist in it, `.some(nil)` none.
    @Published var newFolder: Int??
    @Published var renamingFolder: PlaylistFolder?
    @Published var deletingFolder: PlaylistFolder?
    @Published var text = ""
    @Published var picked: PhotosPickerItem?
    /// The playlist the picker was opened for (the picker clears `covering` as it
    /// closes, before the picked item arrives).
    var lastCovering: Playlist?
    /// A playlist deleted: the page showing it closes.
    var onDeleted: ((Int) -> Void)?
}

/// A playlist's menu, as the desktop's: play it, file it, order it, dress it.
struct PlaylistMenuItems: View {
    let playlist: Playlist
    @ObservedObject var ask: PlaylistAsk
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var offline: Offline

    private var own: Bool { !playlist.saved }

    var body: some View {
        Section {
            Button { go { player.play($0, name: playlist.shownName, stationId: playlist.station?.id) } } label: {
                Label("Play", systemImage: "play")
            }
            Button { go { player.play($0, name: playlist.shownName, shuffle: true, stationId: playlist.station?.id) } } label: {
                Label("Shuffle", systemImage: "shuffle")
            }
            Button { go { player.addAll($0, next: true, name: playlist.shownName) } } label: {
                Label("Play Next", systemImage: "text.insert")
            }
            Button { go { player.addAll($0, next: false, name: playlist.shownName) } } label: {
                Label("Add to Up Next", systemImage: "text.append")
            }
        }
        Section {
            if !playlist.isFavourites {
                Button { Task { await store.pin(playlist.id, !playlist.pinned) } } label: {
                    Label(playlist.pinned ? "Unpin" : "Pin", systemImage: playlist.pinned ? "pin.slash" : "pin")
                }
            }
            Button {
                if offline.isKept(playlist.id) { offline.unkeep(playlist.id) } else { offline.keep(playlist.id, name: playlist.shownName) }
            } label: {
                Label(offline.isKept(playlist.id) ? "Stop Keeping on iPhone" : "Keep on iPhone",
                      systemImage: offline.isKept(playlist.id) ? "minus.circle" : "arrow.down.circle")
            }
            Button { Task { await store.fetchMissing(playlist.id) } } label: {
                Label("Fetch Missing Songs", systemImage: "icloud.and.arrow.down")
            }
            if !playlist.isFavourites {
                Menu {
                    ForEach(store.folders) { f in
                        Button { Task { await store.place(playlist.id, in: f.id) } } label: {
                            if playlist.folderId == f.id { Label(f.name, systemImage: "checkmark") } else { Text(f.name) }
                        }
                    }
                    Divider()
                    Button("New Folder…") {
                        ask.text = ""
                        ask.newFolder = .some(playlist.id)
                    }
                    if playlist.folderId != nil {
                        Button("Out of the Folder") { Task { await store.place(playlist.id, in: nil) } }
                    }
                } label: { Label("Move to Folder", systemImage: "folder") }
            }
        }
        if own {
            Section {
                Menu {
                    ForEach(PlaylistSort.all, id: \.key) { s in
                        Button { Task { await store.sort(playlist.id, s.key) } } label: {
                            if (playlist.sort ?? "added_desc") == s.key { Label(s.label, systemImage: "checkmark") } else { Text(s.label) }
                        }
                    }
                } label: { Label("Sort By", systemImage: "arrow.up.arrow.down") }
                if !playlist.isStation {
                    Button { ask.covering = playlist } label: { Label("Choose a Cover Picture…", systemImage: "photo") }
                    if playlist.customCover {
                        Button { Task { await store.setCover(playlist.id, image: nil) } } label: {
                            Label("Use the Drawn Cover", systemImage: "paintbrush")
                        }
                    }
                }
                if !playlist.isFavourites {
                    // (a service's list has the service's name)
                    if let s = playlist.source {
                        if let u = s.url.flatMap(URL.init(string:)) {
                            Link(destination: u) { Label("Open on \(s.label)", systemImage: "arrow.up.forward.app") }
                        }
                        if s.bornHere {
                            Button { ask.lettingGo = playlist } label: { Label("Stop Keeping on \(s.label)…", systemImage: "minus.circle") }
                        }
                    } else if store.sendsThere && playlist.kind == "local" {
                        Button { plan() } label: { Label("Also Keep on Spotify…", systemImage: "link.badge.plus") }
                    }
                    if playlist.source == nil || playlist.changesThere {
                        Button {
                            ask.text = playlist.name
                            ask.renaming = playlist
                        } label: { Label("Rename…", systemImage: "pencil") }
                    }
                    Button(role: .destructive) { ask.deleting = playlist } label: {
                        Label(playlist.source == nil ? "Delete Playlist…" : "Remove from Here…", systemImage: "trash")
                    }
                }
            }
        }
    }

    /// What keeping it on Spotify takes, then the question.
    private func plan() {
        Task {
            do {
                ask.keepPlan = try await AppModel.shared.api.keepPlan(playlist.id)
                ask.keeping = playlist
            } catch {
                AppModel.shared.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }

    /// Its songs (the open copy, else read now), then [then].
    private func go(_ then: @escaping ([Track]) -> Void) {
        Task {
            var list = store.details[playlist.id]?.tracks
            if list == nil { list = try? await store.refreshPlaylist(playlist.id).tracks }
            if list == nil { list = await offline.savedList(playlist.id)?.tracks }
            guard let l = list, !l.isEmpty else {
                AppModel.shared.say("Nothing in it to play", icon: "music.note")
                return
            }
            then(l)
        }
    }
}

/// A folder's menu.
struct FolderMenuItems: View {
    let folder: PlaylistFolder
    @ObservedObject var ask: PlaylistAsk

    var body: some View {
        Button {
            ask.text = folder.name
            ask.renamingFolder = folder
        } label: { Label("Rename Folder…", systemImage: "pencil") }
        Button(role: .destructive) { ask.deletingFolder = folder } label: {
            Label("Delete Folder…", systemImage: "trash")
        }
    }
}

/// The dialogs the menus above open, hung on the page that shows them.
struct PlaylistAskDialogs: ViewModifier {
    @ObservedObject var ask: PlaylistAsk
    @EnvironmentObject private var store: Store
    @EnvironmentObject private var offline: Offline

    private func binding<T>(_ kp: ReferenceWritableKeyPath<PlaylistAsk, T?>) -> Binding<Bool> {
        Binding(get: { ask[keyPath: kp] != nil }, set: { if !$0 { ask[keyPath: kp] = nil } })
    }

    private var deleteQuestion: String {
        let name = ask.deleting?.shownName ?? ""
        if let s = ask.deleting?.source { return "Remove \(name)? It stays on \(s.label), and its songs stay in your library." }
        return "Delete \(name)? The songs stay in your library."
    }

    private func delete(there: Bool) {
        guard let p = ask.deleting else { return }
        Task {
            if await store.delete(p.id, there: there) {
                offline.unkeep(p.id)
                ask.onDeleted?(p.id)
            }
        }
    }

    func body(content: Content) -> some View {
        content
            .alert("Rename", isPresented: binding(\.renaming)) {
                TextField("Name", text: $ask.text)
                Button("Save") {
                    let n = ask.text.trimmingCharacters(in: .whitespaces)
                    guard let p = ask.renaming, !n.isEmpty else { return }
                    Task { await store.rename(p.id, to: n) }
                }
                Button("Cancel", role: .cancel) {}
            }
            .confirmationDialog(deleteQuestion,
                                isPresented: binding(\.deleting), titleVisibility: .visible) {
                Button(ask.deleting?.source == nil ? "Delete" : "Remove", role: .destructive) { delete(there: false) }
                if ask.deleting?.changesThere == true {
                    Button("Delete on Spotify Too", role: .destructive) { delete(there: true) }
                }
            }
            .alert("Keep on Spotify Too?", isPresented: binding(\.keeping)) {
                Button("Keep There Too") {
                    guard let p = ask.keeping else { return }
                    Task { await store.keepThere(p.id, true) }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(ask.keepPlan?.words ?? "")
            }
            .confirmationDialog("Stop keeping \(ask.lettingGo?.shownName ?? "") on Spotify? Both stay as they are now, and a change to one is no longer made to the other.",
                                isPresented: binding(\.lettingGo), titleVisibility: .visible) {
                Button("Stop") {
                    guard let p = ask.lettingGo else { return }
                    Task { await store.keepThere(p.id, false) }
                }
            }
            .alert("New Folder", isPresented: Binding(get: { ask.newFolder != nil }, set: { if !$0 { ask.newFolder = nil } })) {
                TextField("Name", text: $ask.text)
                Button("Make It") {
                    let n = ask.text.trimmingCharacters(in: .whitespaces)
                    let filing = ask.newFolder ?? nil
                    guard !n.isEmpty else { return }
                    Task { await store.createFolder(n, filing: filing) }
                }
                Button("Cancel", role: .cancel) {}
            }
            .alert("Rename Folder", isPresented: binding(\.renamingFolder)) {
                TextField("Name", text: $ask.text)
                Button("Save") {
                    let n = ask.text.trimmingCharacters(in: .whitespaces)
                    guard let f = ask.renamingFolder, !n.isEmpty else { return }
                    Task { await store.renameFolder(f.id, n) }
                }
                Button("Cancel", role: .cancel) {}
            }
            .confirmationDialog("Delete the folder \(ask.deletingFolder?.name ?? "")? Its playlists stay, out of any folder.",
                                isPresented: binding(\.deletingFolder), titleVisibility: .visible) {
                Button("Delete Folder", role: .destructive) {
                    guard let f = ask.deletingFolder else { return }
                    Task { await store.deleteFolder(f.id) }
                }
            }
            .photosPicker(isPresented: binding(\.covering), selection: $ask.picked, matching: .images)
            .onChange(of: ask.picked) { item in
                guard let item = item, let p = ask.covering ?? ask.lastCovering else { return }
                ask.picked = nil
                Task {
                    guard let d = try? await item.loadTransferable(type: Data.self), let jpeg = CoverPicture.jpeg(d) else {
                        AppModel.shared.say("Couldn't read that picture", icon: "exclamationmark.triangle")
                        return
                    }
                    await store.setCover(p.id, image: jpeg)
                }
            }
            .onChange(of: ask.covering) { p in
                if let p = p { ask.lastCovering = p }
            }
    }
}

/// A picture made fit to send as a cover: at most 1200 px, JPEG.
enum CoverPicture {
    static func jpeg(_ data: Data) -> Data? {
        guard let img = UIImage(data: data) else { return nil }
        let side = max(img.size.width, img.size.height)
        let scale = min(1, 1200 / max(side, 1))
        let size = CGSize(width: (img.size.width * scale).rounded(), height: (img.size.height * scale).rounded())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let out = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            img.draw(in: CGRect(origin: .zero, size: size))
        }
        return out.jpegData(compressionQuality: 0.88)
    }
}

extension View {
    func playlistAsks(_ ask: PlaylistAsk) -> some View { modifier(PlaylistAskDialogs(ask: ask)) }
}
