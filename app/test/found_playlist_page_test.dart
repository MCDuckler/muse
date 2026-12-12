// Somebody else's playlist, found in a search: opened, saved as a copy, refreshed.
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:provider/provider.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:muse/src/api/client.dart';
import 'package:muse/src/api/connection.dart';
import 'package:muse/src/api/models.dart';
import 'package:muse/src/state/app_state.dart';
import 'package:muse/src/state/selection.dart';
import 'package:muse/src/ui/found_playlist_page.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late AppState app;
  final asked = <String>[];
  Map<String, dynamic>? saved;

  Map<String, dynamic> listing() => {
        'provider': 'youtube',
        'remote_id': 'PLlate',
        'name': 'Late Night',
        'owner': 'dj',
        'image': 'https://lh3.googleusercontent.com/x',
        'cover_url': '/art/remote?u=x',
        'url': 'https://music.youtube.com/playlist?list=PLlate',
        'saved': saved,
        'tracks': [
          {'kind': 'song', 'place': 'ytmusic', 'id': 'vidA', 'title': 'First Song', 'subtitle': 'One'},
          {'kind': 'song', 'place': 'ytmusic', 'id': 'vidB', 'title': 'Second Song', 'subtitle': 'Two', 'known': true},
        ],
      };

  setUp(() {
    asked.clear();
    saved = null;
    SharedPreferences.setMockInitialValues({});
    useThisClientInstead(MockClient((request) async {
      asked.add('${request.method} ${request.url.path}');
      final Object body = switch (request.url.path) {
        '/linked/youtube/playlist' => listing(),
        '/linked/youtube/sync' => {'queued': ['PLlate']},
        '/linked/playlists/7/resync' => {'queued': 7},
        _ => <String, dynamic>{},
      };
      return http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json'});
    }));
    app = AppState()..api = (ApiClient(baseUrl: 'http://example.invalid')..token = 'x');
  });

  tearDown(() => useThisClientInstead(http.Client()));

  Future<void> show(WidgetTester tester) async {
    tester.view.physicalSize = const Size(420, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MultiProvider(
      providers: [
        ChangeNotifierProvider<AppState>.value(value: app),
        ChangeNotifierProvider(create: (_) => Selection()),
      ],
      child: const MaterialApp(
          home: Scaffold(
              body: FoundPlaylistPage(
                  provider: 'youtube', remoteId: 'PLlate', name: 'Late Night'))),
    ));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
  }

  testWidgets('a found playlist shows its songs and can be saved as a copy', (tester) async {
    await show(tester);
    expect(tester.takeException(), isNull);
    expect(find.text('LATE NIGHT'), findsOneWidget);
    expect(find.text('First Song'), findsOneWidget);
    expect(find.text('Second Song'), findsOneWidget);
    await tester.tap(find.text('SAVE A COPY'));
    await tester.pump();
    expect(asked, contains('POST /linked/youtube/sync'));
    expect(find.text('SAVING…'), findsOneWidget);
    // The page asks again for the copy, and once it is there it says so.
    saved = {'id': 7, 'last_synced_at': DateTime.now().toIso8601String(), 'items': 2};
    await tester.pump(const Duration(seconds: 3));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('REFRESH FROM ORIGINAL'), findsOneWidget);
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('a saved copy is refreshed from the original', (tester) async {
    saved = {'id': 7, 'last_synced_at': null, 'items': 2};
    await show(tester);
    expect(find.text('OPEN MY COPY'), findsOneWidget);
    await tester.tap(find.text('REFRESH FROM ORIGINAL'));
    await tester.pump();
    expect(asked, contains('POST /linked/playlists/7/resync'));
    await tester.pump(const Duration(seconds: 5));
  });

  test('a playlist row from another service is told apart from one of yours', () {
    final remote = Found.fromJson({
      'kind': 'playlist', 'place': 'soundcloud', 'id': 'dj/sets/late',
      'title': 'Late', 'subtitle': 'Playlist', 'provider': 'soundcloud', 'playlist_id': 3,
    });
    expect(remote.isRemotePlaylist, isTrue);
    expect(remote.playlistId, 3);
    final mine = Found.fromJson(
        {'kind': 'playlist', 'place': 'library', 'id': '3', 'title': 'Mine', 'subtitle': ''});
    expect(mine.isRemotePlaylist, isFalse);
  });
}
