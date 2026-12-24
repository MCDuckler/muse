import SwiftUI

/// Where else this person keeps music: each service, how it goes, linking and unlinking.
struct ServicesView: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var phase
    @State private var services: [LinkedService]?
    @State private var error: String?
    @State private var linking: LinkedService?
    @State private var handle = ""
    @State private var unlinking: LinkedService?
    @State private var busy = false
    /// What letting changes go to Spotify means, before it is allowed.
    @State private var preview: Writing?

    var body: some View {
        List {
            if let list = services {
                Section {
                    ForEach(list) { s in row(s) }
                } footer: {
                    Text("What is there shows in your library beside what is here.")
                }
                if let w = list.first(where: { $0.linked && $0.writing != nil })?.writing { sending(w) }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't read the services", detail: e,
                          action: ("Try again", { Task { await load() } }))
                    .listRowBackground(Color.clear)
            } else {
                SkeletonRows(count: 4).listRowBackground(Color.clear)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle("Services")
        .navigationBarTitleDisplayMode(.inline)
        .disabled(busy)
        .task { await load() }
        .refreshable { await load() }
        // back from the browser's sign-in, or the house has looked
        .onChange(of: phase) { p in if p == .active { Task { await load() } } }
        .onChange(of: store.servicesTick) { _ in Task { await load() } }
        .alert("Send Changes to Spotify?", isPresented: Binding(get: { preview != nil }, set: { if !$0 { preview = nil } })) {
            Button("Allow") {
                let allowed = preview?.allowed ?? false
                if allowed { run { try await app.api.setWriting(true) } } else { signIn(write: true) }
            }
            Button("Not Now", role: .cancel) {}
        } message: {
            Text(preview?.promise ?? "")
        }
        .alert("Link \(linking?.label ?? "")", isPresented: Binding(get: { linking != nil }, set: { if !$0 { linking = nil } })) {
            TextField("Profile name or link", text: $handle)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            Button("Link") {
                let h = handle.trimmingCharacters(in: .whitespacesAndNewlines)
                guard let s = linking, !h.isEmpty else { return }
                run { try await app.api.linkService(s.provider, handle: h) }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(linking?.hint ?? "")
        }
        .confirmationDialog(unlinkQuestion, isPresented: Binding(get: { unlinking != nil }, set: { if !$0 { unlinking = nil } }),
                            titleVisibility: .visible) {
            if let s = unlinking {
                if s.provider == "spotify" && s.listsHere > 0 {
                    Button("Unlink, Keep Them") { run { try await app.api.unlinkService(s.provider, keep: true) } }
                    Button("Unlink, Remove Them", role: .destructive) { run { try await app.api.unlinkService(s.provider, keep: false) } }
                } else {
                    Button("Unlink", role: .destructive) { run { try await app.api.unlinkService(s.provider, keep: false) } }
                }
            }
        }
    }

    /// What is sent to Spotify: allowing it, how it goes, and what went.
    private func sending(_ w: Writing) -> some View {
        Section {
            if w.on {
                if w.held > 0 {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("\(w.held) song\(w.held == 1 ? "" : "s") taken off at once. Take them off on Spotify too?")
                            .font(.system(size: 15)).foregroundColor(Theme.warm)
                        HStack(spacing: 18) {
                            action("Take Them Off") { run { try await app.api.heldChanges(send: true) } }
                            action("Put Them Back") { run { try await app.api.heldChanges(send: false) } }
                        }
                    }
                    .padding(.vertical, 6)
                    .listRowBackground(Theme.panel)
                }
                if w.heartsUnsent > 0 {
                    HStack {
                        Text("Not liked there yet: \(w.heartsUnsent) heart\(w.heartsUnsent == 1 ? "" : "s") from before")
                            .font(.system(size: 15)).foregroundColor(Theme.text)
                        Spacer(minLength: 8)
                        action("Send") { run { try await app.api.sendHearts() } }
                    }
                    .listRowBackground(Theme.panel)
                }
                NavigationLink { SentChangesView() } label: {
                    HStack {
                        Text("Changes").foregroundColor(Theme.text)
                        Spacer()
                        Text(counts(w)).font(.system(size: 13)).foregroundColor(Theme.muted)
                    }
                }
                .listRowBackground(Theme.panel)
                action("Stop Sending") { run { try await app.api.setWriting(false) } }
                    .listRowBackground(Theme.panel)
            } else {
                action("Send Changes to Spotify…") {
                    run(reload: false) { preview = try await app.api.writingPreview() }
                }
                .listRowBackground(Theme.panel)
            }
        } footer: {
            Text(w.error ?? (w.on ? "Hearts, follows and your own playlists change on both sides." : "Only read: nothing is changed on Spotify."))
        }
    }

    private func counts(_ w: Writing) -> String {
        var parts: [String] = []
        if w.waiting > 0 { parts.append("\(w.waiting) on the way") }
        if w.failed > 0 { parts.append("\(w.failed) turned down") }
        return parts.joined(separator: " · ")
    }

    private var unlinkQuestion: String {
        guard let s = unlinking else { return "" }
        guard s.provider == "spotify" && s.listsHere > 0 else { return "Unlink \(s.label)?" }
        return "\(s.listsHere) playlist\(s.listsHere == 1 ? "" : "s") from Spotify: kept, they stay as they are now and are yours to edit. Spotify itself is not changed."
    }

    @ViewBuilder
    private func row(_ s: LinkedService) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(s.linked && s.name != nil ? "\(s.label) · \(s.name ?? "")" : s.label)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundColor(Theme.text)
                    .lineLimit(1)
                Text(s.linked ? s.state.line : s.hint)
                    .font(.system(size: 13))
                    .foregroundColor(s.linked && s.state.wants ? Theme.warm : Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 18) {
                if s.linked {
                    if s.provider == "spotify" {
                        if s.needsRelink || s.endsIn != nil { action("Link Again") { signIn() } }
                        action("Check Now") {
                            run(reload: false) {
                                try await app.api.checkServices()
                                app.say("Looking at what changed there")
                            }
                        }
                    } else {
                        NavigationLink("Playlists") { RemoteListsView(service: s) }
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundColor(Theme.blue)
                            .fixedSize()
                    }
                    action("Unlink") { unlinking = s }
                } else if !s.configured {
                    note("The house has no app set up for it")
                } else if s.signIn == "browser" {
                    action("Link") { signIn() }
                } else if s.signIn == "name" {
                    action("Link") {
                        handle = ""
                        linking = s
                    }
                } else {
                    note("Needs a sign-in this app has no page for")
                }
            }
        }
        .padding(.vertical, 6)
        .listRowBackground(Theme.panel)
    }

    private func note(_ t: String) -> some View {
        Text(t).font(.system(size: 13)).foregroundColor(Theme.faint)
    }

    private func action(_ title: String, run: @escaping () -> Void) -> some View {
        Button(title) {
            Haptics.tap()
            run()
        }
        // (several in one row of a List: each its own, not the row's)
        .buttonStyle(.borderless)
        .font(.system(size: 15, weight: .semibold))
        .foregroundColor(Theme.blue)
    }

    private func signIn(write: Bool = false) {
        run(reload: false) {
            let page = try await app.api.spotifySignIn(write: write)
            openURL(page)
        }
    }

    private func run(reload: Bool = true, _ work: @escaping () async throws -> Void) {
        busy = true
        Task {
            do {
                try await work()
                if reload { await store.servicesChanged() }
            } catch {
                app.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
            busy = false
        }
    }

    private func load() async {
        do {
            services = try await app.api.linkedServices()
            error = nil
        } catch {
            if services == nil { self.error = APIError.from(error).message }
        }
    }
}

