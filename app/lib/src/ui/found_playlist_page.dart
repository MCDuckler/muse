import 'dart:async';

import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../api/models.dart';
import '../state/app_state.dart';
import 'artwork.dart';
import 'dialogs.dart';
import 'found_row.dart';
import 'library_page.dart' show PlaylistPage;
import 'mag.dart';
import 'mag_parts.dart';
import 'mini_player.dart';
import 'service_shelf.dart' show serviceLabel;
import 'skeleton.dart';
import 'sleeve_art.dart';
import 'snack.dart';

/// Somebody else's playlist, found in a search: what is on it, before any of it is
/// kept.
///
/// "Save a copy" puts it in the library as a playlist of yours that follows the
/// original — it is read again from there whenever "Refresh" is pressed, so songs
/// added to the original arrive and songs taken off it go. A copy that can be edited
/// freely is one step further, from the copy's own menu.
class FoundPlaylistPage extends StatefulWidget {
  const FoundPlaylistPage({
    super.key,
    required this.provider,
    required this.remoteId,
    this.name,
  });

  /// The linked service it lives on: youtube or soundcloud.
  final String provider;
  final String remoteId;
  final String? name;

  /// Opens a playlist row from a search.
  static Future<void> open(BuildContext context, Found found) =>
      Navigator.of(context).push(MaterialPageRoute(
          builder: (_) => FoundPlaylistPage(
              provider: found.provider ??
                  (found.place == 'ytmusic' ? 'youtube' : found.place),
              remoteId: found.id,
              name: found.title)));

  @override
  State<FoundPlaylistPage> createState() => _FoundPlaylistPageState();
}

class _FoundPlaylistPageState extends State<FoundPlaylistPage> {
  late Future<FoundPlaylist> _future;
  bool _working = false;

