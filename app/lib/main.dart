import 'src/ui/booth_page.dart' show ResumeBooth;
import 'src/ui/window_mode.dart';
import 'src/ui/booth/board/board_window.dart';
import 'src/ui/show/stage_window.dart';
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart'
    show LicenseEntryWithLineBreaks, LicenseRegistry, TargetPlatform, defaultTargetPlatform, kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/services.dart';
import 'package:audio_service/audio_service.dart';
import 'package:just_audio_background/just_audio_background.dart';
import 'package:just_audio_media_kit/just_audio_media_kit.dart';
import 'package:just_audio_platform_interface/just_audio_platform_interface.dart';
import 'package:provider/provider.dart';

import 'src/state/app_log.dart';
import 'src/state/app_state.dart';
import 'src/state/booth/deck_router.dart';
import 'src/state/selection.dart';
import 'src/state/frame_watch.dart';
import 'src/state/playback_log.dart';
import 'src/state/car.dart';
import 'src/state/player.dart';
import 'src/state/power_saving.dart';
import 'src/ui/search_page.dart' show searchWanted;
import 'src/ui/command_palette.dart';
import 'src/ui/home_page.dart';
import 'src/ui/loading.dart';
import 'src/ui/login_page.dart';
import 'src/ui/theme.dart';
import 'src/ui/tray.dart';
import 'src/ui/page_colour.dart';
import 'src/ui/widths.dart';
import 'src/ui/not_connected.dart' show noSoundBecause;
import 'src/ui/reactions.dart';

/// Exposed for the integration test: the player lives behind a stream, and a test
/// driving real widgets needs a way to read what it actually did.
AppState? debugAppState;

/// Whether there is a media session for the car to browse: only once the background
/// wrapper is in place, which a desk and a browser never have.
bool carReady = false;
PlayerSnapshot? debugPlayerSnapshot() => debugAppState?.player?.last;

/// Raw engine state, for diagnosing a headless run where audio silently does nothing.
String debugEngineState() {
  final p = debugAppState?.player?.raw;
  if (p == null) return 'no player';
  return 'processing=${p.processingState} playing=${p.playing} '
      'volume=${p.volume} duration=${p.duration} position=${p.position}';
}

/// A window on a computer, rather than a phone or a browser tab.
bool get onADesk =>
    !kIsWeb &&
    (defaultTargetPlatform == TargetPlatform.linux ||
        defaultTargetPlatform == TargetPlatform.windows ||
        defaultTargetPlatform == TargetPlatform.macOS);

