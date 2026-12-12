import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:path_provider/path_provider.dart';

import 'connection.dart';

/// The house's answers about a song, kept on the device for as long as it says they
/// hold.
///
/// A song's shape for the seek bar, its beats, the show's pulse and its lyrics were
/// asked for again every time the app was opened. The server says how long each answer
/// holds — the shape and the pulse of a song in parts for a year (`immutable`), the
/// structure for ten minutes, lyrics for a week — and a browser has always kept them for
/// that long. package:http keeps nothing, so on a phone every one of them came down the
/// wire again, every session. This keeps them the way a browser would: by the server's
/// own Cache-Control, on disk, and only answers that arrived whole (200).
///
/// Nothing here on the web, where the browser already does it.
class KeptAnswers {
  KeptAnswers._();

  static Directory? _dir;
  static bool _opening = false;
  static int _writes = 0;

  /// Small answers — a few kilobytes to a few hundred — so a few thousand songs' worth.
  static const int maxBytes = 48 * 1024 * 1024;

  static bool get supported => !kIsWeb;

  static Future<void> open() async {
    if (!supported || _dir != null || _opening) return;
    _opening = true;
    try {
      final base = await getApplicationSupportDirectory();
      final dir = Directory('${base.path}/answers');
      await dir.create(recursive: true);
      _dir = dir;
      unawaited(_prune());
    } catch (_) {
      // No filesystem: everything is asked over the wire, as before.
    } finally {
      _opening = false;
    }
  }

  /// How long the server said [cacheControl]'s answer holds. Null: not to be kept.
  @visibleForTesting
  static Duration? holdsFor(String? cacheControl) {
    if (cacheControl == null) return null;
    final c = cacheControl.toLowerCase();
    if (c.contains('no-store') || c.contains('no-cache')) return null;
    final m = RegExp(r'max-age=(\d+)').firstMatch(c);
    if (m == null) return null;
    final s = int.tryParse(m.group(1)!) ?? 0;
    return s <= 0 ? null : Duration(seconds: s);
  }

  /// The name an answer is filed under: its path and query, without the signed key,
  /// which changes every session.
  @visibleForTesting
  static String keyFor(Uri uri) {
    final q = uri.queryParameters.entries.where((e) => e.key != 'k').toList()
      ..sort((a, b) => a.key.compareTo(b.key));
    final raw = [uri.path, for (final e in q) '${e.key}=${e.value}'].join('&');
    return raw.replaceAll(RegExp(r'[^A-Za-z0-9]+'), '_');
  }

  /// GET [uri]: off the disk while the kept answer holds, otherwise from the server —
  /// kept for next time if the server says it may be.
  static Future<http.Response> get(Uri uri, {Map<String, String>? headers}) async {
    // Opened when the app starts. Not waited for here: a store that is still opening
    // (or never will, in a test) is the wire, as it always was.
    if (_dir == null) unawaited(open());
    final dir = _dir;
    final file = dir == null ? null : File('${dir.path}/${keyFor(uri)}');
    if (file != null) {
      final kept = await _read(file);
      if (kept != null) return http.Response.bytes(kept, 200, request: http.Request('GET', uri));
    }
    final r = await net.get(uri, headers: headers);
    final holds = holdsFor(r.headers['cache-control']);
    if (file != null && r.statusCode == 200 && holds != null && r.bodyBytes.isNotEmpty) {
      unawaited(_write(file, r.bodyBytes, DateTime.now().add(holds)));
    }
    return r;
  }

  /// The file is the moment it stops holding (milliseconds since the epoch, eight
  /// bytes) and then the answer.
  static Future<Uint8List?> _read(File file) async {
    try {
      if (!await file.exists()) return null;
      final all = await file.readAsBytes();
      if (all.length < 8) return null;
      final until = ByteData.sublistView(all, 0, 8).getInt64(0);
      if (DateTime.now().millisecondsSinceEpoch >= until) {
        unawaited(file.delete().then((_) {}, onError: (_) {}));
        return null;
      }
      return Uint8List.sublistView(all, 8);
    } catch (_) {
      return null;
    }
  }

  static Future<void> _write(File file, Uint8List body, DateTime until) async {
    try {
      final out = Uint8List(8 + body.length);
      ByteData.sublistView(out, 0, 8).setInt64(0, until.millisecondsSinceEpoch);
      out.setRange(8, out.length, body);
      final part = File('${file.path}.part');
      await part.writeAsBytes(out, flush: true);
      await part.rename(file.path);
      if (++_writes % 200 == 0) await _prune();
    } catch (_) {}
  }

  /// Oldest first, until it is back under the cap.
  static Future<void> _prune() async {
    final dir = _dir;
    if (dir == null) return;
    try {
      final files = <(File, FileStat)>[];
      var total = 0;
      await for (final entry in dir.list()) {
        if (entry is! File) continue;
        final stat = await entry.stat();
        files.add((entry, stat));
        total += stat.size;
      }
      if (total <= maxBytes) return;
      files.sort((a, b) => a.$2.modified.compareTo(b.$2.modified));
      for (final (file, stat) in files) {
        if (total <= maxBytes * 0.8) break;
        total -= stat.size;
        await file.delete();
      }
    } catch (_) {}
  }

  static Future<void> forgetAll() async {
    final dir = _dir;
    if (dir == null) return;
    try {
      await dir.delete(recursive: true);
      await dir.create(recursive: true);
    } catch (_) {}
  }
}
