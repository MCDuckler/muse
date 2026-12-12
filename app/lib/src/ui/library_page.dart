import 'dart:async';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../api/client.dart';
import '../api/models.dart';
import '../state/app_state.dart';
import '../state/offline.dart';
import 'artwork.dart';
import 'booth_page.dart' show openBooth;
import 'browse_page.dart';
import 'dialogs.dart';
import 'mag.dart';
import 'mag_parts.dart';
import 'feed_page.dart';
import 'fold.dart';
import 'folders.dart';
import 'library_body.dart';
import '../state/library_query.dart';
import 'kept_page.dart';
import 'listening_page.dart';
import 'mini_player.dart';
import 'pane.dart';
import 'picks.dart';
import 'selection_bar.dart';
import 'service_shelf.dart';
import 'spotify_page.dart' show UnmatchedPage;
import 'station.dart' show keepStation;
import 'song_row.dart';
import 'snack.dart';
import 'skeleton.dart';
import 'theme.dart';
import 'track_list.dart';
import 'record_refresh.dart';
import 'widths.dart';


class LibraryPage extends StatefulWidget {
  const LibraryPage({super.key});

  @override
  State<LibraryPage> createState() => _LibraryPageState();
}

class _LibraryPageState extends State<LibraryPage> {
  final _find = TextEditingController();
  final _findFocus = FocusNode();

  @override
  void dispose() {
    _find.dispose();
    _findFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final app = context.watch<AppState>();
    final compact = Width.of(context) == Width.compact;
    final q = LibraryQuery(
      playlists: app.playlists,
      folders: app.folders,
      sort: app.librarySort,
      chip: app.libraryChip,
      query: _find.text,
    );
    final look = app.libraryLook;
    final rows = look == LibraryLook.grid || q.reorderable
        ? const <Widget>[]
        : libraryRows(context, q, compact: look == LibraryLook.compact);
    return RecordRefresh(
      onRefresh: () async {
        ServiceShelf.again.value++;
        await app.refresh();
      },
      child: LayoutBuilder(
        builder: (context, box) => CustomScrollView(
          physics: const AlwaysScrollableScrollPhysics(),
          slivers: [
            // The contents page: every way into the library, each with a number that is
            // true about it. A strip on a phone until somebody opens it out.
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: LibraryFold(
                  id: 'contents',
                  title: 'Contents',
                  top: 10,
                  shrunkByDefault: compact,
                  builder: (context, shrunk) => _Contents(shrunk: shrunk),
                ),
              ),
            ),
            // Lists nobody made: questions about the library, answered when asked.
            const SliverToBoxAdapter(
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: 8),
                child: _SmartLists(),
              ),
            ),
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 20, 16, 0),
                child: SectionFlag(app.playlists.isEmpty
                    ? 'Playlists'
                    : 'Playlists · ${app.playlists.length}'),
              ),
            ),
            SliverPersistentHeader(
              pinned: true,
              delegate: LibraryBar(
                query: q,
                controller: _find,
                focus: _findFocus,
                count: app.playlists.length,
                onChanged: () => setState(() {}),
              ),
            ),
            if (!q.searching && q.sort != LibrarySort.recent && q.recent.isNotEmpty)
              SliverToBoxAdapter(child: RecentsStrip(recent: q.recent.take(10).toList())),
            if (look == LibraryLook.grid)
              LibraryGrid(query: q, usable: box.maxWidth - 24)
            else if (q.reorderable)
              SliverPadding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                sliver: SliverMainAxisGroup(
                    slivers: libraryHandOrderSlivers(context, q,
                        compact: look == LibraryLook.compact)),
              )
            else
              SliverPadding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                sliver: SliverList.builder(
                  itemCount: rows.length,
                  itemBuilder: (context, i) => rows[i],
                ),
              ),
            // What is on the other services, and which of it is mirrored here: a line,
            // and a page behind it.
            const SliverToBoxAdapter(child: ServicesRow()),
            const SliverToBoxAdapter(child: SizedBox(height: 160)),
          ],
        ),
      ),
    );
  }
}

/// Whether a mirrored playlist has an original to be read again from: Spotify, or
/// one of the services linked by name — which includes a playlist found in a search
/// and saved from there.
bool canRefreshMirror(Playlist p) =>
    p.isMirror &&
    const {'spotify', 'youtube', 'soundcloud', 'bandcamp', 'deezer'}.contains(p.kind);

/// Read a mirrored playlist again from where it came from. Spotify answers there and
/// then; the others are a background run on the server, so that is what is said.
Future<void> refreshMirror(BuildContext context, AppState app, Playlist p) async {
  final messenger = ScaffoldMessenger.of(context);
  try {
    if (p.kind == 'spotify') {
      await app.api.syncSpotify();
      await app.refreshPlaylists();
      messenger.say(snack(const Text('Refreshed from Spotify')));
      return;
    }
    await app.api.resyncPlaylist(p.id);
    messenger.say(snack(Text('Refreshing "${p.name}" from ${serviceLabel(p.kind)} — '
        'the changes arrive in a moment')));
    // Most lists are read again within seconds; the library catches up then.
    unawaited(Future<void>.delayed(const Duration(seconds: 6), app.refreshPlaylists));
  } catch (e) {
    messenger.say(problem(e));
  }
}

/// One playlist. Shrunk, it is a line: a small cover and the name, with the counts
/// left for the full size. The same row wherever a playlist is listed: loose in the
/// library, behind a divider card, on a folder's page.
class PlaylistRow extends StatelessWidget {
  const PlaylistRow({super.key, required this.playlist, this.shrunk = false, this.under});

  final Playlist playlist;
  final bool shrunk;

  /// The folder it is behind, said on the row when the dividers are not drawn — in
  /// a search, where what matches is one flat list.
  final String? under;