  /// Saving is done on the server in the background, so the page does not know the
  /// copy's id until it asks again. Until then, it says the copy is on its way.
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    _future = _load();
  }

  Future<FoundPlaylist> _load() =>
      context.read<AppState>().api.foundPlaylist(widget.provider, widget.remoteId);

  void _reload() => setState(() => _future = _load());

  Future<void> _save(FoundPlaylist list) async {
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _working = true);
    try {
      await app.api.saveFoundPlaylist(list);
      setState(() => _saving = true);
      messenger.say(snack(Text(
          'Saving "${list.name}" to your playlists — it appears in your library '
          'in a moment')));
      // Long lists take a while; ask again a few times for the copy's id, then stop.
      unawaited(_waitForCopy(app));
    } catch (e) {
      messenger.say(problem(e));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  Future<void> _waitForCopy(AppState app) async {
    for (final wait in const [2, 4, 8, 16]) {
      await Future<void>.delayed(Duration(seconds: wait));
      if (!mounted) return;
      try {
        final again = await _load();
        if (again.isSaved) {
          if (!mounted) return;
          setState(() {
            _saving = false;
            _future = Future.value(again);
          });
          // The library's own list catches up too; this page does not wait on it.
          unawaited(app.refreshPlaylists().catchError((Object _) {}));
          return;
        }
      } catch (_) {
        // Asked again on the next turn.
      }
    }
  }

  Future<void> _refresh(FoundPlaylist list) async {
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _working = true);
    try {
      await app.api.resyncPlaylist(list.savedId!);
      messenger.say(snack(Text(
          'Refreshing your copy from ${serviceLabel(list.provider)} — the changes '
          'arrive in a moment')));
    } catch (e) {
      messenger.say(problem(e));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  Future<void> _play(List<Found> rows, Found? first) async {
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    final picked = first ?? (rows.isEmpty ? null : rows.first);
    if (picked == null) return;
    try {
      final track = await app.api.addFound(picked);
      await app.playTrackNow(track);
      if (mounted && !track.isReady) {
        messenger.say(snack(Text('Fetching "${picked.title}" from '
            '${placeNames[picked.place] ?? picked.place} — it plays as soon as it '
            'is here')));
      }
    } catch (e) {
      messenger.say(problem(e));
    }
  }

  Future<void> _add(Found row, String mode) async {
    final app = context.read<AppState>();
    final messenger = ScaffoldMessenger.of(context);
    try {
      final track = await app.api.addFound(row);
      await app.addTrack(track, mode: mode);
      if (mounted) saidAdded(context, row);
    } catch (e) {
      messenger.say(problem(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return PlayerScaffold(
      appBar: AppBar(title: Text(widget.name ?? 'Playlist')),
      body: FutureBuilder<FoundPlaylist>(
        future: _future,
        builder: (context, snap) {
          if (snap.hasError) return ErrorRetry(error: snap.error!, onRetry: _reload);
          if (!snap.hasData) return const SongsComing(rows: 8);
          final list = snap.data!;
          return ListView(
            padding: EdgeInsets.fromLTRB(0, 8, 0, bottomForPlayer(context)),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    ClipRRect(
                      borderRadius: BorderRadius.circular(4),
                      child: list.coverUrl != null
                          ? Artwork(url: list.coverUrl, size: 96, radius: 4, small: false)
                          : PrintedSleeve(
                              seed: PrintedSleeve.seedOf(list.name),
                              title: list.name,
                              size: 96),
                    ),
                    const SizedBox(width: 14),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Kicker('Playlist · ${serviceLabel(list.provider)}'),
                          Text(list.name.toUpperCase(),
                              style: Mag.headline(26, color: scheme.onSurface)
                                  .copyWith(height: 0.98)),
                          const SizedBox(height: 4),
                          Text(
                            [
                              if (list.owner != null) 'by ${list.owner}',
                              '${list.tracks.length} songs',
                              if (list.isSaved) 'saved',
                            ].join(' · ').toUpperCase(),
                            style: Mag.typewriter(11,
                                color: scheme.onSurfaceVariant, bold: true),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    PressButton(
                      label: 'Play',
                      loud: true,
                      onTap: list.tracks.isEmpty
                          ? null
                          : () => _play(list.tracks, null),
                    ),
                    if (list.isSaved) ...[
                      PressButton(
                        label: 'Open my copy',
                        onTap: () => Navigator.of(context).push(MaterialPageRoute(
                            builder: (_) => PlaylistPage(
                                playlistId: list.savedId!, name: list.name))),
                      ),
                      PressButton(
                        label: _working ? '…' : 'Refresh from original',
                        onTap: _working ? null : () => _refresh(list),
                      ),
                    ] else
                      PressButton(
                        label: _saving
                            ? 'Saving…'
                            : _working
                                ? '…'
                                : 'Save a copy',
                        onTap: _working || _saving ? null : () => _save(list),
                      ),
                    if (list.url != null)
                      PressButton(
                        label: 'Open on ${serviceLabel(list.provider)}',
                        onTap: () => launchUrl(Uri.parse(list.url!),
                            mode: LaunchMode.externalApplication),
                      ),
                  ],
                ),
              ),
              if (list.isSaved)
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
                  child: Text(
                    'Your copy follows this playlist. Refresh it to take in what '
                    'has changed here since${list.savedAt == null ? ' it was saved' : ' ${_ago(list.savedAt!)}'}.',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              if (list.tracks.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(24),
                  child: Text('Nothing on this playlist can be played here.'),
                ),
              for (final t in list.tracks)
                FoundRow(
                  found: t,
                  onTap: () => _play(list.tracks, t),
                  onAdd: () => _add(t, 'end'),
                  onPlayNext: () => _add(t, 'next'),
                ),
            ],
          );
        },
      ),
    );
  }

  static String _ago(DateTime at) {
    final d = DateTime.now().difference(at.toLocal());
    if (d.inMinutes < 2) return 'a moment ago';
    if (d.inHours < 1) return '${d.inMinutes} minutes ago';
    if (d.inDays < 1) return '${d.inHours} hours ago';
    if (d.inDays == 1) return 'yesterday';
    return '${d.inDays} days ago';
  }
}
