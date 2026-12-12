import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'redact.dart';

/// A short written record of what the audio engine did, kept across restarts.
///
/// "It stops after a while when I am not looking at it" is not a bug report anybody
/// can act on, and it is not one anybody can watch happen either — the interesting
/// minute is always the one where the screen is off and the debugger is not attached.
/// So the app writes down what happened instead.
///
/// Kept on disk, which is the point: if the log picks up again with "app started" and
/// no goodbye before it, the process was killed by the system — a different fault with
/// a different fix from an engine that stopped on its own and said so.
class PlaybackLog {
  static const _key = 'muse.playbackLog';
  static const _max = 240;

  static final List<String> _lines = [];
  static Timer? _flush;
  static bool _loaded = false;

  static List<String> get lines => List.unmodifiable(_lines);

  /// How many notes had been made when the log was last sent up. Null before the first
  /// send of a run, which carries everything — the lines kept from last time included,
  /// since "it stopped while nobody was looking" is usually in those.
  static int? _sentAt;

  /// What to send up now: the lines since the last send, with [context] before them so
  /// a report still reads on its own. Empty when nothing new has been written: coming
  /// back to the app with nothing to say used to send the same 240 lines again.
  static List<String> get unsent {
    final at = _sentAt;
    if (at == null) return lines;
    final fresh = _noted - at;
    if (fresh <= 0) return const [];
    final from = (_lines.length - fresh - context).clamp(0, _lines.length);
    return List.unmodifiable(_lines.sublist(from));
  }

  static const context = 12;

  /// Where the log is now, to hand to [markSent] once what [unsent] gave has arrived.
  static int get mark => _noted;

  /// The lines up to [at] arrived.
  static void markSent(int at) => _sentAt = at;

  static Future<void> load() async {
    if (_loaded) return;
    _loaded = true;
    try {
      final prefs = await SharedPreferences.getInstance();
      // In front of whatever has already been written this run, not after it.
      //
      // The first thing this app notes is whether background audio started, and it
      // notes it before this ever runs — so appending the stored lines put that line
      // at the head of the buffer, where the trim takes from. The one line that said
      // whether the whole background-playback mechanism was installed was therefore
      // the first line thrown away, every single time.
      _lines.insertAll(0, prefs.getStringList(_key) ?? const []);
    } catch (_) {
      // A log we cannot read is not worth failing to start over.
    }
  }

  /// What the booth says about itself: printed everywhere, and written down here on a
  /// phone or a tablet, where nothing else keeps what is printed. A desk has its log
  /// file (app_log.dart) and would only have it twice. On an iPad a mix that went
  /// silent or jumped left nothing behind but the summary line at its end — the jumps,
  /// the decks that stopped, the records that would not start were all printed to a
  /// console nobody was reading.
  static void booth(String what) {
    debugPrint(what);
    if (!kIsWeb &&
        (defaultTargetPlatform == TargetPlatform.iOS ||
            defaultTargetPlatform == TargetPlatform.android)) {
      note(what);
    }
  }

  /// One thing that happened. Timestamped here rather than by the reader, because the
  /// gaps between entries are most of what the log is for.
  static void note(String what) {
    final now = DateTime.now();
    String two(int v) => v.toString().padLeft(2, '0');
    _lines.add('${two(now.hour)}:${two(now.minute)}:${two(now.second)} ${redact(what)}');
    _noted++;
    while (_lines.length > _max) {
      _lines.removeAt(0);
    }
    // Batched: a state change can arrive several times a second, and writing the whole
    // list to disk each time would be its own reason for the audio to stutter.
    _flush ??= Timer(const Duration(seconds: 3), () {
      _flush = null;
      unawaited(_save());
    });
  }

  /// Something the player *caught* — and therefore something the log would otherwise
  /// never hear about.
  ///
  /// A caught exception never reaches FlutterError.onError, so nothing writes it down:
  /// it was put on the screen, cleared by the next track, and gone. Which is how a
  /// range error during ordinary playback on a phone stayed unfindable — the one place
  /// it was ever written was a label somebody had to read before it changed.
  ///
  /// The top frames of the stack, not the whole of it: what is wanted is the file and
  /// the line, and the rest is a hundred frames of the framework's own machinery that
  /// would push everything else out of a log that keeps [_max] lines.
  /// How many lines have been noted, and what the last fault was and when — so that
  /// "the same one again" means *immediately* again and nothing else.
  static int _noted = 0;
  static String? _lastFault;
  static int _lastFaultAt = -1;