  @override
  Widget build(BuildContext context) {
    final app = context.read<AppState>();
    final p = playlist;
    return ListTile(
      dense: shrunk,
      visualDensity: shrunk ? VisualDensity.compact : null,
      // Favourites gets the heart it is filled with rather than a cover made of
      // whatever happens to be in it first.
      leading: p.isFavourites
          ? SizedBox(
              width: shrunk ? 28 : 44,
              height: shrunk ? 28 : 44,
              child: Icon(Icons.favorite,
                  size: shrunk ? 18 : null,
                  color: Theme.of(context).colorScheme.primary),
            )
          : PlaylistArt(playlist: p, size: shrunk ? 28 : 44),
      title: Row(
        children: [
          Flexible(
            child: Text(p.name,
                maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          if (p.isMirror) ...[
            const SizedBox(width: 8),
            _SourceTag(kind: p.kind),
          ],
          if (p.pinned) ...[
            const SizedBox(width: 6),
            Icon(Icons.push_pin, size: 13,
                color: Theme.of(context).colorScheme.primary),
          ],
        ],
      ),
      // No account name: whose Spotify a mirror came from is the same answer
      // for every mirror on the screen, and it was crowding out the counts that
      // differ. The service is already on the row as an icon.
      subtitle: shrunk ? null : Text([
        if (under != null) 'in $under',
        '${p.itemCount} tracks',
        // Somebody else's, kept here. Whose it is belongs on the row: a list
        // you cannot change is confusing until you can see it is not yours.
        if (p.saved) 'from ${p.ownerName ?? 'somebody'}',
        if (p.openEdit && p.mine) 'shared',
        if (p.autoSplit) 'taken apart',
        if (p.unmatched > 0) '${p.unmatched} not matched',
      ].join(' · ')),
      trailing: PopupMenuButton<String>(
        icon: const Icon(Icons.more_vert, size: 20),
        onSelected: (v) async {
          if (v == 'link') {
            await copyLink(context, '/p/${p.id}', p.name);
          } else if (v == 'export' || v == 'export-csv') {
            // Opened rather than downloaded here: the server answers with a
            // file and a filename, so the browser saves it and a phone hands it
            // to whatever opens playlists.
            await launchUrl(
                Uri.parse(app.api.playlistExportUrl(p.id,
                    format: v == 'export' ? 'm3u' : 'csv')),
                mode: LaunchMode.externalApplication);
          } else if (v == 'play' || v == 'shuffle') {
            final full = await app.api.playlist(p.id);
            await app.playNow(full.items, shuffle: v == 'shuffle');
          } else if (v == 'clone') {
            final name = await promptForName(
                context, 'Copy playlist', '${p.name} (copy)');
            if (name == null) return;
            await app.api.clonePlaylist(p.id, name: name);
            await app.refreshPlaylists();
          } else if (v == 'unmatched') {
            if (!context.mounted) return;
            await openPage(context,
                (_) => UnmatchedPage(playlistId: p.id, name: p.name));
            await app.refreshPlaylists();
          } else if (v == 'resync') {
            await refreshMirror(context, app, p);
          } else if (v == 'keep') {
            final messenger = ScaffoldMessenger.of(context);
            final full = await app.api.playlist(p.id);
            final ready = [for (final t in full.items) if (t.isReady) t];
            if (!context.mounted) return;
            final bytes = ready.length;
            final sure = await confirm(
                context,
                'Keep "${p.name}" on this device?',
                '$bytes ${bytes == 1 ? 'song' : 'songs'} are downloaded to the '
                    'phone and play with no signal. Songs still being fetched by '
                    'the server are skipped.',
                action: 'Keep');
            if (!sure) return;
            await app.keepOffline(ready);
            messenger.say(
                snack(Text('Keeping $bytes songs')));
          } else if (v == 'forget') {
            final full = await app.api.playlist(p.id);
            for (final t in full.items) {
              await app.forgetOffline(t.id);
            }
          } else if (v == 'cover') {
            await choosePlaylistCover(context, app, p);
          } else if (v == 'drawn-cover') {
            await app.api.clearPlaylistCover(p.id);
            await app.refreshPlaylists();
          } else if (v == 'rename') {
            final name = await promptForName(context, 'Rename playlist', p.name);
            if (name == null) return;
            await app.api.renamePlaylist(p.id, name);
            await app.refreshPlaylists();
          } else if (v == 'delete') {
            final ok = await confirm(context, 'Delete "${p.name}"?',
                'The tracks stay in your library.');
            if (!ok) return;
            await app.api.deletePlaylist(p.id);
            await app.refreshPlaylists();
          } else if (v == 'queue') {
            final messenger = ScaffoldMessenger.of(context);
            final full = await app.api.playlist(p.id);
            await app.addTracks(full.items);
            messenger.say(snack(Text(
                '${full.items.length} added to '
                '"${app.activeQueue?.name ?? 'the queue'}"')));
          } else if (v == 'folder') {
            await moveToFolderSheet(context, app, p);
          } else if (v == 'pin') {
            await app.api.pinPlaylist(p.id, !p.pinned);
            await app.refreshPlaylists();
          }
        },
        itemBuilder: (context) => [
          const PopupMenuItem(value: 'play', child: Text('Play')),
          const PopupMenuItem(value: 'shuffle', child: Text('Shuffle')),
          const PopupMenuItem(value: 'queue', child: Text('Add all to queue')),
          // Where it sits in the box: behind a divider, or at the very top.
          if (!p.isFavourites) ...[
            PopupMenuItem(
                value: 'folder',
                child: Text(p.folderId == null ? 'Move to a folder…' : 'Move to another folder…')),
            PopupMenuItem(
                value: 'pin', child: Text(p.pinned ? 'Unpin from the top' : 'Pin to the top')),
          ],
          if (OfflineStore.supported) ...[
            const PopupMenuItem(
                value: 'keep', child: Text('Keep on this device')),
            const PopupMenuItem(
                value: 'forget', child: Text('Stop keeping here')),
          ],
          // A playlist draws its own cover from the records in it; this is for
          // when you have a picture in mind instead.
          const PopupMenuItem(value: 'cover', child: Text('Choose a cover…')),
          // Out, for once. Everything about this library comes in and nothing
          // has ever left it.
          const PopupMenuItem(value: 'link', child: Text('Copy a link')),
          const PopupMenuItem(value: 'export', child: Text('Export as M3U')),
          const PopupMenuItem(
              value: 'export-csv', child: Text('Export as a spreadsheet')),
          if (p.customCover)
            const PopupMenuItem(
                value: 'drawn-cover', child: Text('Use the drawn cover')),
          if (p.isMirror) ...[
            const PopupMenuItem(
                value: 'clone', child: Text('Make an editable copy')),
            if (p.unmatched > 0)
              PopupMenuItem(
                  value: 'unmatched',
                  child: Text('${p.unmatched} songs not matched…')),
            // Only where there is something to refresh from: this called the
            // Spotify sync whatever the playlist mirrored, so a YouTube Music
            // list offered "Refresh from Spotify" and then did nothing to it.
            if (p.mine && canRefreshMirror(p))
              PopupMenuItem(
                  value: 'resync',
                  child: Text('Refresh from ${serviceLabel(p.kind)}')),
          ] else if (!p.isFavourites)
            const PopupMenuItem(value: 'rename', child: Text('Rename…')),
          // Favourites has no delete: it is where the heart button puts things,
          // and the way to empty it is to unheart them.
          if (!p.isFavourites)
            const PopupMenuItem(
                value: 'delete', child: Text('Remove from WetOwl')),
        ],
      ),
      onTap: () => openPage(
          context, (_) => PlaylistPage(playlistId: p.id, name: p.name)),
    );
  }
}

/// A picture of your own for a playlist, instead of the one drawn from its records.
Future<void> choosePlaylistCover(
    BuildContext context, AppState app, Playlist playlist) async {
  final messenger = ScaffoldMessenger.of(context);
  final file = await FilePicker.pickFile(type: FileType.image);
  if (file == null) return;
  try {
    await app.api.setPlaylistCover(playlist.id, await file.readAsBytes());
    await app.refreshPlaylists();
  } catch (e) {
    messenger.say(problem(e));
  }
}

class PlaylistPage extends StatefulWidget {
  const PlaylistPage({super.key, required this.playlistId, required this.name});
  final int playlistId;
  final String name;

  @override
  State<PlaylistPage> createState() => _PlaylistPageState();
}

class _PlaylistPageState extends State<PlaylistPage> {
  late Future<Playlist> _future;

  /// What the last load said about whose list this is. Held rather than read off the
  /// future, because the buttons that act on it live in the app bar, which is built
  /// before the body has anything.
  Playlist? _list;

  @override
  void initState() {
    super.initState();
    _future = _ask();
  }

  Future<Playlist> _ask() async {
    final list = await context.read<AppState>().api.playlist(widget.playlistId);
    if (mounted) setState(() => _list = list);
    return list;
  }

  void _reload() => setState(() {
        _future = _ask();
      });

  /// Take a row off the list, and offer to put it back where it was.
  ///
  /// The swipe is the easiest gesture in the app to make by accident, and this was
  /// the one place it still could not be taken back.
  Future<void> _remove(Playlist list, int index) async {
    if (index < 0 || index >= list.items.length) return;
    final app = context.read<AppState>();
    final track = list.items[index];
    // The row's place in the list underneath, not on the screen: shown in any order
    // but the hand order, the two are not the same.
    final pos = track.queuePos ?? index;
    final messenger = ScaffoldMessenger.of(context);
    try {
      await app.api.removePlaylistItem(widget.playlistId, pos);
    } catch (e) {
      messenger.say(problem(e));
      return;
    }
    await app.refreshPlaylists();
    _reload();
    messenger.say(snack(
      Text('Removed ${track.displayTitle}'),
      action: SnackBarAction(
        label: 'Undo',
        onPressed: () async {
          try {
            // Back on the end, then walked home to where it was.
            final back = await app.api.addToPlaylist(widget.playlistId, [track.id]);
            final landed = back.items.length - 1;
            if (list.handOrder && landed != pos && pos < back.items.length) {
              await app.api.movePlaylistItem(widget.playlistId, landed, pos);
            }
          } catch (e) {
            messenger.say(problem(e));
          }
          await app.refreshPlaylists();
          _reload();
        },
      ),
    ));
  }

  /// The order the list is shown in, kept with it on the server for every device.
  Future<void> _sort(String sort) async {
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    try {
      await app.api.setPlaylistSort(widget.playlistId, sort);
      _reload();
    } catch (e) {
      messenger.say(problem(e));
    }
  }

  static const sorts = [
    ('added_desc', 'Newest added first'),
    ('added_asc', 'Oldest added first'),
    ('manual', 'Hand order'),
    ('title', 'Title'),
    ('artist', 'Artist'),
    ('album', 'Album'),
    ('year', 'Year, newest first'),
    ('duration', 'Length'),
    ('bpm', 'Tempo'),
  ];

  /// Keeping somebody else's list, or letting it go again.
  Future<void> _keep(Playlist list) async {
    final api = context.read<AppState>().api;
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    try {
      list.saved
          ? await api.unsavePlaylist(list.id)
          : await api.savePlaylist(list.id);
      await app.refreshPlaylists();
      _reload();
      messenger.say(snack(Text(list.saved
          ? 'Removed from your library'
          : 'Saved to your library')));
    } catch (e) {
      messenger.say(snack(Text('$e')));
    }
  }

  /// Letting everybody else add to a list of your own.
  Future<void> _autoSplit(Playlist list, bool on) async {
    final api = context.read<AppState>().api;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final queued = await api.setPlaylistAutoSplit(list.id, on);
      _reload();
      messenger.say(snack(Text(on
          ? queued == 0
              ? 'Songs added to "${list.name}" will be taken apart'
              : 'Taking $queued ${queued == 1 ? 'song' : 'songs'} apart, and every one added'
          : 'Songs added to "${list.name}" are left whole')));
    } catch (e) {
      messenger.say(snack(Text('$e')));
    }
  }

  Future<void> _share(Playlist list, bool on) async {
    final api = context.read<AppState>().api;
    final messenger = ScaffoldMessenger.of(context);
    try {
      await api.setPlaylistOpenEdit(list.id, on);
      _reload();
      messenger.say(snack(Text(on
          ? 'Anybody here can add to "${list.name}" now'
          : 'Only you can change "${list.name}" now')));
    } catch (e) {
      messenger.say(snack(Text('$e')));
    }
  }

  @override
  Widget build(BuildContext context) {
    final app = context.read<AppState>();
    final list = _list;
    return PlayerScaffold(
      appBar: AppBar(
        title: Text(widget.name),
        // Whose list it is, said where it matters: a list in your library that you
        // cannot change is confusing until you can see it belongs to somebody.
        bottom: list == null || list.mine
            ? null
            : PreferredSize(
                preferredSize: const Size.fromHeight(24),
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 6),
                  child: Text(
                    list.editable
                        ? '${list.ownerName ?? 'Somebody'}\'s list — they let others add'
                        : '${list.ownerName ?? 'Somebody'}\'s list',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ),
        actions: [
          if (list != null && list.mine)
            PopupMenuButton<String>(
              tooltip: 'Order',
              icon: const Icon(Icons.sort),
              initialValue: list.sort,
              onSelected: _sort,
              itemBuilder: (context) => [
                for (final (value, label) in sorts)
                  PopupMenuItem(
                    value: value,
                    child: Row(mainAxisSize: MainAxisSize.min, children: [
                      SizedBox(
                        width: 28,
                        child: list.sort == value ? const Icon(Icons.check, size: 18) : null,
                      ),
                      Flexible(child: Text(label, overflow: TextOverflow.ellipsis)),
                    ]),
                  ),
              ],
            ),
          if (list != null && !list.mine)
            IconButton(
              icon: Icon(
                  list.saved ? Icons.bookmark : Icons.bookmark_add_outlined),
              tooltip:
                  list.saved ? 'In your library' : 'Save to your library',
              onPressed: () => _keep(list),
            ),
          // A crate for the booth: every song in it taken apart by the pool as it
          // arrives, so it is ready to mix in parts on any computer or phone.
          if (list != null && list.mine)
            IconButton(
              icon: Icon(Icons.call_split,
                  color: list.autoSplit ? Theme.of(context).colorScheme.primary : null),
              tooltip: list.autoSplit
                  ? 'Every song is taken apart — tap to stop'
                  : 'Take every song apart for the booth',
              onPressed: () => _autoSplit(list, !list.autoSplit),
            ),
          // Sharing is the owner's decision and nobody else's, so only they are
          // offered it — and only for a list made here, since a mirror of somebody
          // else's Spotify is not this app's to hand round.
          if (list != null && list.mine && list.kind == 'local')
            PopupMenuButton<String>(
              tooltip: 'Sharing',
              icon: Icon(list.openEdit ? Icons.group : Icons.group_outlined),
              onSelected: (_) => _share(list, !list.openEdit),
              itemBuilder: (context) => [
                CheckedPopupMenuItem(
                  value: 'open',
                  checked: list.openEdit,
                  child: const Text('Let others add to it'),
                ),
              ],
            ),
        ],
      ),
      body: FutureBuilder<Playlist>(
        future: _future,
        builder: (context, snap) {
          // A playlist that will not load used to spin for ever: the one loader in the
          // app with no answer for a server that said no.
          if (snap.hasError) return ErrorRetry(error: snap.error!, onRetry: _reload);
          // Ask for the artwork of what just arrived, so scrolling it is not a screen
          // of grey squares filling in one at a time.
          if (snap.hasData) {
            context.read<AppState>().keepCoversFor(snap.data!.items);
          }
          if (!snap.hasData) {
            return const SongsComing(rows: 8);
          }
          final items = snap.data!.items;
          if (items.isEmpty) {
            return const Center(child: Text('Nothing in this playlist yet.'));
          }
          final where = 'playlist:${widget.playlistId}';
          return SelectionOver(
            bar: SelectionBar(
                where: where,
                tracks: items,
                removeLabel: 'Remove from playlist',
                onRemove: !snap.data!.editable
                    ? null
                    : (picked) async {
                        final at = [
                          for (var i = 0; i < items.length; i++)
                            if (picked.any((p) => p.id == items[i].id)) items[i].queuePos ?? i
                        ]..sort();
                        // Backwards: each removal shifts everything after it up.
                        for (final i in at.reversed) {
                          await app.api.removePlaylistItem(widget.playlistId, i);
                        }
                        await app.refreshPlaylists();
                        _reload();
                      },
              ),
            child: RecordRefresh(
            onRefresh: () async => _reload(),
            child: ReorderableListView.builder(
            padding: EdgeInsets.fromLTRB(8, 4, 8, bottomForPlayer(context)),
            physics: const AlwaysScrollableScrollPhysics(),
            buildDefaultDragHandles: false,
            header: _PlaylistHeader(
                items: items, playlist: snap.data!, onChanged: _reload),
            // Only on a list that can be added to: offering songs for somebody
            // else's playlist is offering something that cannot be done.
            footer: snap.data!.editable
                ? Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      PicksSection(
                        title: 'Would sit well here',
                        blurb: 'What goes with this list — from your library, the house and beyond. '
                            'A tap plays it; + puts it in.',
                        refreshKey: items.length,
                        ask: (fresh, round) => app.api.recommend(
                            playlist: widget.playlistId, fresh: fresh, limit: 10 + 5 * round),
                        addTooltip: 'Add to this playlist',
                        onAdd: (pick, t) async {
                          await app.api.addToPlaylist(widget.playlistId, [t.id]);
                          // In; the page catching up is not part of whether it worked.
                          unawaited(() async {
                            try {
                              await app.refreshPlaylists();
                            } catch (_) {}
                            if (mounted) _reload();
                          }());
                        },
                      ),
                    ],
                  )
                : null,
            onReorderItem: (from, to) async {
              if (!snap.data!.editable || !snap.data!.handOrder) return;
              await app.api.movePlaylistItem(widget.playlistId, from, to);
              _reload();
            },
            itemCount: items.length,
            itemBuilder: (context, i) => !snap.data!.editable
                ? SongRow(
                    key: ValueKey('pl-ro-${items[i].id}-$i'),
                    track: items[i],
                    selectable: where,
                    onTap: () => app.playNow(items,
                        startAt: i, named: widget.name, stationId: snap.data!.station?.id),
                    onChanged: _reload,
                  )
                : SongRow(
              // Both directions live in the row itself now: towards you puts the song
              // on next, away takes it off the playlist. Neither throws the row off
              // the screen — it goes as far as it is dragged and comes back.
              key: ValueKey('pl-${items[i].id}-$i'),
              track: items[i],
              selectable: where,
              onSwipeAway: () => _remove(snap.data!, i),
              // A handle only in the hand order: anywhere else the rows are a view,
              // and dragging one would move a different row underneath.
              handle: snap.data!.handOrder
                  ? ReorderableDragStartListener(
                      index: i,
                      child: Padding(
                        padding: const EdgeInsets.only(left: 2, right: 2),
                        child: Icon(Icons.drag_indicator,
                            size: 18, color: Theme.of(context).colorScheme.outline),
                      ),
                    )
                  : null,
              onTap: () => app.playNow(items,
                  startAt: i, named: widget.name, stationId: snap.data!.station?.id),
              onRemove: () => _remove(snap.data!, i),
              onChanged: _reload,
            ),
          ),
          ),
          );
        },
      ),
    );
  }
}

