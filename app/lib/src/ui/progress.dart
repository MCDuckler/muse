import 'dart:async';

import 'package:flutter/material.dart';

/// Where playback has got to, between the moments the engine says so.
///
/// The player reports a position when it feels like it — a quarter of a second apart at
/// best, and on the web often further — so a bar drawn straight from those reports
/// crawls forward in visible steps, stalls, and occasionally twitches backwards when a
/// report arrives slightly behind the one before it. That is the "unreliable" progress
/// bar: the playback is fine, the drawing of it is not.
///
/// So the last report is treated as a fix, not as the whole truth: from it the clock is
/// carried forward frame by frame at whatever speed the track is playing, and each new
/// report re-anchors it. A report that lands slightly *behind* where the clock has got
/// to is taken as the engine rounding rather than as playback moving backwards, so the
/// bar never goes back on itself while a song is playing forwards.
///
/// The clock only runs while something is playing, and only this small subtree rebuilds
/// with it. It is a ten-a-second timer rather than a ticker: a ticker asks the engine
/// for a frame at the display's own rate — sixty or a hundred and twenty times a
/// second, for as long as the music plays, on every screen with the player bar — even
/// on the frames where nothing is redrawn. That was the phone kept busy for a bar that
/// moves a pixel a second.
class SmoothPosition extends StatefulWidget {
  const SmoothPosition({
    super.key,
    required this.position,
    required this.playing,
    required this.duration,
    this.speed = 1.0,
    required this.builder,
  });

  /// The last position the engine (or, in a jam, the host) reported.
  final Duration position;
  final bool playing;

  /// The length of the track, so the clock cannot run past the end.
  final Duration duration;
  final double speed;
  final Widget Function(BuildContext context, Duration position) builder;

  @override
  State<SmoothPosition> createState() => _SmoothPositionState();
}

class _SmoothPositionState extends State<SmoothPosition> {
  late final _ticker = TenASecond(_tick);

  /// The last fix, and when it arrived by this device's clock.
  late Duration _base = widget.position;
  late DateTime _baseAt = DateTime.now();

  /// What is on screen now.
  late Duration _shown = widget.position;

  /// How far behind the running clock a report may land before it is believed. A report
  /// is a moment old by the time it arrives, so a small step back is the engine being
  /// late rather than playback moving.
  static const _tolerateBehind = Duration(milliseconds: 900);

  @override
  void initState() {
    super.initState();
    if (widget.playing) _ticker.start();
  }

  @override
  void didUpdateWidget(SmoothPosition old) {
    super.didUpdateWidget(old);

    if (widget.position != old.position) {
      final behind = _shown - widget.position;
      final drifted = behind > _tolerateBehind || behind < Duration.zero;
      // A seek, a skip, or a report far enough out that it is news: re-anchor. A report
      // a hair behind the running clock while playing: keep the clock.
      _base = (!widget.playing || drifted) ? widget.position : _shown;
      _baseAt = DateTime.now();
      if (!widget.playing) _shown = widget.position;
    }

    if (widget.playing != old.playing) {
      // Stopping freezes where the clock had got to; starting carries on from there.
      _base = widget.playing ? _shown : widget.position;
      _baseAt = DateTime.now();
      if (widget.playing) {
        if (!_ticker.isActive) _ticker.start();
      } else {
        _ticker.stop();
        _shown = _base;
      }
    }
  }

  void _tick() {
    // Under another screen, as a ticker would be: nothing to draw.
    if (!mounted || !TickerMode.valuesOf(context).enabled) return;
    final elapsed = DateTime.now().difference(_baseAt) * widget.speed;
    var at = _base + elapsed;
    if (widget.duration > Duration.zero && at > widget.duration) {
      at = widget.duration;
    }
    // Ten times a second, not sixty — and see the class note for why it is not even
    // asked sixty times a second any more.
    //
    // What this drives is a bar a few hundred pixels wide across a four-minute song:
    // one pixel of it is most of a second, so sixty updates a second redraw the same
    // pixel forty times over — and each one rebuilds a Slider, or a progress bar and
    // the two times either side of it. A tenth of a second is still a tenth of a pixel
    // per step, which is smooth by any measure anyone can see.
    if ((at.inMilliseconds - _shown.inMilliseconds).abs() < 100) return;
    setState(() => _shown = at);
  }

  @override
  void dispose() {
    _ticker.stop();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
        child: widget.builder(context, widget.playing ? _shown : widget.position),
      );
}

/// A clock that calls [onTick] ten times a second while it is started.
///
/// For things that only have to look like they are moving continuously — a progress
/// bar, a countdown — where a [Ticker]'s frame on every vsync is the phone woken up to
/// the display's refresh rate for something nobody can tell apart from this.
class TenASecond {
  TenASecond(this.onTick, {this.every = const Duration(milliseconds: 100)});

  final VoidCallback onTick;
  final Duration every;
  Timer? _timer;

  bool get isActive => _timer != null;

  void start() => _timer ??= Timer.periodic(every, (_) => onTick());

  void stop() {
    _timer?.cancel();
    _timer = null;
  }
}
