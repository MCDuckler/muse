// What the phone downloads, and what it does not have to: the lighter copy asked for on
// a metered connection, the name a streamed song is kept under, the house's answers kept
// for as long as it says, and a playback log that sends only what is new.
import 'package:flutter_test/flutter_test.dart';
import 'package:muse/src/api/client.dart';
import 'package:muse/src/api/kept_answers.dart';
import 'package:muse/src/api/models.dart';
import 'package:muse/src/state/network_cost.dart';
import 'package:muse/src/state/playback_log.dart';
import 'package:muse/src/state/player.dart';
import 'package:shared_preferences/shared_preferences.dart';

Track _track({String? audioVersion, int? bytes}) => Track(
      id: 7,
      title: 'Song',
      artists: const ['Someone'],
      state: 'ready',
      source: 'youtube',
      streamPath: '/tracks/7/stream',
      audioVersion: audioVersion,
      bytes: bytes,
    );

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('the lighter copy', () {
    test('is asked for in the stream address only when wanted', () {
      final api = ApiClient(baseUrl: 'https://box');
      expect(api.streamUrl(_track()), 'https://box/tracks/7/stream');
      expect(api.streamUrl(_track(), saver: true), 'https://box/tracks/7/stream?q=saver');
    });

    test('follows the connection only where the setting says so', () async {
      final cost = NetworkCost.instance;
      cost.askOverride = () async => true;
      await cost.check(force: true);
      expect(cost.metered, isTrue);
      cost.quality = StreamQuality.saverOnMetered;
      expect(cost.saverNow, isTrue);
      cost.quality = StreamQuality.normal;
      expect(cost.saverNow, isFalse);
      cost.askOverride = () async => false;
      await cost.check(force: true);
      cost.quality = StreamQuality.saverOnMetered;
      expect(cost.saverNow, isFalse);
      cost.quality = StreamQuality.saver;
      expect(cost.saverNow, isTrue);
    });

    test('downloads wait for Wi-Fi only on a metered connection, and only if asked', () async {
      final cost = NetworkCost.instance;
      cost.askOverride = () async => true;
      await cost.check(force: true);
      cost.downloadOnWifiOnly = true;
      expect(cost.holdDownloads, isTrue);
      cost.downloadOnWifiOnly = false;
      expect(cost.holdDownloads, isFalse);
      cost.askOverride = null;
    });
  });

  group('a streamed song is kept', () {
    test('under its file and its copy, not under the signed address', () {
      expect(PlayerService.cacheKeyFor(_track(audioVersion: 'abc123'), saver: false),
          'track-7-abc123-full');
      expect(PlayerService.cacheKeyFor(_track(audioVersion: 'abc123'), saver: true),
          'track-7-abc123-saver');
      // A server from before audio_version: the size tells one file from the next.
      expect(PlayerService.cacheKeyFor(_track(bytes: 4096), saver: false),
          'track-7-b4096-full');
    });

    test('not at all when nothing tells this file from the next', () {
      expect(PlayerService.cacheKeyFor(_track(), saver: false), isNull);
    });
  });

  group("the house's answers", () {
    test('are kept as long as the server says, and not when it says not to', () {
      expect(KeptAnswers.holdsFor('private, max-age=31536000, immutable'),
          const Duration(days: 365));
      expect(KeptAnswers.holdsFor('private, max-age=600'), const Duration(minutes: 10));
      expect(KeptAnswers.holdsFor('no-store'), isNull);
      expect(KeptAnswers.holdsFor('public, no-cache'), isNull);
      expect(KeptAnswers.holdsFor(null), isNull);
    });

    test('are filed without the signing key, which changes every session', () {
      final a = KeptAnswers.keyFor(Uri.parse('https://box/tracks/7/peaks?slices=400&k=one'));
      final b = KeptAnswers.keyFor(Uri.parse('https://box/tracks/7/peaks?k=two&slices=400'));
      expect(a, b);
      expect(a, isNot(KeptAnswers.keyFor(Uri.parse('https://box/tracks/7/peaks?slices=800'))));
    });
  });

  test('the playback log sends everything once, then only what is new', () async {
    SharedPreferences.setMockInitialValues({});
    PlaybackLog.note('first');
    for (var i = 0; i < 30; i++) {
      PlaybackLog.note('old $i');
    }
    expect(PlaybackLog.unsent.where((l) => l.endsWith('first')), hasLength(1));
    PlaybackLog.markSent(PlaybackLog.mark);
    expect(PlaybackLog.unsent, isEmpty, reason: 'nothing happened since');
    for (var i = 0; i < 5; i++) {
      PlaybackLog.note('new $i');
    }
    final unsent = PlaybackLog.unsent;
    expect(unsent.last, endsWith('new 4'));
    expect(unsent, hasLength(5 + PlaybackLog.context),
        reason: 'what is new, and a few lines before it to read it by');
    expect(unsent.any((l) => l.endsWith('first')), isFalse,
        reason: 'what was sent stays sent');
  });
}