class _HistoryPage extends StatefulWidget {
  const _HistoryPage();

  @override
  State<_HistoryPage> createState() => _HistoryPageState();
}

class _HistoryPageState extends State<_HistoryPage> {
  Future<List<PlayedTrack>>? _future;

  @override
  void initState() {
    super.initState();
    _load();
  }

  void _load() {
    final pending = context.read<AppState>().api.playHistory();
    setState(() { _future = pending; });
  }

  /// Grouped by day. A flat list with no sense of when is not a history.
  static String _dayLabel(DateTime? when) {
    if (when == null) return 'Earlier';
    final now = DateTime.now();
    final day = DateTime(when.year, when.month, when.day);
    final today = DateTime(now.year, now.month, now.day);
    final difference = today.difference(day).inDays;
    if (difference == 0) return 'Today';
    if (difference == 1) return 'Yesterday';
    if (difference < 7) return '$difference days ago';
    return '${when.year}-${when.month.toString().padLeft(2, '0')}-'
        '${when.day.toString().padLeft(2, '0')}';
  }

  static String _time(DateTime? when) => when == null
      ? ''
      : '${when.hour.toString().padLeft(2, '0')}:'
          '${when.minute.toString().padLeft(2, '0')}';

  @override
  Widget build(BuildContext context) {
    final app = context.read<AppState>();
    return PlayerScaffold(
      appBar: AppBar(
        title: const Text('Recently played'),
        actions: [
          IconButton(
            icon: const Icon(Icons.delete_sweep_outlined),
            tooltip: 'Clear history',
            onPressed: () async {
              final ok = await confirm(context, 'Clear listening history?',
                  'The tracks stay in your library.', action: 'Clear');
              if (!ok) return;
              await app.api.clearHistory();
              _load();
            },
          ),
        ],
      ),
      body: FutureBuilder<List<PlayedTrack>>(
        future: _future,
        builder: (context, snap) {
          if (snap.hasError) return ErrorRetry(error: snap.error!, onRetry: _load);
          if (!snap.hasData) {
            return const SongsComing(rows: 8);
          }
          final items = snap.data!;
          if (items.isEmpty) {
            return const EmptyHint(
              icon: Icons.history,
              title: 'Nothing played yet',
              body: 'What you listen to shows up here.',
            );
          }
          String? lastDay;
          // The same row as every other list — held to pick several out, swiped to
          // play next, with the full menu behind it. This screen was the last one
          // drawing its own ListTile, so a song you had just played was the one song
          // in the app you could not favourite, keep, or add to a playlist from the
          // list it was in.
          final tracks = [for (final p in items) p.track];
          return SelectionOver(
            bar: SelectionBar(where: 'history', tracks: tracks),
            child: RecordRefresh(
            onRefresh: () async => _load(),
            child: ListView.builder(
              padding: const EdgeInsets.fromLTRB(8, 4, 8, 160),
              itemCount: items.length,
              itemBuilder: (context, i) {
                final played = items[i];
                final day = _dayLabel(played.playedAt);
                final showDay = day != lastDay;
                if (showDay) lastDay = day;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (showDay) _SectionLabel(day),
                    SongRow(
                      track: played.track,
                      selectable: 'history',
                      showAlbum: false,
                      // When it was played is the one thing this list knows that no
                      // other list does, so it keeps the place a duration would have.
                      showDuration: false,
                      trailing: Text(_time(played.playedAt),
                          style: Theme.of(context).textTheme.bodySmall?.copyWith(
                              color: Theme.of(context).colorScheme.onSurfaceVariant)),
                      // Into the queue and on, not instead of the queue: tapping a
                      // song you played yesterday used to wipe today's queue and
                      // leave that one song in it.
                      onTap: () => app.playTrackNow(played.track),
                    ),
                  ],
                );
              },
            ),
            ),
          );
        },
      ),
    );
  }
}