  static void noteError(String where, Object e, [StackTrace? stack]) {
    // One fault is often caught twice on its way up — the load reports it, and so does
    // the move that asked for the load. The same exception again with nothing noted in
    // between gets a line rather than another eight frames: the log keeps [_max] lines
    // and the context around a fault is worth more than the stack twice.
    //
    // Only with nothing in between. A fault that comes back an hour later is a second
    // occurrence and gets its own stack — the bug this exists for is intermittent, and
    // deduplicating on the message alone would have thrown away every stack but the first.
    final message = '$e';
    if (message == _lastFault && _noted == _lastFaultAt) {
      note('PLAYER FAULT in $where: as above');
      _lastFaultAt = _noted;
      return;
    }
    _lastFault = message;
    note('PLAYER FAULT in $where: $message');
    if (stack == null) {
      _lastFaultAt = _noted;
      return;
    }
    final frames = stack.toString().split('\n')
        .map((f) => f.trim())
        .where((f) => f.isNotEmpty)
        .take(8);
    for (final f in frames) {
      note('    $f');
    }
    _lastFaultAt = _noted;
  }

  /// Errors Flutter itself caught — a build, a layout, a paint — which on a desk go
  /// to the log file and on a phone went nowhere at all.
  ///
  /// Capped, hard, and by distinct message. A framework error is usually thrown from
  /// a build, and a build that throws throws again on the very next frame: recording
  /// each one would be sixty lines a second into a log that keeps [_max] of them, and
  /// the fault would push out the minute around it that makes it readable. What is
  /// worth having is each *different* error once, with the frames that name it.
  static const _mostFrameworkFaults = 6;
  static final _frameworkSeen = <String>{};

  static void noteFrameworkError(Object e, StackTrace? stack) {
    final message = '$e'.split('\n').first;
    if (_frameworkSeen.length >= _mostFrameworkFaults || !_frameworkSeen.add(message)) {
      return;
    }
    noteError('what Flutter was drawing', e, stack);
  }

  /// Written to the disk now rather than in three seconds' time.
  ///
  /// The batching is right everywhere but one place: an app that is about to call
  /// exit(0) so a new build can replace it has no three seconds, and what it was
  /// writing down is exactly the thing somebody will want afterwards.
  static Future<void> flushNow() async {
    _flush?.cancel();
    _flush = null;
    await _save();
  }

  static Future<void> _save() async {
    try {
      final prefs = await SharedPreferences.getInstance();
      await prefs.setStringList(_key, _lines);
    } catch (_) {
      // Best effort.
    }
  }

  static Future<void> clear() async {
    _lines.clear();
    await _save();
  }

  static String get text => _lines.join('\n');

  /// Whether the things that keep music playing in the background are there.
  ///
  /// Asked at the moment the app leaves the screen, which is the only moment the
  /// answer matters. See Health.kt for why this is a measurement and not another
  /// guess: the system's record of the last few kills says the app was *cached* at the
  /// time, and a process running a foreground service cannot be.
  static Future<void> checkTheService() async {
    if (kIsWeb || defaultTargetPlatform != TargetPlatform.android) return;
    // What the media session thinks is asked on the other side of the channel now —
    // see Health.audioService.
    //
    // It used to be read here, from AudioService.playbackState, and that number was
    // worthless: it is the deprecated compatibility switcher, which nothing fills in
    // unless the app was started through the deprecated AudioService.start. It sat
    // at idle whatever was playing and said MEDIA SESSION IDLE into every report for
    // days, which is a diagnostic that costs more than it gives.
    try {
      final said = await const MethodChannel('muse/health')
          .invokeMethod<String>('describe');
      if (said != null && said.isNotEmpty) note(said);
    } catch (_) {
      // Nothing to say.
    }
  }

  /// What Android says about how the app stopped running last time.
  ///
  /// Three rounds of "the music stops when I leave the app" have been answered with
  /// guesses, because the interesting minute is the one with the screen off. The system
  /// has been keeping the answer the whole time — it records why it kills a process —
  /// and "it was reclaimed for memory" and "it crashed" and "something force-stopped
  /// it" are three faults with three different fixes, only one of which is ours.
  static Future<void> askWhyItDied() async {
    if (kIsWeb || defaultTargetPlatform != TargetPlatform.android) return;
    try {
      final said = await const MethodChannel('muse/lastexit')
          .invokeMethod<String>('describe');
      if (said != null && said.isNotEmpty) note(said);
    } catch (_) {
      // Older Android, or nothing recorded. Not worth a word.
    }
  }
}