Future<void> main([List<String> args = const []]) async {
  WidgetsFlutterBinding.ensureInitialized();
  // Started as the board's own window (see board_window.dart): nothing of the app
  // but that — no login, no player, no tray, no fetcher.
  final boardUrl = boardWindowUrl(args);
  if (boardUrl != null) {
    await readyTheBoardWindow();
    runApp(BoardWindowApp(url: boardUrl));
    return;
  }
  // Or as the stage's window (see show/stage_window.dart): the show and nothing else.
  if (wantsStageWindow(args)) {
    await readyTheStageWindow(args);
    runApp(StageWindowApp(args: args));
    return;
  }
  // How long the frames are taking, on the machine they are slow on: see
  // frame_watch.dart. Receiving them costs nothing and it is the only way anything
  // here finds out whether a slow phone is slow in Dart or on the GPU.
  FrameWatch.watch();
  // What the app says, kept in a file on a desk: see app_log.dart.
  unawaited(startAppLog());
  // And on a phone, where there is no log file, the same errors into the playback log
  // — which survives a restart and is handed to the server when the app comes back to
  // the front. An error Flutter catches during a build never reaches any of the
  // player's own handlers, so without this the only record of one on an iPhone was
  // whatever the screen happened to show at the time. See PlaybackLog.noteFrameworkError
  // for why it is capped.
  final wasOnError = FlutterError.onError;
  FlutterError.onError = (details) {
    // A picture that would not arrive is not a fault in the app.
    //
    // Fetching a cover fails whenever the phone's connection does, and the loader has
    // to throw when it does — an image provider that completes with nothing leaves the
    // widget waiting for ever. Flutter reports that throw here like any other, and it
    // filled the log with "no artwork at ..." for two covers that were perfectly fine
    // on the server. It is still written down, quietly, because a cover that never
    // arrives at all is worth knowing about; it is not called a fault.
    if (details.library == 'image resource service') {
      PlaybackLog.note('artwork did not arrive: ${'${details.exception}'.split('\n').first}');
    } else {
      PlaybackLog.noteFrameworkError(details.exception, details.stack);
    }
    wasOnError?.call(details);
  };
  await windowMode.ready();
  _fontLicences();

  // How much decoded artwork to keep, in a browser.
  //
  // Flutter's default is a hundred megabytes of decoded pictures, which is a sensible
  // number for an app that owns the device and a dangerous one inside a tab: Safari on
  // an iPhone gives a page a budget for everything — the pictures, the canvas, the
  // engine itself — and reloads the page out from under you when it is spent. A queue
  // of covers is worth far less than staying on screen.
  if (kIsWeb) {
    PaintingBinding.instance.imageCache
      ..maximumSizeBytes = 24 << 20
      ..maximumSize = 120;
  }
  // Lockscreen / notification controls and playback that survives the screen going off.
  //
  // Not on the web, where there is no lockscreen to control and where it actively
  // breaks playback: it wraps the audio platform, and on the web that wrapper accepts
  // every setAudioSource after the first and quietly does nothing with it. The element
  // keeps the first file it was ever given, so skipping moved the screen on while the
  // same song kept playing. Proved by hooking HTMLMediaElement: one src assignment for
  // the whole session, then nothing but repeated play() calls on it.
  // On a desk — Linux, Windows, a Mac — the engine is libmpv (just_audio has none of
  // its own on the first two; on a Mac it has AVPlayer, which the booth's filter chain
  // cannot be put on, so a Mac is a desk like the others), and there is no lockscreen
  // or foreground service to keep alive: the
  // background wrapper is a phone's, and its one rule — a single player, a MediaItem on
  // every source — buys nothing on a machine that does not suspend the app.
  if (onADesk) {
    JustAudioMediaKit.title = 'WetOwl';
    // The next song is handed to the engine ahead of time; this is what makes mpv open
    // it ahead of time too, so the step to it is as free as it is on a phone.
    JustAudioMediaKit.prefetchPlaylist = true;
    // Tempo as mpv's own speed, not media_kit's pitch mode. That mode sets a tempo by
    // replacing mpv's whole audio filter chain with a stretcher — and the booth's
    // kills and filter live in that chain. Each wiped the other: a bass kill put a
    // synced record back to its own tempo half way through a blend (measured: 1.04×
    // to 1.01×), and every tempo change took the kills away and rebuilt the chain with
    // a click. Nothing here shifts pitch, so nothing is lost. See DesktopMixer.
    JustAudioMediaKit.pitch = false;
    // mpv's volume is (volume / 100) cubed, which suits a slider and nothing else:
    // a loudness match of -6 dB told to it as a gain of 0.5 came out at -18 dB. So a
    // gain goes in as its cube root. See PlayerService.gainToVolume.
    PlayerService.gainToVolume = (g) => g <= 0 ? 0 : math.pow(g, 1 / 3).toDouble();
    try {
      JustAudioMediaKit.ensureInitialized(linux: true, windows: true, macOS: true);
      PlaybackLog.note('desktop audio ready (libmpv)');
      // And in the desk's own log file (app_log.dart), where a build machine's smoke
      // test reads it: the one line that says the engine is in the box and loads.
      debugPrint('desktop audio ready (libmpv)');
    } catch (e) {
      // libmpv is not on this machine. On Windows and a Mac it comes in the box; on
      // Linux it is the system's, and a system without it is a player that opens, shows the whole
      // library, and makes no sound — which has to be said, in the window, with what to
      // do about it, rather than being a crash before the first frame.
      noSoundBecause.value = defaultTargetPlatform == TargetPlatform.linux
          ? 'No sound yet: this computer has no libmpv. Install "mpv" with your '
              "package manager (pacman -S mpv, apt install libmpv2), then start WetOwl again."
          : 'No sound: the audio engine did not start ($e).';
      PlaybackLog.note('desktop audio NOT ready: $e');
      debugPrint('desktop audio NOT ready: $e');
    }
  }
  // An iPhone's or an iPad's booth: its two decks on libmpv, for the filter chain a desk
  // has, while the app's own player stays on AVPlayer. Before the background wrapper,
  // which wraps whatever it finds. See deck_router.dart.
  if (!kIsWeb && defaultTargetPlatform == TargetPlatform.iOS && await DeckRouter.wanted()) {
    // As on a desk, and for the same reason: media_kit's pitch mode replaces the whole
    // filter chain to set a tempo, and the booth's kills live in that chain.
    JustAudioMediaKit.pitch = false;
    DeckRouter.install();
    PlaybackLog.note(DeckRouter.active
        ? 'booth decks on libmpv'
        : 'booth decks on AVPlayer: libmpv did not start (${DeckRouter.failed})');
  }
  if (!kIsWeb && !onADesk) {
    try {
      await JustAudioBackground.init(
      androidNotificationChannelId: 'dev.muse.audio',
      androidNotificationChannelName: 'WetOwl',
      // The status bar draws a small icon as a stencil — it keeps the alpha and
      // throws the colours away — so it is given a white one cut from the app's own
      // icon rather than the full-colour launcher icon. A launcher icon up there is a
      // white blob at best, and on some builds a notification the system declines to
      // post at all: no notification is no foreground service, and no foreground
      // service is an app the system may freeze the moment it leaves the screen.
      androidNotificationIcon: 'drawable/ic_stat_wetowl',
      // The service stays in the foreground through a pause.
      //
      // Every moment the engine reports "stopped" used to tear the foreground state
      // down, and a process that is not running a foreground service is a cached one —
      // which Android is free to freeze the instant the app leaves the screen. The log
      // shows the engine flapping between stopped and playing a second apart while a
      // queue downloads, so the app was spending much of its time cached, and leaving
      // it during one of those windows froze it mid-song: no sound, and no Dart running
      // to notice or say so. The last kill recorded by the system agrees — it had the
      // app down as "cached" at the time.
      //
      // `ongoing` has to go with it: audio_service will not allow a notification that
      // cannot be dismissed on a service that is allowed to leave the foreground, and
      // between the two, staying alive matters more than being undismissable.
      androidNotificationOngoing: false,
      androidStopForegroundOnPause: false,
      // The car is told the tree's hints are meant. See CarBrowser.
      androidBrowsableRootExtras: CarBrowser.rootExtras,
      );
      carReady = true;
      // Written down because the one thing the logs could not say was whether this
      // worked. A wrapper that is not installed is a player with no media session
      // behind it: no notification, no foreground service, and a process the system
      // may freeze the moment the app leaves the screen.
      PlaybackLog.note(
          'background audio ready (${JustAudioPlatform.instance.runtimeType})');
      // Everything audio_service fails at after this point, written down.
      //
      // The state the app broadcasts reaches the Android service through a platform
      // call in a loop that swallows what it throws — into this stream, which nothing
      // was listening to. If those calls are failing, that is the whole of the
      // background-playback bug and it has been invisible the entire time; if they are
      // not, the fault is on the far side of them. Either answer is worth a line.
      AudioService.asyncError.listen(
          (e) => PlaybackLog.note('AUDIO SERVICE ERROR: $e'));
    } catch (e) {
      PlaybackLog.note('BACKGROUND AUDIO FAILED TO START: $e');
    }
  }
  PowerSaving.start();
  runApp(const MuseApp());
}