class _SectionLabel extends StatelessWidget {
  const _SectionLabel(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 6),
        child: Text(text.toUpperCase(),
            style: Theme.of(context)
                .textTheme
                .labelSmall
                ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant)),
      );
}

class _SourceTag extends StatelessWidget {
  const _SourceTag({required this.kind});
  final String kind;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 1),
      decoration: BoxDecoration(
        border: Border.all(color: scheme.primary.withValues(alpha: 0.6)),
        borderRadius: BorderRadius.circular(100),
      ),
      child: Text(serviceLabel(kind),
          style: TextStyle(
              fontSize: 10.5, fontWeight: FontWeight.w700, color: scheme.primary)),
    );
  }
}

/// The head of a playlist's page, set like a compilation's sleeve notes: the cover cut
/// out and taped down, the name as big as it goes, and a typed line of what is in it.
class _PlaylistHeader extends StatelessWidget {
  const _PlaylistHeader(
      {required this.items, required this.playlist, required this.onChanged});
  final List<Track> items;
  final Playlist playlist;
  final VoidCallback onChanged;

  String? _length() {
    var ms = 0;
    for (final t in items) {
      ms += t.durationMs ?? 0;
    }
    if (ms == 0) return null;
    final minutes = (ms / 60000).round();
    return minutes < 60 ? '$minutes MIN' : '${minutes ~/ 60} H ${minutes % 60} MIN';
  }