/// What was changed on Spotify from here (and there): each can be taken back.
struct SentChangesView: View {
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @State private var list: [SentChange]?
    @State private var error: String?

    var body: some View {
        List {
            if let l = list {
                if l.isEmpty {
                    EmptyNote(icon: "arrow.up.arrow.down", title: "Nothing was sent yet").listRowBackground(Color.clear)
                }
                ForEach(l) { c in
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(c.what).font(.system(size: 15)).foregroundColor(Theme.text).lineLimit(2)
                            Text(c.how).font(.system(size: 13)).foregroundColor(Theme.muted).lineLimit(2)
                        }
                        Spacer(minLength: 0)
                        if c.canUndo {
                            Button("Undo") { undo(c) }
                                .buttonStyle(.borderless)
                                .font(.system(size: 15, weight: .semibold))
                                .foregroundColor(Theme.blue)
                        }
                    }
                    .listRowBackground(Theme.panel)
                }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't read them", detail: e).listRowBackground(Color.clear)
            } else {
                SkeletonRows(count: 6).listRowBackground(Color.clear)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle("Changes")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .refreshable { await load() }
        .onChange(of: store.servicesTick) { _ in Task { await load() } }
    }

    private func load() async {
        do { list = try await app.api.sentChanges() } catch { if list == nil { self.error = APIError.from(error).message } }
    }