class MuseApp extends StatelessWidget {
  const MuseApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MultiProvider(
      providers: [
        ChangeNotifierProvider(create: (_) {
          final state = AppState();
          // Where this tab was opened, before anything has had a chance to navigate
          // away from it. On the phone there is no address to read and this is "/".
          state.arrivedAt(Uri.base.path);
          state.boot();
          debugAppState = state;
          // Android Auto, a watch, a head unit: the library as the media session's
          // browse tree, and the heart beside play and pause.
          if (carReady) CarBrowser.install(state);
          // On a desk, an icon in the tray: the window can be shut and the music go on.
          if (onADesk) unawaited(DeskTray.start(state));
          return state;
        }),
        // Picking several songs out of a list is its own small piece of state, and it
        // belongs to no one screen: the queue, a playlist and an album all use it.
        ChangeNotifierProvider(create: (_) => Selection()),
      ],
      // Watched, not read: changing the palette has to repaint the whole app, and the
      // app is what holds the theme.
      //
      // The palette and nothing else: the app state speaks several times a second
      // while music downloads, and none of that is a reason to build the app again.
      child: Selector<AppState, Palette>(
        selector: (_, app) => app.palette,
        builder: (context, palette, _) {
          // The strips the app does not draw — the clock at the top, the home bar at
          // the bottom — are painted by the system from the page's colour, so it has to
          // follow the palette rather than sit at whatever was compiled in.
          final dark = MediaQuery.platformBrightnessOf(context) == Brightness.dark;
          setPageColour(dark ? palette.groundDark : palette.groundLight);
          return MaterialApp(
        title: 'WetOwl',
        debugShowCheckedModeBanner: false,
        theme: MuseTheme.light(palette),
        darkTheme: MuseTheme.dark(palette),
        // A mouse gets a scrollbar and can drag a list about, which a finger has
        // never needed: on the web the app was a phone with no scrollbar, so a
        // library of twenty-two thousand songs was a scroll with no bottom and no
        // sense of where in it you were.
        scrollBehavior: const _DeskScrolling(),
        // Above the navigator, so the keys work on every route. They used to sit in
        // the home shell, and the player is a route pushed over it: open what is
        // playing and space stopped pausing it.
        //
        // Rows also sit closer together where there is a mouse: the extra height in
        // a list is room for a fingertip, and on a desk it is half a screen of
        // nothing.
        builder: (context, child) => PowerSavingScope(
          child: AppShortcuts(
          child: _AnyTap(
            child: Theme(
              // The very same theme object each time — see MuseTheme._built.
              data: Width.of(context) == Width.expanded
                  ? MuseTheme.compact(Theme.of(context))
                  : Theme.of(context),
              child: ReactionLayer(child: child ?? const SizedBox()),
            ),
          ),
          ),
        ),
        home: const _Root(),
          );
        },
      ),
    );
  }
}