  @override
  Widget build(BuildContext context) {
    final app = context.read<AppState>();
    final scheme = Theme.of(context).colorScheme;
    final kicker = [
      if (playlist.isFavourites)
        'Favourites'
      else if (playlist.isMix)
        'Mix'
      else if (playlist.isStation)
        'Station · from ${playlist.station?.from ?? 'a song'}'
      else
        'Playlist',
      if (playlist.saved && playlist.ownerName != null) 'from ${playlist.ownerName}',
      if (playlist.isMirror) 'mirrored',
      if (playlist.openEdit && playlist.mine) 'shared',
      if (playlist.autoSplit) 'taken apart',
    ].join(' · ');
    final facts = [
      '${items.length} ${items.length == 1 ? 'SONG' : 'SONGS'}',
      if (_length() != null) _length()!,
      if (playlist.waiting > 0) '${playlist.waiting} NOT DOWNLOADED',
      if (playlist.unmatched > 0) '${playlist.unmatched} NOT MATCHED',
    ].join(' · ');

    Widget note(String text, String action, VoidCallback onTap) => Padding(
          padding: const EdgeInsets.only(top: 10),
          child: Row(
            children: [
              Expanded(
                child: Text(text,
                    style: Mag.typewriter(11.5, color: scheme.onSurfaceVariant)),
              ),
              const SizedBox(width: 10),
              PressButton(label: action, onTap: onTap),
            ],
          ),
        );

    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 8, left: 4),
                // The picture is the way to the picture: hold it (or right-click it)
                // to change it. "Choose a cover…" is also the ninth row of a menu on
                // another screen, which is where nobody looked for it.
                child: Semantics(
                  button: playlist.mine,
                  label: playlist.mine ? 'Cover. Hold to change it' : 'Cover',
                  child: GestureDetector(
                    onLongPress: playlist.mine
                        ? () => _coverSheet(context, app, playlist)
                        : null,
                    onSecondaryTap: playlist.mine
                        ? () => _coverSheet(context, app, playlist)
                        : null,
                    child: CutOut(
                      turn: -0.035,
                      taped: true,
                      child: PlaylistArt(
                          playlist: playlist, size: 112, radius: 0, small: false),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 18),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Kicker(kicker),
                    const SizedBox(height: 4),
                    Text(playlist.name.toUpperCase(),
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: Mag.headline(32, color: scheme.onSurface)),
                    const SizedBox(height: 6),
                    Text(facts,
                        style: Mag.typewriter(11, color: scheme.onSurfaceVariant, bold: true)),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              PressButton(
                label: 'Play',
                loud: true,
                onTap: items.isEmpty
                    ? null
                    : () => app.playNow(items,
                        named: playlist.isStation ? playlist.name : null,
                        stationId: playlist.station?.id),
              ),
              PressButton(
                label: 'Shuffle',
                onTap: items.isEmpty
                    ? null
                    : () => app.playNow(items,
                        shuffle: true,
                        named: playlist.isStation ? playlist.name : null,
                        stationId: playlist.station?.id),
              ),
              // A copy of somebody else's list follows the original: this reads
              // it again from there.
              if (playlist.mine && canRefreshMirror(playlist))
                PressButton(
                  label: 'Refresh',
                  onTap: () async {
                    await refreshMirror(context, app, playlist);
                    onChanged();
                  },
                ),
              // A station is written by the machine, and can be written more or
              // again: twenty more on the end, or a new thirty from its seeds.
              if (playlist.isStation && playlist.station != null && playlist.mine) ...[
                PressButton(
                  label: 'More songs',
                  onTap: () => _station(context, app, (api) async {
                    final grown = await api.extendStation(playlist.station!.id);
                    return grown.added == 0
                        ? 'Nothing more to be found for it'
                        : '${grown.added} more on "${playlist.name}"';
                  }),
                ),
                PressButton(
                  label: 'Write it again',
                  onTap: () => _station(context, app, (api) async {
                    final again = await api.refreshStation(playlist.station!.id);
                    return '"${again.name}" written again — ${again.itemCount} songs';
                  }),
                ),
                PressButton(
                  label: 'Keep as playlist',
                  onTap: () async {
                    await keepStation(context, station: playlist);
                  },
                ),
              ],
              // A kept mix: the booth does again what it did, move for move.
              if (playlist.isMix && app.boothOn)
                PressButton(
                  label: 'Play it mixed',
                  loud: true,
                  onTap: items.isEmpty
                      ? null
                      : () => openBooth(context, tracks: items, mix: playlist.mix),
                ),
              // Any other list: the Auto DJ mixes it, record into record, from the top.
              if (!playlist.isMix && app.boothOn)
                PressButton(
                  label: 'Mix in the booth',
                  onTap: items.isEmpty
                      ? null
                      : () => openBooth(context, tracks: items, named: playlist.name),
                ),
            ],
          ),
          // How far the station reaches past the library: what you have, a bit of
          // both, or something new — from its next songs on.
          if (playlist.isStation && playlist.station != null && playlist.mine)
            Padding(
              padding: const EdgeInsets.only(top: 10),
              child: Row(
                children: [
                  Expanded(
                    child: Text('Reaches for',
                        style: Mag.typewriter(11.5, color: scheme.onSurfaceVariant)),
                  ),
                  FreshDial(
                    value: playlist.station!.fresh,
                    onChanged: (v) => _station(context, app, (api) async {
                      await api.tuneStation(playlist.station!.id, v);
                      return switch (v) {
                        0.0 => 'From here on, only songs you have',
                        1.0 => 'From here on, mostly songs new to you',
                        _ => 'From here on, yours and new',
                      };
                    }),
                  ),
                ],
              ),
            ),
          if (playlist.isMirror)
            note(
              playlist.unmatched > 0
                  ? 'A read-only mirror of ${_sourceName(playlist.kind)}. '
                      '${playlist.unmatched} songs could not be matched.'
                  : 'A read-only mirror of ${_sourceName(playlist.kind)}.',
              'Copy',
              () async {
                final name = await promptForName(
                    context, 'Copy playlist', '${playlist.name} (copy)');
                if (name == null) return;
                await app.api.clonePlaylist(playlist.id, name: name);
                await app.refreshPlaylists();
                onChanged();
              },
            ),
          // Offered whenever songs here have no audio, not only when the playlist
          // was *marked* fetch-on-play. An import that found its songs already in the
          // catalog is marked "download everything" and has nothing queued, which is
          // exactly the case that needs this button most.
          if (playlist.hasHoles)
            note(
              playlist.fetchesOnPlay
                  ? 'Songs download when you play them: this list is too big to '
                      'fetch all at once.'
                  : '${playlist.waiting} of these are not downloaded yet.',
              'Get all',
              () async {
                final messenger = ScaffoldMessenger.of(context);
                final n = await app.api.downloadPlaylist(playlist.id);
                messenger.say(snack(Text(n == 0
                    ? 'Everything here is already downloaded'
                    : 'Queued $n songs')));
                onChanged();
              },
            ),
        ],
      ),
    );
  }

  /// Something done to the station, said when it is done, and the page read again.
  Future<void> _station(BuildContext context, AppState app,
      Future<String> Function(ApiClient api) act) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      final said = await act(app.api);
      messenger.say(snack(Text(said)));
      unawaited(app.refreshPlaylists().catchError((_) {}));
      onChanged();
    } catch (e) {
      messenger.say(problem(e));
    }
  }

  Future<void> _coverSheet(
      BuildContext context, AppState app, Playlist playlist) async {
    final picked = await ask<String>(
      context,
      builder: (sheet) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListTile(
              leading: const Icon(Icons.image_outlined),
              title: const Text('Choose a picture…'),
              onTap: () => Navigator.of(sheet).pop('choose'),
            ),
            if (playlist.customCover)
              ListTile(
                leading: const Icon(Icons.auto_awesome_mosaic_outlined),
                title: const Text('Use the drawn cover'),
                subtitle: const Text('Made from the records in it'),
                onTap: () => Navigator.of(sheet).pop('drawn'),
              ),
          ],
        ),
      ),
    );
    if (picked == null || !context.mounted) return;
    if (picked == 'choose') {
      await choosePlaylistCover(context, app, playlist);
    } else {
      await app.api.clearPlaylistCover(playlist.id);
      await app.refreshPlaylists();
    }
    onChanged();
  }

  static String _sourceName(String kind) => switch (kind) {
        'spotify' || 'ytmusic' || 'youtube' || 'deezer' || 'soundcloud' || 'bandcamp' =>
          'a ${serviceLabel(kind)} playlist',
        _ => 'a playlist elsewhere',
      };
}



