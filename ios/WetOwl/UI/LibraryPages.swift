import SwiftUI

/// A song's tags put right by hand: title, artists, record, year (as the desktop's).
struct EditDetailsSheet: View {
    let track: Track
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store
    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var artists = ""
    @State private var album = ""
    @State private var year = ""
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    field("Title", $title, hint: "Title")
                    field("Artists", $artists, hint: "With commas between")
                        .textInputAutocapitalization(.words)
                    field("Record", $album, hint: "None")
                    field("Year", $year, hint: "Unknown")
                        .keyboardType(.numberPad)
                } footer: {
                    if let p = problem {
                        Text(p).foregroundColor(Theme.red)
                    } else {
                        Text("Changed on the house, for every list it is on.")
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.ground)
            .navigationTitle("Edit Details")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy { ProgressView() } else { Button("Save") { save() }.bold() }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear {
            title = track.title
            artists = track.artists.joined(separator: ", ")
            album = track.album ?? ""
            year = track.releaseYear.map(String.init) ?? ""
        }
    }

    private func field(_ label: String, _ text: Binding<String>, hint: String) -> some View {
        HStack(spacing: 12) {
            Text(label)
                .font(.system(size: 15))
                .foregroundColor(Theme.muted)
                .frame(width: 64, alignment: .leading)
            TextField(hint, text: text)
        }
    }

    private func save() {
        let t = title.trimmingCharacters(in: .whitespaces)
        guard !t.isEmpty else { problem = "A song needs a title"; return }
        let y = year.trimmingCharacters(in: .whitespaces)
        var yearValue: Int?
        if !y.isEmpty {
            guard let v = Int(y), (1800...2200).contains(v) else { problem = "The year as four digits, or empty"; return }
            yearValue = v
        }
        let names = artists.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let a = album.trimmingCharacters(in: .whitespaces)
        busy = true
        Task {
            do {
                let fresh = try await app.api.editTrack(track.id, title: t, artists: names,
                                                        album: a.isEmpty ? nil : a, year: yearValue)
                store.edited(fresh)
                Haptics.done()
                dismiss()
            } catch {
                problem = APIError.from(error).message
            }
            busy = false
        }
    }
}

/// A list that fills itself in, answered now.
struct SmartListView: View {
    let id: String
    let name: String
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var player: Player
    @State private var tracks: [Track]?
    @State private var error: String?

    var body: some View {
        List {
            PlayShuffleRow(enabled: !(tracks ?? []).isEmpty) {
                player.play(tracks ?? [], name: name)
            } shuffle: {
                player.play(tracks ?? [], name: name, shuffle: true)
            } extra: { EmptyView() }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            if let list = tracks {
                if list.isEmpty {
                    EmptyNote(icon: "sparkles", title: "Nothing in it right now")
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                }
                ForEach(Array(list.enumerated()), id: \.offset) { i, t in
                    Button { player.play(list, from: i, name: name) } label: {
                        TrackRow(track: t, playing: player.current?.id == t.id, dimmed: !player.isPlayable(t)) {
                            TrackMenu(track: t)
                        }
                    }
                    .buttonStyle(.plain)
                    .rowStyle()
                    .contextMenu { TrackMenuItems(track: t) }
                }
            } else if let e = error {
                EmptyNote(icon: "wifi.exclamationmark", title: "Can't open it", detail: e,
                          action: ("Try again", { Task { await load() } }))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            } else {
                SkeletonRows(count: 8)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Theme.ground)
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        .task { if tracks == nil { await load() } }
    }

    private func load() async {
        do {
            tracks = try await app.api.smartList(id)
            error = nil
        } catch {
            self.error = APIError.from(error).message
        }
    }
}

/// Songs picked in a list, and what can be done with them all at once (the desktop's
/// selection bar): play them, put them next or on the end, onto a playlist, hearted,
/// taken off this playlist.
struct SelectionBar: View {
    let picked: [Track]
    var removable = false
    var onRemove: () -> Void = {}
    var onDone: () -> Void
    @EnvironmentObject private var app: AppModel
    @EnvironmentObject private var store: Store

    var body: some View {
        HStack(spacing: 2) {
            Text("\(picked.count)")
                .font(.system(size: 15, weight: .bold).monospacedDigit())
                .foregroundColor(Theme.text)
                .frame(minWidth: 28)
            Spacer(minLength: 0)
            button("play.fill", "Play These") { app.player.play(picked, name: "Now") }
            button("text.insert", "Play Next") { app.player.addAll(picked, next: true) }
            button("text.append", "Add to Up Next") { app.player.addAll(picked, next: false) }
            button("text.badge.plus", "Add to a Playlist") { app.adding = TrackBatch(tracks: picked) }
            button("heart", "Add to Favourites") {
                for t in picked where !store.isFavourite(t.id) { store.toggleFavourite(t.id) }
            }
            if removable {
                button("minus.circle", "Remove from This Playlist", tint: Theme.red) { onRemove() }
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 52)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Theme.raised))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).stroke(Theme.edge, lineWidth: 1))
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .disabled(picked.isEmpty)
        .opacity(picked.isEmpty ? 0.6 : 1)
    }

    private func button(_ icon: String, _ label: String, tint: Color = Theme.high, run: @escaping () -> Void) -> some View {
        Button {
            Haptics.tap()
            run()
            onDone()
        } label: {
            Image(systemName: icon)
                .font(.system(size: 17, weight: .semibold))
                .foregroundColor(tint)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}