/// How lists behave where there is a pointer.
class _DeskScrolling extends MaterialScrollBehavior {
  const _DeskScrolling();

  /// A trackpad and a finger drag a list; a mouse does not.
  ///
  /// Letting a mouse drag scrollables looked like a kindness and was not: a queue row
  /// picked up to be dragged somewhere else was as likely to scroll the list under it,
  /// and a word in a lyric could not be selected because the drag belonged to the
  /// scroll view. A mouse has a wheel, which is what it scrolls with.
  @override
  Set<PointerDeviceKind> get dragDevices => {
        PointerDeviceKind.touch,
        PointerDeviceKind.trackpad,
        PointerDeviceKind.stylus,
      };
}

/// Lets any tap stand in for the one the browser was waiting for.
///
/// A browser will not make a sound until someone has interacted with the page, so a
/// track that finishes downloading — or one that follows the track that just ended —
/// can be refused. The player says so instead of failing; this turns the next touch
/// anywhere in the app into permission, so it usually resolves itself before anyone
/// has to aim for the play button.
class _AnyTap extends StatelessWidget {
  const _AnyTap({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Listener(
      // Down, not up: the browser counts the whole gesture, and this way playback
      // starts on the press.
      onPointerDown: (_) {
        final player = context.read<AppState>().player;
        if (player != null && player.needsGesture) {
          unawaited(player.resumeAfterGesture());
        }
      },
      child: child,
    );
  }
}

/// Keyboard control, because the web build is the client most of the time and a
/// music player you cannot pause from the keyboard is annoying to live with.
class AppShortcuts extends StatelessWidget {
  const AppShortcuts({super.key, required this.child});
  final Widget child;

  /// True while a text field has focus.
  ///
  /// Checking `primaryFocus.context.widget` is not enough: the node that holds focus
  /// belongs to a Focus widget *inside* EditableText, so the type test never matched
  /// and every letter typed into the search box also triggered a shortcut — S toggled
  /// shuffle, N skipped the track, space paused the music.
  static bool get _isTyping {
    final ctx = FocusManager.instance.primaryFocus?.context;
    if (ctx == null) return false;
    var typing = false;
    ctx.visitAncestorElements((element) {
      if (element.widget is EditableText) {
        typing = true;
        return false;
      }
      return true;
    });
    return typing;
  }

  /// Every key that does something, and what it does.
  ///
  /// One list, read by the handler below and by the sheet that shows it: a shortcut
  /// nobody is told about is a shortcut nobody uses, and two lists would be one list
  /// and a lie.
  static List<(String, String)> get keys => [
        ('Space', 'Play or pause'),
        ('← / →', 'Back or forward ten seconds'),
        ('N / P', 'Next song, previous song'),
        ('S', 'Shuffle what is coming'),
        ('R', 'Repeat: off, all, one'),
        ('M', 'Mute'),
        ('/', 'Search'),
        ('Ctrl K', 'Jump to anything'),
        // Closing the window only puts it in the tray while the icon is up.
        if (WindowMode.can) ('F11', 'Full screen, and back'),
        if (DeskTray.up) ('Ctrl Q', 'Quit (closing the window keeps it playing)'),
        ('?', 'This list'),
      ];