    private func undo(_ c: SentChange) {
        Haptics.tap()
        Task {
            do {
                try await app.api.undoSent(c.id)
                await store.servicesChanged()
            } catch {
                app.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
            await load()
        }
    }
}

/// The playlists of a service the house does not keep up by itself: each taken by hand.
struct RemoteListsView: View {
    let service: LinkedService
    @EnvironmentObject private var app: AppModel
    @State private var lists: [RemoteList]?
    @State private var error: String?

    var body: some View {
        List {
            if let l = lists {
                if l.isEmpty {
                    EmptyNote(icon: "music.note.list", title: "No playlists there").listRowBackground(Color.clear)
                }
                ForEach(l) { r in
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(r.name).font(.system(size: 16, weight: .medium)).foregroundColor(Theme.text).lineLimit(1)
                            if let n = r.count {
                                Text("\(n) song\(n == 1 ? "" : "s")").font(.system(size: 13)).foregroundColor(Theme.muted)
                            }
                        }
                        Spacer(minLength: 0)
                        Button(r.mirror == nil ? "Add" : "Update") { take(r) }
                            .buttonStyle(.borderless)
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundColor(Theme.blue)
                    }
                    .listRowBackground(Theme.panel)
                }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't read them", detail: e).listRowBackground(Color.clear)
            } else {
                SkeletonRows(count: 6).listRowBackground(Color.clear)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(service.label)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            do { lists = try await app.api.remoteLists(service.provider) } catch { self.error = APIError.from(error).message }
        }
    }

    private func take(_ r: RemoteList) {
        Haptics.tap()
        Task {
            do {
                try await app.api.takeList(service.provider, r)
                app.say("The house is reading it: it shows under Playlists when done")
            } catch {
                app.say(APIError.from(error).message, icon: "exclamationmark.triangle")
            }
        }
    }
}

/// "Find It" on a missing song: what it could be, to pick from.
struct FindMissingSheet: View {
    /// The service's list it is on, and the one it shows on (Liked Songs are two in one).
    let playlistId: Int
    let shownOn: Int
    let song: MissingSong
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @Environment(\.dismiss) private var dismiss
    @State private var guesses: [SongGuess]?
    @State private var problem: String?
    @State private var busy = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let g = guesses {
                        if g.isEmpty {
                            Text("Nothing like it was found.").foregroundColor(Theme.muted)
                        }
                        ForEach(g) { one in
                            Button { pick(one) } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(one.title).font(.system(size: 16, weight: .medium)).foregroundColor(Theme.text)
                                    Text(words(one)).font(.system(size: 13)).foregroundColor(Theme.muted)
                                }
                            }
                        }
                    } else if problem == nil {
                        HStack { Spacer(); ProgressView(); Spacer() }
                    }
                } header: {
                    Text("\(song.title) · \(song.artistLine)").textCase(nil)
                } footer: {
                    Text(problem ?? "The one you pick stays, also when the playlist is read again.")
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.ground)
            .disabled(busy)
            .navigationTitle("Which One Is It?")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .preferredColorScheme(.dark)
        .task {
            do {
                guesses = try await app.api.guesses(playlist: playlistId, pos: song.pos)
            } catch {
                problem = APIError.from(error).message
            }
        }
    }

    private func words(_ g: SongGuess) -> String {
        var parts = [g.artists.joined(separator: ", ")]
        if let a = g.album, !a.isEmpty { parts.append(a) }
        if let ms = g.durationMs { parts.append(formatTime(Double(ms) / 1000)) }
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func pick(_ g: SongGuess) {
        busy = true
        Task {
            do {
                try await app.api.resolveMissing(playlist: playlistId, pos: song.pos, videoId: g.videoId)
                _ = try? await store.refreshPlaylist(shownOn)
                Haptics.done()
                dismiss()
            } catch {
                problem = APIError.from(error).message
            }
            busy = false
        }
    }
}
