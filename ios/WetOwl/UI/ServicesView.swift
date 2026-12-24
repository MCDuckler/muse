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

    var body: some View {
        List {
            if let list = services {
                Section {
                    ForEach(list) { s in row(s) }
                } footer: {
                    Text("What is there shows in your library beside what is here. Nothing is changed over there.")
                }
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

    private func signIn() {
        run(reload: false) {
            let page = try await app.api.spotifySignIn()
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
    let playlistId: Int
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
                _ = try? await store.refreshPlaylist(playlistId)
                Haptics.done()
                dismiss()
            } catch {
                problem = APIError.from(error).message
            }
            busy = false
        }
    }
}