/// Every way into the library, as a contents page: an index card each, with a number on
/// it that is true — how many songs, records and artists there are, which week the
/// chart is, how many new records are waiting, how many songs are kept here.
///
/// The numbers are asked for once when the page opens, a page of one row each, and a
/// card whose number has not arrived is still a card that opens.
class _Contents extends StatefulWidget {
  const _Contents({this.shrunk = false});

  /// Shrunk, the cards become a strip of labels: the same ways in, a line or two tall.
  final bool shrunk;

  @override
  State<_Contents> createState() => _ContentsState();
}

class _ContentsState extends State<_Contents> {
  int? _songs;
  int? _records;
  int? _artists;
  int _unseen = 0;
  int _following = 0;

  @override
  void initState() {
    super.initState();
    _count();
  }

  Future<void> _count() async {
    final api = context.read<AppState>().api;
    Future<void> quietly(Future<void> Function() part) async {
      try {
        await part();
      } catch (_) {}
    }

    await Future.wait([
      quietly(() async => _songs = (await api.libraryTracks(limit: 1)).total),
      quietly(() async => _records = (await api.albums(limit: 1)).total),
      quietly(() async => _artists = (await api.artists(limit: 1)).total),
      quietly(() async {
        final f = await api.feed(limit: 1);
        _unseen = f.unseen;
        _following = f.following;
      }),
    ]);
    if (mounted) setState(() {});
  }

