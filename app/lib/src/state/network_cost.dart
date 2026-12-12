import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'network_cost_none.dart' if (dart.library.io) 'network_cost_io.dart' as sniff;

/// How songs are streamed: as they are kept, or as a lighter copy (server/muse/lighter.py).
enum StreamQuality {
  /// Always as kept.
  normal,

  /// The lighter copy on mobile data and other metered connections; as kept on Wi-Fi.
  saverOnMetered,

  /// The lighter copy everywhere.
  saver;

  String get label => switch (this) {
        StreamQuality.normal => 'Normal',
        StreamQuality.saverOnMetered => 'Data saver on mobile data',
        StreamQuality.saver => 'Always data saver',
      };

  String get detail => switch (this) {
        StreamQuality.normal => 'Every song as it is kept, on any connection',
        StreamQuality.saverOnMetered =>
          'A lighter copy (96 kbps) on mobile data, full quality on Wi-Fi',
        StreamQuality.saver => 'A lighter copy (96 kbps) on every connection',
      };
}

/// What a connection costs, and what the app does about it.
///
/// Everything the phone downloads used to go the same way on a data plan as on Wi-Fi:
/// songs at full rate, songs kept for the flight, a whole queue's covers at once. This
/// is the one place that knows whether the connection is metered — Android's own
/// answer where there is one, the interface names on an iPhone, never on a desk or in a
/// browser — and the person's choices about it.
class NetworkCost extends ChangeNotifier {
  NetworkCost._();

  static final NetworkCost instance = NetworkCost._();

  static const _kQuality = 'muse.data.streamQuality';
  static const _kWifiOnly = 'muse.data.downloadOnWifiOnly';
  static const _kSongCache = 'muse.data.keepStreamed';

  StreamQuality quality = StreamQuality.saverOnMetered;

  /// Songs kept for no signal wait for Wi-Fi.
  bool downloadOnWifiOnly = true;

  /// Songs streamed on this phone are kept, a gigabyte's worth, so playing one again
  /// costs nothing (see third_party/just_audio/WETOWL.md). Android only.
  bool keepStreamed = true;

  /// Whether this platform can keep what it streams.
  static bool get canKeepStreamed =>
      !kIsWeb && defaultTargetPlatform == TargetPlatform.android;

  /// Whether this platform can tell a metered connection at all.
  static bool get canTell =>
      !kIsWeb &&
      (defaultTargetPlatform == TargetPlatform.android ||
          defaultTargetPlatform == TargetPlatform.iOS);

  /// The last answer: is the connection metered.
  bool metered = false;

  DateTime? _askedAt;
  Future<bool>? _asking;
  bool _loaded = false;

  /// For tests: an answer of their own instead of the system's.
  @visibleForTesting
  Future<bool> Function()? askOverride;

  Future<void> load() async {
    if (_loaded) return;
    _loaded = true;
    final prefs = await SharedPreferences.getInstance();
    final q = prefs.getString(_kQuality);
    quality = StreamQuality.values.firstWhere((v) => v.name == q,
        orElse: () => StreamQuality.saverOnMetered);
    downloadOnWifiOnly = prefs.getBool(_kWifiOnly) ?? true;
    keepStreamed = prefs.getBool(_kSongCache) ?? true;
    notifyListeners();
    unawaited(check(force: true));
  }

  Future<void> set({StreamQuality? quality, bool? downloadOnWifiOnly, bool? keepStreamed}) async {
    final prefs = await SharedPreferences.getInstance();
    if (quality != null) {
      this.quality = quality;
      await prefs.setString(_kQuality, quality.name);
    }
    if (downloadOnWifiOnly != null) {
      this.downloadOnWifiOnly = downloadOnWifiOnly;
      await prefs.setBool(_kWifiOnly, downloadOnWifiOnly);
    }
    if (keepStreamed != null) {
      this.keepStreamed = keepStreamed;
      await prefs.setBool(_kSongCache, keepStreamed);
    }
    notifyListeners();
  }

  /// Whether a song about to be streamed should be the lighter copy.
  bool get saverNow => switch (quality) {
        StreamQuality.normal => false,
        StreamQuality.saver => true,
        StreamQuality.saverOnMetered => metered,
      };

  /// Whether a download that can wait should wait now.
  bool get holdDownloads => downloadOnWifiOnly && metered;

  /// Ask again whether the connection is metered — at most every ten seconds, which is
  /// often enough to notice walking out of the house between two songs.
  Future<bool> check({bool force = false}) {
    final at = _askedAt;
    if (!force && at != null && DateTime.now().difference(at) < const Duration(seconds: 10)) {
      return Future.value(metered);
    }
    return _asking ??= _ask().whenComplete(() => _asking = null);
  }

  Future<bool> _ask() async {
    _askedAt = DateTime.now();
    bool now;
    try {
      final override = askOverride;
      if (override != null) {
        now = await override();
      } else if (!canTell) {
        now = false;
      } else if (defaultTargetPlatform == TargetPlatform.android) {
        now = await const MethodChannel('muse/network').invokeMethod<bool>('metered') ?? false;
      } else {
        now = await sniff.onCellular();
      }
    } catch (_) {
      now = metered;                  // no answer: keep the last one
    }
    if (now != metered) {
      metered = now;
      notifyListeners();
    }
    return now;
  }
}