  static KeyEventResult handle(AppState app, KeyEvent event) {
    final player = app.player;
    if (player == null || event is! KeyDownEvent) return KeyEventResult.ignored;

    // Never steal keys from a text field: space belongs to the search box.
    if (_isTyping) return KeyEventResult.ignored;

    switch (event.logicalKey) {
      case LogicalKeyboardKey.space:
      case LogicalKeyboardKey.mediaPlayPause:
        app.playPause();
      case LogicalKeyboardKey.arrowRight:
        player.nudge(const Duration(seconds: 10));
      case LogicalKeyboardKey.arrowLeft:
        player.nudge(const Duration(seconds: -10));
      case LogicalKeyboardKey.keyN:
      case LogicalKeyboardKey.mediaTrackNext:
        app.skipNext();
      case LogicalKeyboardKey.keyP:
      case LogicalKeyboardKey.mediaTrackPrevious:
        app.skipPrevious();
      case LogicalKeyboardKey.keyS:
        app.shuffleWhatIsComing();
      case LogicalKeyboardKey.keyR:
        app.cycleRepeat();
      case LogicalKeyboardKey.keyM:
        app.toggleMute();
      case LogicalKeyboardKey.slash:
        // Every app with a search box answers this key, and this one has a search
        // *tab*: go there first, then take the cursor.
        app.setHomeTab(Tabs.search);
        searchWanted.value++;
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
        autofocus: true,
        onKeyEvent: (node, event) {
          // The question mark is the one key that is about the keys themselves, so it
          // is handled here where there is a context to show a dialog with.
          if (event is KeyDownEvent &&
              !_isTyping &&
              (event.logicalKey == LogicalKeyboardKey.question ||
                  event.character == '?')) {
            showShortcuts(context);
            return KeyEventResult.handled;
          }
          // F11, or a Mac's ⌃⌘F: the window over the whole screen, and back — the
          // program's, from any page, typing or not: it is nobody's text key.
          if (event is KeyDownEvent &&
              WindowMode.can &&
              (event.logicalKey == LogicalKeyboardKey.f11 ||
                  (event.logicalKey == LogicalKeyboardKey.keyF &&
                      HardwareKeyboard.instance.isMetaPressed &&
                      HardwareKeyboard.instance.isControlPressed))) {
            unawaited(windowMode.toggleFullScreen());
            return KeyEventResult.handled;
          }
          // Ctrl-Q: the way out, while the window's close button only puts it in the
          // tray. Works while typing too, as quitting does everywhere.
          if (event is KeyDownEvent &&
              DeskTray.up &&
              event.logicalKey == LogicalKeyboardKey.keyQ &&
              (HardwareKeyboard.instance.isControlPressed ||
                  HardwareKeyboard.instance.isMetaPressed)) {
            unawaited(DeskTray.quit());
            return KeyEventResult.handled;
          }
          // Ctrl-K, or ⌘K: the one shortcut that works while typing, because it is
          // how you leave whatever you are typing in to go somewhere else.
          if (event is KeyDownEvent &&
              event.logicalKey == LogicalKeyboardKey.keyK &&
              (HardwareKeyboard.instance.isControlPressed ||
                  HardwareKeyboard.instance.isMetaPressed)) {
            showCommandPalette(context);
            return KeyEventResult.handled;
          }
          return handle(context.read<AppState>(), event);
        },
        child: child,
      );
}

/// What the keys do, for anybody who has not been told.
void showShortcuts(BuildContext context) {
  showDialog<void>(
    context: context,
    useRootNavigator: true,
    builder: (context) => AlertDialog(
      title: const Text('Keys'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final (key, what) in AppShortcuts.keys)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 4),
              child: Row(
                children: [
                  SizedBox(
                    width: 72,
                    child: Text(key,
                        style: Theme.of(context).textTheme.labelLarge?.copyWith(
                            fontFeatures: const [FontFeature.tabularFigures()])),
                  ),
                  Expanded(child: Text(what)),
                ],
              ),
            ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Right'),
        ),
      ],
    ),
  );
}

class _Root extends StatelessWidget {
  const _Root();

  @override
  Widget build(BuildContext context) {
    final app = context.watch<AppState>();
    if (!app.ready) {
      return const Scaffold(body: LoadingField());
    }
    return app.user == null ? const LoginPage() : const ResumeBooth(child: HomePage());
  }
}

/// The typefaces' licences, on the licences page with everything else's.
///
/// The fonts are open, and the licence they are open under asks for itself to travel
/// with them. Read from the files bundled beside the fonts, only when the page that
/// lists them is opened.
void _fontLicences() {
  LicenseRegistry.addLicense(() async* {
    for (final (names, file) in const [
      (['Archivo'], 'OFL-Archivo.txt'),
      (['Courier Prime'], 'OFL-CourierPrime.txt'),
      (['Manrope'], 'OFL-Manrope.txt'),
      (['Permanent Marker'], 'LICENSE-PermanentMarker.txt'),
    ]) {
      yield LicenseEntryWithLineBreaks(
          names, await rootBundle.loadString('assets/fonts/$file'));
    }
  });
}