  static String _n(int? n) {
    if (n == null) return '·';
    final s = '$n';
    final out = StringBuffer();
    for (var i = 0; i < s.length; i++) {
      if (i > 0 && (s.length - i) % 3 == 0) out.write(',');
      out.write(s[i]);
    }
    return out.toString();
  }

  @override
  Widget build(BuildContext context) {
    final app = context.watch<AppState>();
    final kept = app.offline.count;
    final cards = <Widget>[
      _IndexCard(
        small: widget.shrunk,
        number: _n(_songs),
        title: 'Songs',
        blurb: 'Everything, sortable',
        onTap: () => openPage(context, (_) => const AllTracksPage()),
      ),
      _IndexCard(
        small: widget.shrunk,
        number: _n(_records),
        title: 'Records',
        blurb: 'Every album and EP',
        onTap: () => openPage(context, (_) => const AlbumsPage()),
      ),
      _IndexCard(
        small: widget.shrunk,
        number: _n(_artists),
        title: 'Artists',
        blurb: 'Everybody on them',
        onTap: () => openPage(context, (_) => const ArtistsPage()),
      ),
      _IndexCard(
        small: widget.shrunk,
        number: 'Wk ${issueNumber(DateTime.now())}',
        title: 'The charts',
        blurb: 'Your top songs, and what moved',
        onTap: () => openPage(context, (_) => const ListeningPage()),
      ),
      _IndexCard(
        small: widget.shrunk,
        number: _unseen > 0 ? '$_unseen' : (_following > 0 ? '$_following' : ''),
        title: 'New releases',
        blurb: _following == 0
            ? 'Follow an artist to hear about their next record'
            : _unseen > 0
                ? 'New from $_following artists you follow'
                : 'From the $_following artists you follow',
        sticker: _unseen > 0,
        onTap: () async {
          await openPage(context, (_) => const FeedPage());
          _count();
        },
      ),
      _IndexCard(
        small: widget.shrunk,
        number: '',
        title: 'Recently played',
        blurb: 'Everything, in the order you heard it',
        onTap: () => openPage(context, (_) => const _HistoryPage()),
      ),
      // What will play with no signal is part of the library, not a setting: it was
      // only reachable from the settings page, which is not where anybody looks on
      // the way to a plane.
      if (OfflineStore.supported)
        _IndexCard(
          small: widget.shrunk,
          number: kept == 0 ? '' : _n(kept),
          title: 'On this device',
          blurb: kept == 0
              ? 'Keep songs here to play them with no signal'
              : KeptPage.size(app.offline.bytes),
          onTap: () => openPage(context, (_) => const KeptPage()),
        ),
    ];
    if (widget.shrunk) {
      return Padding(
        padding: const EdgeInsets.fromLTRB(8, 6, 8, 0),
        child: Wrap(spacing: 6, runSpacing: 6, children: cards),
      );
    }
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 6, 8, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Two to a row, each row as tall as its tallest card, so the cards line up
          // at any text size.
          for (var i = 0; i < cards.length; i += 2)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: IntrinsicHeight(
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(child: _Numbered(i + 1, cards[i])),
                    const SizedBox(width: 8),
                    Expanded(
                        child: i + 1 < cards.length
                            ? _Numbered(i + 2, cards[i + 1])
                            : const SizedBox()),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// Which entry on the contents page this is, for the card inside to print in its
/// corner — a contents page numbers its entries, and the number is what makes a grid of
/// boxes read as a page of a magazine.
class _Numbered extends InheritedWidget {
  const _Numbered(this.number, Widget child) : super(child: child);
  final int number;

  static int? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Numbered>()?.number;

  @override
  bool updateShouldNotify(_Numbered old) => old.number != number;
}

/// One entry on the contents page: a number, a name, a line about it.
class _IndexCard extends StatelessWidget {
  const _IndexCard({
    required this.number,
    required this.title,
    required this.blurb,
    required this.onTap,
    this.sticker = false,
    this.small = false,
  });

  final String number;
  final String title;
  final String blurb;
  final VoidCallback onTap;

  /// Whether the number is news, and set on a sticker rather than in ink.
  final bool sticker;

  /// A label in a strip rather than a card: the name and its number on one line.
  final bool small;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    if (small) return _label(context, scheme);
    final entry = _Numbered.of(context);
    // The figure's line is kept whether or not there is a figure, so the names in a
    // row sit on the same line; a card with nothing to count carries a short rule
    // there instead of a gap.
    final figure = (MediaQuery.textScalerOf(context).scale(26) * 1.2).ceilToDouble();
    return Semantics(
      button: true,
      label: '$title${number.isEmpty || number == '·' ? '' : ', $number'}. $blurb',
      child: ExcludeSemantics(
        child: InkWell(
          onTap: onTap,
          child: Container(
            // A heavy rule with a hairline inside it: the frame a printer puts round
            // anything that is meant to be looked at as a thing.
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              border: Border.all(color: scheme.onSurface, width: 1.5),
            ),
            child: Container(
            padding: const EdgeInsets.fromLTRB(8, 5, 8, 8),
            decoration: BoxDecoration(
              border: Border.all(
                  color: scheme.onSurface.withValues(alpha: 0.35), width: 0.7),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  height: figure,
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: Align(
                          alignment: Alignment.centerLeft,
                          child: number.isEmpty
                              ? Container(width: 22, height: 3, color: scheme.primary)
                              : _figure(scheme),
                        ),
                      ),
                      if (entry != null)
                        Text('${entry < 10 ? '0' : ''}$entry',
                            textScaler: TextScaler.noScaling,
                            style: Mag.typewriter(10,
                                color: scheme.onSurfaceVariant.withValues(alpha: 0.8))),
                    ],
                  ),
                ),
                const SizedBox(height: 4),
                Text(title.toUpperCase(),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: Mag.headline(22, color: scheme.onSurface)),
                const SizedBox(height: 3),
                Text(blurb,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: Mag.typewriter(11, color: scheme.onSurfaceVariant)),
              ],
            ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _label(BuildContext context, ColorScheme scheme) => Semantics(
        button: true,
        label: '$title${number.isEmpty || number == '·' ? '' : ', $number'}',
        child: ExcludeSemantics(
          child: InkWell(
            onTap: onTap,
            child: Container(
              padding: const EdgeInsets.fromLTRB(9, 5, 9, 4),
              decoration: BoxDecoration(
                border: Border.all(color: scheme.onSurface, width: 1.5),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  Text(title.toUpperCase(),
                      style: Mag.headline(15, color: scheme.onSurface)),
                  if (number.isNotEmpty && number != '·') ...[
                    const SizedBox(width: 7),
                    sticker
                        ? Container(
                            padding: const EdgeInsets.fromLTRB(4, 1, 4, 0),
                            color: MuseTheme.highlighter,
                            child: Text('$number NEW',
                                style: Mag.headline(13, color: MuseTheme.ink)),
                          )
                        : Text(number, style: Mag.numerals(15, color: scheme.primary)),
                  ],
                ],
              ),
            ),
          ),
        ),
      );

  Widget _figure(ColorScheme scheme) => sticker
      ? Container(
          padding: const EdgeInsets.fromLTRB(6, 2, 6, 0),
          color: MuseTheme.highlighter,
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text('$number NEW', style: Mag.headline(22, color: MuseTheme.ink)),
          ),
        )
      : FittedBox(
          fit: BoxFit.scaleDown,
          alignment: Alignment.centerLeft,
          child: Text(number, maxLines: 1, style: Mag.numerals(26, color: scheme.primary)),
        );
}

/// The lists that fill themselves in: never played, most played, not heard in a while.
///
/// A playlist is something somebody made and has to keep up. These are questions about
/// the library and what has been played from it, asked again each time one is opened —
/// so "never played" gets shorter as you work through it, without anybody editing it.
/// One with nothing in it is left off.
class _SmartLists extends StatefulWidget {
  const _SmartLists();

  @override
  State<_SmartLists> createState() => _SmartListsState();
}

class _SmartListsState extends State<_SmartLists> {
  List<({String id, String name, String blurb, int count})> _lists = const [];

  @override
  void initState() {
    super.initState();
    _ask();
  }

  Future<void> _ask() async {
    try {
      final lists = await context.read<AppState>().api.smartLists();
      if (mounted) setState(() => _lists = lists);
    } catch (_) {
      // A server from before these existed, or no connection: the section is left off.
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final shown = [for (final l in _lists) if (l.count > 0) l];
    if (shown.isEmpty) return const SizedBox.shrink();
    return LibraryFold(
      id: 'smart',
      title: 'Lists that fill themselves in',
      top: 18,
      builder: (context, shrunk) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final l in shown)
              InkWell(
                onTap: () async {
                  await openPage(context, (_) => SmartListPage(id: l.id, name: l.name, blurb: l.blurb));
                  _ask();
                },
                child: Container(
                  padding: EdgeInsets.symmetric(vertical: shrunk ? 5 : 9, horizontal: 4),
                  decoration: BoxDecoration(
                    border: Border(
                        bottom: BorderSide(color: scheme.onSurface.withValues(alpha: 0.16))),
                  ),
                  child: Row(
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(l.name.toUpperCase(),
                                style: Mag.headline(shrunk ? 16 : 20, color: scheme.onSurface)),
                            // The name says what it is; the line under it says why,
                            // which is for reading once, not every time.
                            if (!shrunk) ...[
                              const SizedBox(height: 2),
                              Text(l.blurb,
                                  style: Mag.typewriter(11, color: scheme.onSurfaceVariant)),
                            ],
                          ],
                        ),
                      ),
                      const SizedBox(width: 12),
                      Text('${l.count}',
                          style: Mag.numerals(shrunk ? 17 : 22, color: scheme.primary)),
                    ],
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// One of the lists that fill themselves in, opened.
class SmartListPage extends StatefulWidget {
  const SmartListPage({super.key, required this.id, required this.name, required this.blurb});

  final String id;
  final String name;
  final String blurb;

  @override
  State<SmartListPage> createState() => _SmartListPageState();
}

class _SmartListPageState extends State<SmartListPage> {
  Future<List<Track>>? _future;

  @override
  void initState() {
    super.initState();
    _load();
  }

  void _load() => setState(() {
        _future = context.read<AppState>().api.smartList(widget.id);
      });

  @override
  Widget build(BuildContext context) => PlayerScaffold(
        appBar: AppBar(title: Text(widget.name)),
        body: FutureBuilder<List<Track>>(
          future: _future,
          builder: (context, snap) {
            if (snap.hasError) return ErrorRetry(error: snap.error!, onRetry: _load);
            if (!snap.hasData) return const SongsComing();
            final tracks = snap.data!;
            if (tracks.isEmpty) {
              return EmptyHint(
                icon: Icons.auto_awesome_outlined,
                title: 'Nothing in it just now',
                body: widget.blurb,
              );
            }
            context.read<AppState>().keepCoversFor(tracks);
            return RecordRefresh(
              onRefresh: () async => _load(),
              child: TrackList(
                tracks: tracks,
                header: '${tracks.length} songs · ${widget.blurb}',
                named: widget.name,
                selectable: 'smart:${widget.id}',
              ),
            );
          },
        ),
      );
}


