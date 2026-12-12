import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart' show Ticker;
import 'package:flutter/services.dart';
import 'package:provider/provider.dart';

import '../api/models.dart';
import '../state/app_state.dart';
import '../state/art_cache.dart';
import '../state/sleeve_board.dart';
import 'baked.dart';
import 'mirror_ball.dart' show RoomLight, RoomLightScope;
import 'motion.dart';
import 'sleeve_art.dart';
import 'sleeve_ink.dart';
import 'stage/arm_geometry.dart';
import 'stage/arm_grip.dart';
import 'stage/classic_arm.dart';

/// The record on the stage, and the two either side of it.
///
/// Three places on a shelf — left, middle, right — and every sleeve is somewhere along
/// the line between them. Skipping does not slide a picture off and drop another one
/// in: the middle record travels out to the left, the right-hand one arrives in the
/// middle it just left, and the next one along comes in from off-stage. One journey,
/// one set of positions, and every sleeve genuinely ends up where the one before it was.
///
/// The disc belongs to whichever record is in the middle: it slides out of the sleeve
/// while the song plays and goes back in when it stops. Its turning is its own
/// animation inside a repaint boundary, so a record spinning does not repaint the two
/// sleeves beside it sixty times a second.
class RecordStage extends StatefulWidget {
  const RecordStage({
    super.key,
    required this.track,
    required this.playing,
    this.previous,
    this.next,
    this.before,
    this.after,
    this.onNext,
    this.onPrevious,
    this.scale = 0.74,
    this.discScale = 1.0,
    this.axis = ShelfAxis.sideways,
    this.armStyle = ArmStyle.classic,
    this.board,
    this.hand,
    this.label = 0.31,
  });

  /// The back of whatever is in the middle, and what is written on it.
  final SleeveBoard? board;

  /// A hand on the arm: where the song is, and what to do when the needle is put down
  /// or lifted off. Without one the arm is a picture of an arm.
  final ArmHand? hand;

  /// How much of the record's radius the picture in its middle covers — where the
  /// grooves end, and so where the needle stops.
  final double label;

  /// Which arm is drawn on the deck, or none at all.
  final ArmStyle armStyle;

  /// Which way the shelf runs. Everything about the movement is the same either way —
  /// the same journey, the same lag, the same drag — laid along a different line.
  final ShelfAxis axis;

  /// How much of the stage the middle record takes. The rest is where its neighbours
  /// stand, so this trades "how big is the record" against "how much of the next one
  /// can be seen" — which is a matter of taste and is therefore a setting.
  final double scale;

  /// How wide the record on the deck is drawn, as a fraction of the room there is for
  /// it. Its own setting, because it is its own object: the covers are a shelf and the
  /// record is the thing playing, and how much of the screen each gets is taste.
  final double discScale;

  final Track track;
  final bool playing;
  final Track? previous;
  final Track? next;

  /// Two away, either side. Only ever seen off-stage at the edge of the frame — but a
  /// journey driven by a finger can be held halfway for as long as somebody likes, and
  /// an empty space where the fourth sleeve should be is visible when it is.
  final Track? before;
  final Track? after;

  final VoidCallback? onNext;
  final VoidCallback? onPrevious;

  @override
  State<RecordStage> createState() => _RecordStageState();
}

/// One sleeve, and where it is on the line. `slot` is -1, 0 or 1 at rest.
class _Card {
  const _Card(this.track, this.slot);
  final Track track;
  final double slot;
}

/// What a change of track turned out to be.
enum ShelfMove {
  /// The same record is still in the middle; only its neighbours may have changed.
  none,

  /// One step along the shelf, to the right-hand record or the left-hand one.
  forward,
  back,

  /// Nowhere near: a different queue, a tap on a distant row. Nothing to travel.
  restock,

  /// Back where it started: a journey was in flight and the record it was leaving is
  /// the one wanted again. The journey is not finished, it is undone.
  abandon,

  /// Already on the way there. A finger dragged the shelf most of the way and let go;
  /// the player is only now catching up with what the hand already did.
  resume,
}

/// Which record stands where, kept apart from the animation that moves them.
///
/// This is the whole of the bookkeeping the stage does, and every way the movement
/// used to break was a mistake in it rather than in the drawing — so it lives on its
/// own, where it can be checked without a screen.
/// How much room is left between the record and the edge of the screen.
const double _wallClearance = 40;

class Shelf {
  Shelf({this.left, required this.middle, this.right});

  /// How far apart the records stand, given how big they are drawn and how much room
  /// they are standing in.
  ///
  /// Measured from the record rather than from the stage: shrinking the cover used to
  /// leave the neighbours standing where they were, so the shelf grew a gap on either
  /// side and at the smallest size the record sat alone in a field of nothing.
  ///
  /// And opened up as the cover grows. A big cover needs more than the same proportion
  /// of itself between it and the next one — the further the record in the middle
  /// reaches towards the walls, the further out of its way its neighbours have to
  /// stand, or they are behind it rather than beside it.
  static double step(double jacket, double stage) {
    final share = stage <= 0 ? 1.0 : (jacket / stage).clamp(0.4, 1.0);
    return jacket * (0.45 + 0.22 * share);
  }

  /// Where a record stands, in pixels from the middle, when it is [d] places out.
  ///
  /// Nearer the edges the shelf is deeper, so the steps between places get shorter.
  static double along(double jacket, double stage, double d) =>
      step(jacket, stage) * d * (1 - 0.08 * d.abs());

  Track? left;
  Track middle;
  Track? right;

  /// The sleeve waiting off-stage for the journey in flight, on the side it comes in
  /// from.
  Track? incoming;

  /// +1 while everything is moving one place to the left, -1 the other way, 0 at rest.
  int heading = 0;

  bool get travelling => heading != 0;

  /// The record that will be in the middle when the journey in flight finishes.
  Track? get destination =>
      heading > 0 ? right : (heading < 0 ? left : null);

  /// Start a journey by hand: a finger dragging the shelf rather than a skip arriving.
  ///
  /// Says whether there is anything that way. The sleeve coming in from off-stage is
  /// two along, which the stage is told about precisely so that a drag held halfway
  /// has something to show at the edge.
  bool begin(int direction, {Track? before, Track? after}) {
    if (direction > 0 && right == null) return false;
    if (direction < 0 && left == null) return false;
    heading = direction;
    incoming = direction > 0 ? after : before;
    return true;
  }

  /// Take the journey in flight to be finished, right now.
  ///
  /// Where a journey ends is known before it starts — the right-hand record becomes
  /// the middle one, and the one waiting off-stage takes its place — so an interrupted
  /// journey has an answer, and it is this one.
  void settle() {
    if (heading > 0 && right != null) {
      left = middle;
      middle = right!;
      right = incoming;
    } else if (heading < 0 && left != null) {
      right = middle;
      middle = left!;
      left = incoming;
    }
    incoming = null;
    heading = 0;
  }

  /// The record in the middle is now [track]. Says how the shelf got there.
  ///
  /// Skipping twice inside half a second used to be measured against where the records
  /// were when the *first* skip began, and by then the answer was no longer one of the
  /// three places on the shelf — so the second skip fell through to a restock and the
  /// whole thing snapped. Settling first makes it a step along the shelf like any other.
  ShelfMove goTo(Track track, {Track? previous, Track? next}) {
    // Already going there. A drag that was let go past the point of no return started
    // this journey before the player was told; finishing it is all that is left.
    if (travelling && destination?.id == track.id) {
      incoming = heading > 0 ? next : previous;
      return ShelfMove.resume;
    }
    if (track.id != middle.id && travelling) settle();

    if (track.id == middle.id) {
      // Skipped forward and straight back again, inside the half second the journey
      // takes. The sleeves are mid-stage and the record they were leaving is wanted
      // again: the honest answer is to take them back, not to finish a journey to
      // somewhere nobody is going any more and then snap.
      if (travelling) return ShelfMove.abandon;
      // Otherwise the queue was edited under us. New company, no journey.
      left = previous;
      right = next;
      return ShelfMove.none;
    }
    if (right?.id == track.id) {
      heading = 1;
      incoming = next;
      return ShelfMove.forward;
    }
    if (left?.id == track.id) {
      heading = -1;
      incoming = previous;
      return ShelfMove.back;
    }
    left = previous;
    middle = track;
    right = next;
    incoming = null;
    heading = 0;
    return ShelfMove.restock;
  }

  /// The journey came back to where it started. Nothing moved after all.
  void abandon({Track? previous, Track? next}) {
    incoming = null;
    heading = 0;
    left = previous;
    right = next;
  }

  /// The journey finished on its own: the arrangement it was heading for is the truth.
  void arrive({Track? previous, required Track track, Track? next}) {
    left = previous;
    middle = track;
    right = next;
    incoming = null;
    heading = 0;
  }
}

class _RecordStageState extends State<RecordStage> with TickerProviderStateMixin {
  /// How far along the journey between one arrangement and the next, 0 to 1. The
  /// direction is [_heading]: +1 means everything moves one place to the left.
  late final AnimationController _travel = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 520),
  );

  /// The disc, out of the sleeve and back in. Separate from the journey because a
  /// record can start and stop playing without anything moving along the shelf.
  late final AnimationController _out = AnimationController(
    vsync: this,
    // One movement: the record comes up out of its sleeve and on to the deck. Back
    // down is quicker, the way putting something away is.
    duration: const Duration(milliseconds: 1050),
    reverseDuration: const Duration(milliseconds: 400),
  );

  /// The arm, swinging between its rest and the record. Slow, because an arm is
  /// heavy and because this is the thing that says the music has stopped.
  late final AnimationController _arm = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 760),
    reverseDuration: const Duration(milliseconds: 620),
  );

  /// How far the record has turned, in turns. Driven by the motor below rather than
  /// run on a loop, because a platter has weight: it takes a moment to come up to
  /// speed and it coasts to a stop. Full speed or frozen solid, switched between the
  /// two in one frame, is a picture being rotated rather than a record being played.
  late final AnimationController _spin = AnimationController.unbounded(vsync: this);
  late final Ticker _motor = createTicker(_turn);

  /// 33⅓ rpm: one turn every 1.8 s, the speed the record would really run.
  static const double _fullSpeed = 1 / 1.8;
  double _speed = 0;
  bool _powered = false;
  Duration _lastTick = Duration.zero;

  void _turn(Duration now) {
    final dt = ((now - _lastTick).inMicroseconds / 1e6).clamp(0.0, 0.05);
    _lastTick = now;
    // Up to speed in about a second; a little longer to coast down, as a belt lets go.
    final tau = _powered ? 0.38 : 0.75;
    _speed += ((_powered ? _fullSpeed : 0.0) - _speed) * (1 - math.exp(-dt / tau));
    if (!_powered && _speed < 0.004) {
      _speed = 0;
      _motor.stop();
      return;
    }
    // Kept small: the angle only needs the fraction, and a double that has counted
    // turns for an evening has fewer digits left for it.
    _spin.value = (_spin.value + _speed * dt) % 1024;
  }

  /// The phone has asked for stillness — "remove animations", or Battery Saver (see
  /// motion.dart). The record stays on the deck and the arm still says playing or
  /// not; only the turning stops, which is the part that redraws the screen
  /// continuously for as long as the song lasts.
  bool _still = false;

  void _power(bool on) {
    on = on && !_still;
    _powered = on;
    if (on && !_motor.isActive) {
      _lastTick = Duration.zero;
      _motor.start();
    }
  }

  /// What is on the shelf right now. Held separately from the widget so a skip can be
  /// *travelled to* rather than appearing already finished.
  late final Shelf _shelf =
      Shelf(left: widget.previous, middle: widget.track, right: widget.next);

  /// The record turning over in the air, and which way up it has landed.
  ///
  /// One movement: thrown, so it rises and comes back down, and turning while it is up
  /// there so it lands on its other face. Held apart from everything else on the stage
  /// because it happens to the sleeve rather than to the shelf.
  late final AnimationController _toss = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 620),
  )..addStatusListener((status) {
      if (status != AnimationStatus.completed) return;
      setState(() {
        _showingBack = !_showingBack;
        _toss.value = 0;
      });
      // Landing face-down is what opens the board: nothing is fetched, and nothing is
      // on screen, until a record is actually turned over.
      _keepTheShadeOut(_showingBack);
      final board = widget.board;
      if (board == null) return;
      if (_showingBack) {
        unawaited(board.open(widget.track.id));
      } else {
        board.close();
      }
    });

  /// Ask the phone for the screen while somebody is drawing on it.
  ///
  /// A stroke that starts near the top edge and goes down is also the gesture that
  /// pulls the notification shade, and the system decides which of the two it is
  /// before this app hears about the finger at all — so sometimes a line, sometimes a
  /// screenful of notifications, which is not a thing a drawing surface may do. In
  /// immersive mode the first swipe from the edge brings the bars back instead, and
  /// the shade needs a second one.
  ///
  /// Only while the record is face-down. Every other screen in the app wants its
  /// status bar.
  void _keepTheShadeOut(bool drawing) {
    if (kIsWeb) return;
    unawaited(SystemChrome.setEnabledSystemUIMode(
        drawing ? SystemUiMode.immersiveSticky : SystemUiMode.edgeToEdge));
  }

  /// Which face is towards you at rest.
  bool _showingBack = false;

  /// Whether the record has been pulled out by hand, rather than because it is
  /// playing. Null until somebody says otherwise, and forgotten when the song changes:
  /// a decision about *this* record is not a decision about the next one.
  bool? _discByHand;

  /// A record is on the deck unless somebody tapped it back into its sleeve. It used
  /// to follow whether anything was playing, which is what made a pause put it away.
  bool get _discWanted => _discByHand ?? true;

  /// The record on the deck is being swapped: it is on its way down behind its sleeve,
  /// and the next one comes up when it has gone.
  bool _changing = false;

  void _changeTheRecord() {
    if (_out.value == 0) return;
    _changing = true;
    _out.reverse().whenCompleteOrCancel(() {
      if (!mounted) return;
      _changing = false;
      if (_discWanted && !_travel.isAnimating && !_scrubbing && !_showingBack) {
        _out.forward();
      }
    });
  }

  /// A finger on the shelf, moving it by hand.
  ///
  /// The gesture used to slide the whole stage sideways and spring back — a picture of
  /// a swipe rather than the thing itself. Now the drag *is* the journey: the sleeves
  /// travel exactly as far as the hand takes them, in both directions, and letting go
  /// either carries the movement through or takes it back. Nothing else moves.
  bool _scrubbing = false;

  /// How far the finger has gone, in pixels, signed. Left is forward.
  double _dragged = 0;

  /// How far a finger must travel for one whole step along the shelf. Set from the
  /// stage's own width, so the sleeves keep pace with the hand.
  double _reach = 240;

  @override
  void initState() {
    super.initState();
    // A record is on the deck whether or not anything is playing: what playing
    // changes is whether it is turning and whether the arm is down on it.
    _out.value = 1;
    if (widget.playing) {
      _arm.value = 1;
      // Already playing when the screen opens: already up to speed.
      _speed = _fullSpeed;
      _power(true);
    }
    _travel.addStatusListener((status) {
      if (status == AnimationStatus.completed) {
        // Arrived: the arrangement the journey was heading for is now the truth.
        setState(() {
          _shelf.arrive(
              previous: widget.previous, track: widget.track, next: widget.next);
          _travel.value = 0;
        });
      } else if (status == AnimationStatus.dismissed && _shelf.travelling) {
        // Or came back: an abandoned journey ends where it began.
        setState(() =>
            _shelf.abandon(previous: widget.previous, next: widget.next));
      } else {
        return;
      }
      // Either way, the record now at rest in the middle comes out — unless the last
      // one is still on its way down, which brings the next one up when it is done.
      if (widget.playing && !_changing) _out.forward();
    });
  }

  /// The route this stage is on, while it is still arriving.
  ///
  /// A record turning is a screen-wide picture redrawn three times a second, and the
  /// opening animation is already compositing the whole page through a window on every
  /// frame. Holding the record still until the page has landed costs nothing anybody
  /// can see — it is behind a porthole that is still moving — and gives the movement
  /// itself the frame time.
  Animation<double>? _arriving;

  void _stillArriving() {
    final busy = !(_arriving?.isCompleted ?? true);
    if (busy) {
      if (_motor.isActive) _motor.stop();
    } else if (widget.playing) {
      _power(true);
    }
  }

  /// Decode the neighbours now rather than when they arrive on stage.
  ///
  /// An image that has never been drawn is decoded the first frame it is needed, and
  /// that frame is the one in the middle of the journey — which is a stutter exactly
  /// when the eye is following something.
  void _warmSleeves() {
    final api = context.read<AppState>().api;
    for (final track in [
      widget.previous,
      widget.next,
      widget.track,
      widget.before,
      widget.after,
    ]) {
      if (track == null) continue;
      for (final url in [api.jacketUrl(track, small: false), api.discUrl(track)]) {
        if (url == null) continue;
        precacheImage(artwork(url), context).catchError((_) {});
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final still = stillness(context);
    if (still != _still) {
      _still = still;
      if (still) {
        _speed = 0;                   // stopped, not coasting: coasting is motion too
        _powered = false;
        _motor.stop();
      } else if (widget.playing && !(_arriving?.isCompleted == false)) {
        _power(true);
      }
    }
    _warmSleeves();
    // The pens sit under the record and the record sits on the stage; the board is the
    // one thing both of them hold, so it is where the way back is kept.
    widget.board?.onTurnBack = _tossIt;
    final route = ModalRoute.of(context)?.animation;
    if (identical(route, _arriving)) return;
    _arriving?.removeListener(_stillArriving);
    _arriving = route;
    _arriving?.addListener(_stillArriving);
    _stillArriving();
  }

  @override
  void didUpdateWidget(RecordStage old) {
    super.didUpdateWidget(old);
    if (old.next?.id != widget.next?.id ||
        old.previous?.id != widget.previous?.id ||
        old.after?.id != widget.after?.id ||
        old.before?.id != widget.before?.id) {
      _warmSleeves();
    }

    if (widget.track.id != _shelf.middle.id) {
      // A different record: it arrives the right way up and with its own disc put
      // away, whatever was decided about the last one.
      _discByHand = null;
      if (_showingBack) widget.board?.close();
      _showingBack = false;
      _toss.value = 0;
    }

    switch (_shelf.goTo(widget.track,
        previous: widget.previous, next: widget.next)) {
      case ShelfMove.forward:
      case ShelfMove.back:
        // A step along the shelf. Everything slides one place; the sleeve that was
        // next is now the one in the middle, in the place the middle one has left.
        _travel.forward(from: 0);
        // One record, so a skip is what it is on a real deck: the one playing goes
        // back down behind its sleeve while the shelf moves along, and the next comes
        // up out of its own once the shelf has stopped.
        _changeTheRecord();
      case ShelfMove.resume:
        // The hand started this one and the shelf is already where it is going. The
        // record still has to be changed.
        _changeTheRecord();
      case ShelfMove.abandon:
        // Not while the hand is still on it. The player rebuilds this a few times a
        // second as the song plays, and every one of those rebuilds arrives with the
        // record that is still in the middle — which is the same thing an undone skip
        // looks like. Taking it back under the finger cancelled the drag mid-gesture.
        if (_scrubbing) break;
        _travel.reverse();
      case ShelfMove.restock:
        _travel.value = 0;
        _out.value = 0;
      case ShelfMove.none:
        break;
    }

    // Not while a sleeve is still travelling, and not while a finger is holding one
    // halfway across the stage: a disc sliding out of something that is moving is two
    // movements fighting, and under a finger it is a third.
    if (_changing) {
      // On its way down to be swapped; it comes back up by itself.
    } else if (_discWanted && !_travel.isAnimating && !_scrubbing && !_showingBack) {
      _out.forward();
    } else if (!_scrubbing && !_discWanted) {
      // Only ever because somebody put it away by hand.
      _out.reverse();
    }

    if (widget.playing) {
      _power(true);
      _arm.forward();
    } else {
      // Pausing lifts the arm and lets the platter coast to a stop. The record stays
      // on the deck: taking it off and putting it back every time the music stops is
      // not what stopping looks like, and it made a pause read as the record being
      // packed away.
      _power(false);
      _arm.reverse();
    }
  }

  /// Tapping the record: out of the sleeve, or back into it.
  ///
  /// The cover is a thing to look at, and while the disc is halfway across it you
  /// cannot. So it goes away when asked and comes back the same way it left — the same
  /// movement, run backwards, rather than a second animation that has to be kept in
  /// step with the first.
  void _toggleDisc() {
    if (_showingBack || _toss.isAnimating) return;
    setState(() => _discByHand = !_discWanted);
    if (_discWanted) {
      _out.forward();
    } else {
      _out.reverse();
    }
  }

  /// The sleeve itself, so a finger on the screen can be asked where it is on it.
  ///
  /// A key rather than arithmetic. Working the position out from the stage's size and
  /// the layout meant assuming the stage is exactly as big as it asked to be and that
  /// the sleeve sits in the middle of it — and it is not: the box is given whatever
  /// space is going, the square inside it is drawn from the corner, and the sleeve is
  /// then scaled and tilted on top of that. Every one of those is an offset, and they
  /// added up to a line landing an inch from the finger. Asking the sleeve where it is
  /// costs one lookup and cannot be wrong.
  final GlobalKey _backKey = GlobalKey();

  bool get _drawable => _showingBack && _toss.value == 0 && widget.board != null;

  /// Where the pen is now, 0 to 1 on the sleeve. Null when nothing is being drawn.
  Offset? _penAt;

  /// Where the finger is, in the stage's own square.
  ///
  /// Kept as well as the point on the sleeve, because the glass is held above the
  /// *hand* — the same distance above it, always. Hanging it off the point on the
  /// sleeve instead meant it moved whenever the sleeve did, flipped to the other side
  /// of the finger near the top edge, and slid along the edges when it was clamped to
  /// stay on the stage. All three read as the glass wandering about on its own.
  Offset? _fingerAt;

  /// The square the stage actually draws in.
  ///
  /// Not this widget's own box: it is given whatever space is going, and the square is
  /// drawn inside that. The glass is painted in the square's coordinates, so the
  /// square is what the sleeve's position has to be measured against — measuring
  /// against the wrong one of the two is the same mistake as before, one level up.
  final GlobalKey _stageKey = GlobalKey();

  /// The sleeve as it is actually drawn, in the stage square's coordinates.
  Rect? _sleeveRect() {
    final box = _backKey.currentContext?.findRenderObject() as RenderBox?;
    final stage = _stageKey.currentContext?.findRenderObject() as RenderBox?;
    if (box == null || stage == null || box.size.width <= 0) return null;
    final topLeft = stage.globalToLocal(box.localToGlobal(Offset.zero));
    // Through the transform rather than from the box's own size: the sleeve is scaled
    // where it is drawn, and how big it looks is the only size that matters here.
    final corner = stage.globalToLocal(
        box.localToGlobal(Offset(box.size.width, box.size.height)));
    return Rect.fromPoints(topLeft, corner);
  }

  Offset01? _on(Offset global) {
    final box = _backKey.currentContext?.findRenderObject() as RenderBox?;
    if (box == null || box.size.width <= 0) return null;
    // globalToLocal walks back through every transform between here and the screen,
    // which is the scaling, the perspective and the tilt, all of them, exactly.
    //
    // Under the finger, not above it. The nib used to be lifted a centimetre so the
    // fingertip did not cover it, which is the trade every stylus-less drawing tool
    // makes — and it is the wrong one: a pen that draws where you are not touching is
    // a pen you have to aim by guesswork. The glass above the hand is what shows the
    // covered spot, and that is all it needs to do.
    final local = box.globalToLocal(global);
    return Offset01(
      (local.dx / box.size.width).clamp(0.0, 1.0),
      (local.dy / box.size.height).clamp(0.0, 1.0),
    );
  }

  void _pen(Offset global, {required bool start}) {
    final at = _on(global);
    final stage = _stageKey.currentContext?.findRenderObject() as RenderBox?;
    if (at == null || stage == null) return;
    if (start) {
      widget.board!.begin(at);
    } else {
      widget.board!.extend(at);
    }
    setState(() {
      _penAt = Offset(at.x, at.y);
      _fingerAt = stage.globalToLocal(global);
    });
  }

  void _liftPen() {
    widget.board?.end();
    setState(() {
      _penAt = null;
      _fingerAt = null;
    });
  }

  /// Thrown in the air, landing on its other face.
  void _tossIt() {
    if (_toss.isAnimating || _shelf.travelling || _scrubbing) return;
    // Not with the record halfway out of it: the two would be turning over together
    // and the disc has no back.
    if (_discWanted) {
      _discByHand = false;
      _out.reverse();
    }
    _toss.forward(from: 0);
  }

  @override
  void dispose() {
    // The board belongs to the record being shown, and this is the thing showing it.
    // Leaving the player with a sleeve face-down used to leave the board open behind
    // it — so the pens turned up again on a screen with no back on it, over a flat
    // cover, or over the next record entirely.
    if (_showingBack) {
      widget.board?.close();
      // Leaving with the record face-down would leave the phone without its bars.
      _keepTheShadeOut(false);
    }
    _arriving?.removeListener(_stillArriving);
    _travel.dispose();
    _out.dispose();
    _arm.dispose();
    _motor.dispose();
    _spin.dispose();
    _toss.dispose();
    super.dispose();
  }

  // ------------------------------------------------------------ dragging by hand

  void _dragStart(DragStartDetails _) {
    _travel.stop();
    _scrubbing = true;
    // A drag that catches a journey mid-flight takes it over from exactly where it is,
    // rather than snapping it back to the start.
    _dragged = _shelf.travelling ? -_travel.value * _reach * _shelf.heading : 0;
  }

  bool get _upright => widget.axis == ShelfAxis.upwards;

  void _dragUpdate(DragUpdateDetails d) {
    _dragged += _upright ? d.delta.dy : d.delta.dx;

    // Pulling the shelf to the left brings the next record in; to the right, the one
    // before. Changing your mind mid-drag changes which journey is being scrubbed.
    final wanted = _dragged < 0 ? 1 : -1;
    if (_shelf.heading != wanted) {
      setState(() {
        if (_shelf.travelling) {
          _shelf.abandon(previous: widget.previous, next: widget.next);
        }
        _shelf.begin(wanted, before: widget.before, after: widget.after);
      });
    }
    if (!_shelf.travelling) {
      // Nothing that way: the shelf does not move, and the drag does not build up a
      // debt that has to be paid back before the other direction answers.
      _dragged = 0;
      return;
    }

    final along = (_dragged.abs() / _reach).clamp(0.0, 1.0);
    _travel.value = along;
    // The record playing is not touched by this. A finger going through the covers is
    // looking for the next one, and the one already on the deck keeps turning until
    // something is put on top of it.
  }

  void _dragEnd(DragEndDetails d) {
    _scrubbing = false;
    if (!_shelf.travelling) return;

    final velocity = _upright
        ? d.velocity.pixelsPerSecond.dy
        : d.velocity.pixelsPerSecond.dx;
    // A flick counts, but only a flick the way the shelf is already going.
    final flung =
        velocity.abs() > 420 && velocity.sign == -_shelf.heading.toDouble();
    final go = _shelf.heading > 0 ? widget.onNext : widget.onPrevious;

    if (go != null && (_travel.value >= 0.4 || flung)) {
      // Past the point of no return: carry the movement through from where the hand
      // left it, and tell the player what just happened.
      _travel.forward();
      go();
    } else {
      // Not far enough. Back the way it came, and the record comes out again when it
      // gets there — see the status listener.
      _travel.reverse();
    }
  }

  /// The magnifying glass, held in one place above the hand.
  ///
  /// Directly over the finger and always the same distance above it — not above the
  /// point on the sleeve, and never flipped or nudged aside to keep it on the stage.
  /// A glass that moves relative to the hand holding it is a glass you have to keep
  /// finding, and finding it is the one thing it exists to save you from. It may hang
  /// off the top of the stage; that is fine, and better than it jumping.
  Widget _loupe(double side) {
    final sleeve = _sleeveRect();
    final at = _penAt;
    final finger = _fingerAt;
    final board = widget.board;
    if (sleeve == null || at == null || finger == null || board == null) {
      return const SizedBox.shrink();
    }
    final radius = (side * 0.26).clamp(72.0, 136.0);
    final centre = finger.translate(0, -(radius + 30));

    return Positioned.fill(
      child: IgnorePointer(
        child: RepaintBoundary(
          child: CustomPaint(
            painter: SleeveLoupe(
              board: board,
              card: SleeveCard(),
              sleeve: sleeve,
              at: at,
              centre: centre,
              radius: radius,
              nib: board.nib,
            ),
          ),
        ),
      ),
    );
  }

  /// Everything on stage, with the slot each one occupies at rest.
  List<_Card> _cards() {
    final out = <_Card>[
      if (_shelf.left != null) _Card(_shelf.left!, -1),
      _Card(_shelf.middle, 0),
      if (_shelf.right != null) _Card(_shelf.right!, 1),
    ];
    if (_shelf.incoming != null && _shelf.travelling) {
      // Waiting just off-stage, on the side it will come in from.
      out.add(_Card(_shelf.incoming!, 2.0 * _shelf.heading));
    }
    return out;
  }

  @override
  Widget build(BuildContext context) {
    final api = context.read<AppState>().api;

    return LayoutBuilder(
      builder: (context, c) {
        final side =
            math.min(c.maxWidth, c.maxHeight.isFinite ? c.maxHeight : c.maxWidth);
        final jacket = side * widget.scale.clamp(0.5, 1.0);
        // Where the deck is: the bottom edge of the stage, which is the line the
        // song's name is written on. Measured from the middle of the cover, because
        // that is where the disc starts from — and the cover does not sit in the
        // middle of the stage, it sits above the space kept for its reflection.
        // The record is the width of the room it is in, less enough that it is not
        // touching the walls. Measured from the screen rather than from the stage:
        // the cover sits inside a page with margins of its own, and a record the
        // width of the stage is a record two thumbs narrower than the phone. It is
        // drawn outside the stage box, which is what the stack's clipBehavior is for.
        //
        // It does not follow the cover's size setting either — making the sleeve
        // smaller is about how much of the shelf you can see, and a record on a deck
        // is the size a record is.
        final screen = MediaQuery.sizeOf(context).width;
        // How much room the record has, which is not the same question as how wide
        // the window is.
        //
        // On a phone the stage *is* the page, so "the screen, less its margins" was
        // the room — and that is what this measured. Beside a page it is not: the
        // stage is a panel three hundred pixels wide in a window of fourteen hundred,
        // and a record sized by the window is four times wider than the box it is
        // drawn in, spilling across everything next to it. So the room is the stage's
        // own box, plus the same overhang a phone gives it, and never more than the
        // window would have allowed.
        final room = math.min(side + _wallClearance * 2 + side * 0.06,
            screen);
        final platter =
            (room - _wallClearance * 2) * widget.discScale.clamp(0.6, 1.15);
        // Far enough right that the sleeve-sized one is past the edge of the phone.
        final away = screen * 0.85;
        // The top edge of the record — the round one, the one that shows. Above the
        // stage rather than inside it: the room over the record is the page's own
        // margin and the header's empty middle, and a record leaning up into that is
        // the point of the picture. It is drawn a little sheer up there, so what it
        // passes behind still reads as being in front of it.
        final showsFrom = -side / 2 - side * 0.16;
        // And where its middle is, from the middle of the stage. The record is nearly
        // as wide as the stage is tall, so this lands close to nothing: hung by its
        // top edge, a screen-wide record sits about where it would anyway.
        final deck = showsFrom + platter / 2;
        // Where the covers stand is wherever leaves this much of the record showing
        // above them: the covers are in front of it, so how far down they stand is
        // how much of the record is left in the open over their top edge.
        //
        // Worked out rather than picked, because the two things it sits between both
        // move: the record is the width of the screen and the cover is whatever size
        // somebody set it to. A fixed offset gives a sliver of record at one setting
        // and a cover hung clear of it at another. This gives the same peek at every
        // setting.
        //
        // Enough that the label is in the open, which is what a record standing
        // behind its sleeve shows you: a quarter of the record was all edge and
        // grooves, and the middle of it — the picture printed on the label — is the
        // part worth having out.
        final peek = platter * 0.45;
        // A cover's own top edge, from the middle of the sleeve's box: the box holds
        // the reflection as well, and that hangs below the cover.
        final edge = jacket * (1 + Mirror.defaultDepth) / 2;
        // The clamp is for the largest covers: past a point, standing them low enough
        // to show all that record puts their own bottom edge through the song's name.
        final coversDown = (showsFrom + peek + edge).clamp(-side * 0.06, side * 0.33);
        // The finger covers one shelf place, so the sleeve under it stays under it —
        // and a shelf place is measured from the record, so this follows the record's
        // size as well.
        _reach = Shelf.step(jacket, side);

        return Semantics(
          // The whole stage, said once. Everything inside it is drawn — the sleeve,
          // the record, the arm, the board on its back — so to a screen reader this is
          // a square of nothing at all, sitting where the song's cover should be. What
          // it does is worth saying too: this is the surface a drag changes records
          // on, and a tap turns over.
          label: _showingBack
              ? 'The back of the sleeve for '
                  '${widget.track.displayTitle}, a surface you can draw on'
              : '${widget.track.displayTitle} by '
                  '${widget.track.artistLine}, on a record',
          hint: _showingBack
              ? 'Double tap to turn it back over'
              : 'Swipe for the next record, double tap to take it out of its sleeve',
          container: true,
          child: RepaintBoundary(
          child: SizedBox(
          key: _stageKey,
          width: side,
          height: side,
          // One axis only, and it is the one the records travel along — so the other
          // direction still belongs to the page: a drag down closes the player.
          child: _WhileDrawing(
            // While the sleeve is face-down every drag is a pen, and it is a pen from
            // the moment the finger lands — not from the moment it has moved far
            // enough to count as a drag, and not if some ancestor fancies the gesture
            // first. A stroke that begins by going downwards is exactly the one the
            // player's own drag-to-close wants, and that is why the pen sometimes drew
            // nothing at all: the two were in the same arena and the wrong one won.
            on: _drawable,
            onDown: (at) => _pen(at, start: true),
            onMove: (at) => _pen(at, start: false),
            onUp: _liftPen,
            child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            // Tapping the record puts it back in its sleeve, or takes it out again —
            // unless it is turned over, in which case a tap is a dot of ink.
            onTap: _drawable ? null : _toggleDisc,
            // While the sleeve is face-down every drag is a pen. The shelf keeps
            // still: you are writing on this record, not looking for the next one.
            //
            onHorizontalDragStart: _drawable || _upright ? null : _dragStart,
            onHorizontalDragUpdate: _drawable || _upright ? null : _dragUpdate,
            onHorizontalDragEnd: _drawable || _upright ? null : _dragEnd,
            // Up and over. Only where the shelf runs across the screen: where it runs
            // up and down, a swipe up is already how you change record, and one drag
            // meaning two things is how a screen stops being predictable.
            onVerticalDragStart: _upright && !_drawable ? _dragStart : null,
            onVerticalDragUpdate: _upright && !_drawable ? _dragUpdate : null,
            onVerticalDragEnd: _drawable
                ? null
                : _upright
                    ? _dragEnd
                    : (d) {
                        if (d.velocity.pixelsPerSecond.dy < -520) _tossIt();
                      },
            child: AnimatedBuilder(
              animation: Listenable.merge([_travel, _out, _toss, _arm]),
              builder: (context, _) {
                final cards = _cards();

                // Each sleeve sets off a moment after the one in front of it.
                //
                // Moving them in lockstep is correct and lifeless — a row of pictures
                // sliding as one board. Records on a shelf do not do that: the one
                // you are pulling moves first and the rest follow, and the tail of
                // that is most of what makes the movement feel like something rather
                // than like a transition. So each card's progress is the same curve,
                // started late in proportion to how far behind the leading sleeve it
                // is, and everything is still exactly in place when the journey ends.
                final heading = _shelf.heading;
                // How far towards face-down the middle record is: one when it is, zero
                // when it is not, and part-way through the throw.
                final flipped = _showingBack ? 1 - _toss.value : _toss.value;
                double progressFor(double slot) {
                  if (heading == 0) return 0;
                  // Counted from the sleeve leading the way: the one travelling out.
                  final behind = (heading > 0 ? slot + 1 : 1 - slot).clamp(0.0, 3.0);
                  const lag = 0.10;
                  final start = (behind * lag).clamp(0.0, 0.34);
                  final local =
                      ((_travel.value - start) / (1 - start)).clamp(0.0, 1.0);
                  return Curves.easeInOutCubic.transform(local) * heading;
                }

                // Painted back to front: the ones furthest from the middle first, so
                // the record being listened to is in front of its neighbours however
                // far along the journey everything is.
                final middle =
                    Curves.easeInOutCubic.transform(_travel.value) * heading;
                final ordered = [...cards]..sort((a, b) =>
                    (b.slot - middle).abs().compareTo((a.slot - middle).abs()));

                return Stack(
                  alignment: Alignment.center,
                  clipBehavior: Clip.none,
                  children: [
                    // The record first, the covers over it: a record peeks out from
                    // behind its sleeve, it does not lie across the front of it.
                    if (!_showingBack)
                      Deck(
                        url: api.discUrl(widget.track) ?? Disc.plain(widget.track),
                        spin: _spin,
                        size: platter,
                        drop: deck,
                        arriving: Curves.easeInOutCubic.transform(_out.value),
                        // Where the middle sleeve stands and how big it is: the record
                        // comes up from behind it.
                        sleeveAt: coversDown - jacket * Mirror.defaultDepth / 2,
                        sleeveSize: jacket,
                        arm: _arm.value,
                        armStyle: widget.armStyle,
                        hand: widget.hand,
                        label: widget.label,
                      ),
                    for (final card in ordered)
                      _Sleeve(
                        // Keyed by the place as well as the record: a queue of two
                        // has the same track to the left and to the right of you, and
                        // two children of one Stack may not share a key. The place is
                        // fixed for the length of a journey, so identity still holds
                        // while everything moves.
                        key: ValueKey('${card.track.id}@${card.slot}'),
                        // Where it is *now*: its own place, less how far the whole
                        // shelf has travelled. At p = 1 the right-hand sleeve sits at
                        // 0 — the middle — which is the point of the whole thing.
                        d: card.slot - progressFor(card.slot),
                        upright: _upright,
                        // Only the record in the middle turns over; the ones beside it
                        // are somebody else's.
                        toss: card.slot == 0 ? _toss.value : 0.0,
                        showingBack: card.slot == 0 && _showingBack,
                        board: card.slot == 0 ? widget.board : null,
                        backKey: card.slot == 0 ? _backKey : null,
                        // Bigger while it is turned over. A sleeve you are drawing on
                        // wants the room, and the neighbours it is borrowing it from
                        // are not what anybody is looking at.
                        grow: card.slot == 0 ? 1 + 0.30 * flipped : 1.0,
                        jacket: jacket,
                        stage: side,
                        down: coversDown,
                        drop: deck,
                        platter: platter,
                        leaving: away,
                        // The same picture wherever it stands. Choosing the small
                        // one for the sleeves off to the side meant the URL changed
                        // halfway through the journey, and a changed URL is a second
                        // download and a fresh decode landing in the middle of the
                        // movement — which is precisely where a stutter is visible.
                        // It saved nothing either: _warmSleeves already fetches the
                        // full-size one for all three.
                        track: card.track,
                        jacketUrl: api.jacketUrl(card.track, small: false),
                        discUrl: api.discUrl(card.track),
                        spin: _spin,
                        out: Curves.easeInOutCubic.transform(_out.value),
                      ),
                    // The glass, over everything, in the stage's own coordinates —
                    // outside the sleeve so that nothing about the sleeve's own scale
                    // or tilt applies to it. It is being held above the record, not
                    // lying on it.
                    if (_penAt != null) _loupe(side),
                  ],
                );
              },
            ),
          ),
          ),
          ),
          ),
        );
      },
    );
  }
}

/// One record, placed by how far it is from the middle.
///
/// [d] is a distance in shelf places: 0 is the middle, ±1 are the two beside it, and
/// anything beyond that is off-stage. Everything about the pose — where it sits, how
/// big it is, how far it is turned away, whether its disc is showing — is a function
/// of that one number, which is what makes the movement continuous rather than a set
/// of separate animations that have to be kept in step.
class _Sleeve extends StatelessWidget {
  const _Sleeve({
    super.key,
    required this.d,
    required this.upright,
    required this.toss,
    required this.showingBack,
    required this.board,
    required this.backKey,
    required this.grow,
    required this.jacket,
    required this.stage,
    required this.down,
    required this.drop,
    required this.platter,
    required this.leaving,
    required this.track,
    required this.jacketUrl,
    required this.discUrl,
    required this.spin,
    required this.out,
  });

  final double d;

  /// The shelf runs up the screen rather than across it.
  final bool upright;

  /// How far through being thrown in the air, 0 to 1. Zero for everything that is not
  /// the record in the middle.
  final double toss;

  /// Which face was towards you before the throw started.
  final bool showingBack;

  /// The back of this record, and what is on it. Only the one in the middle has one.
  final SleeveBoard? board;

  /// Put on the sleeve's own box, so a finger can ask it where it is rather than
  /// having its position worked out from the layout.
  final GlobalKey? backKey;

  /// Larger than its place on the shelf would make it — a record turned over to be
  /// drawn on wants the room.
  final double grow;

  final double jacket;

  /// How big the stage is, which is how much room the shelf has.
  final double stage;

  /// How far below the middle of the stage the covers stand.
  final double down;

  /// How far below the middle of this cover the deck is — the line the disc comes to
  /// rest on, which is the bottom of the stage and the top of the song's name.
  final double drop;

  /// How wide the record itself is drawn: the screen, less its margins.
  final double platter;

  /// How far right the record goes on its way off the screen.
  final double leaving;
  /// The record this is the sleeve of. A song with no cover has no picture to fetch,
  /// and its sleeve is printed from this instead — the same one every list gives it.
  /// Without it the stage simply left the song out: a gap where a record should be.
  final Track track;
  final String? jacketUrl;
  final String? discUrl;
  final Animation<double> spin;
  final double out;

  @override
  Widget build(BuildContext context) {

    final away = d.abs();
    if (away > 2.2) return const SizedBox.shrink();

    final along = Shelf.along(jacket, stage, d);
    final scale = (1 - 0.42 * away.clamp(0.0, 1.6)).clamp(0.24, 1.0);
    // Turned away from the middle: about the upright axis on a shelf, about the
    // horizontal one on a stack — a record lifted off a pile tips towards you rather
    // than swinging round.
    final turn = -0.78 * d.clamp(-1.4, 1.4);
    // The covers either side are solid records, not ghosts of them.
    //
    // They used to be faded to a third by the time they were one place out, which read
    // as the next album being half there — and the thing that already says "this one
    // is not the one you are looking at" is that it is smaller, turned away and behind
    // the one in the middle. Only the fourth sleeve, the one arriving at the edge of
    // the frame, still fades: it has nowhere to come from otherwise.
    final fade = away <= 1 ? 1.0 : (2.0 - away).clamp(0.0, 1.0);

    // Faded by the pictures themselves rather than by an Opacity around them.
    // Opacity between 0 and 1 saves a layer, and there is one of these for every
    // sleeve on stage on every frame of every journey — four full-size offscreen
    // buffers a frame was most of why the movement dropped frames at all.
    final dim = fade.clamp(0.0, 1.0);

    return Transform(
      alignment: Alignment.center,
      transform: upright
          ? (Matrix4.identity()
            ..setEntry(3, 2, 0.0011)
            ..translateByDouble(0.0, along + down, 0.0, 1.0)
            ..rotateX(-turn)
            ..scaleByDouble(scale * grow, scale * grow, 1.0, 1.0))
          : (Matrix4.identity()
            ..setEntry(3, 2, 0.0011)
            ..translateByDouble(along, down, 0.0, 1.0)
            ..rotateY(turn)
            ..scaleByDouble(scale * grow, scale * grow, 1.0, 1.0)),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            key: backKey,
            width: jacket,
            height: jacket,
            child: Stack(
              alignment: Alignment.center,
              clipBehavior: Clip.none,
              children: [
                // No disc of its own. There used to be one: a sleeve-sized record
                // rolled out of the side of the cover and faded away while a second,
                // bigger one appeared on the deck — two records, and the one you
                // watched leave was never the one that played. The record is the
                // deck's now, and it comes up from behind this cover: see Deck.
                _Face(
                    track: track,
                    url: jacketUrl,
                    size: jacket,
                    dim: dim,
                    toss: toss,
                    showingBack: showingBack,
                    board: board),
              ],
            ),
          ),
          // What the record is standing on, said as quietly as possible. The
          // cardboard only — the disc is turning, and a turning reflection is
          // something the eye follows instead of the record itself.
          //
          // Skipped once it is dim enough not to be seen: it is the one thing here
          // that genuinely needs a layer of its own, and the sleeves it would be
          // under at that point are themselves nearly gone.
          if (dim > 0.25 && !upright && toss == 0)
            RepaintBoundary(
              child: Mirror(
                size: jacket,
                child: showingBack
                    ? _Back(size: jacket, dim: dim, board: board)
                    : _Jacket(url: jacketUrl, track: track, size: jacket, dim: dim),
              ),
            )
          else
            // Kept as space either way, so the sleeve sits at the same height on the
            // stage whether or not it is standing on anything. On a stack there is
            // nothing under a record but the next record, so no reflection.
            SizedBox(width: jacket, height: jacket * Mirror.defaultDepth),
        ],
      ),
    );
  }
}

/// The sleeve, thrown in the air and landing on its other face.
///
/// One movement rather than two. It rises and comes back down on a single arc, turning
/// while it is up there, and it grows a little on the way — which is what something
/// coming towards you does, and what makes it read as thrown rather than as a picture
/// being rotated in place.
class _Face extends StatelessWidget {
  const _Face({
    required this.track,
    required this.url,
    required this.size,
    required this.dim,
    required this.toss,
    required this.showingBack,
    this.board,
  });

  final Track track;
  final String? url;
  final double size;
  final double dim;
  final double toss;
  final bool showingBack;
  final SleeveBoard? board;

  @override
  Widget build(BuildContext context) {
    Widget front() => _Jacket(url: url, track: track, size: size, dim: dim);
    // Nothing is drawn on it mid-throw: the board is not a surface until it has landed.
    Widget back() =>
        _Back(size: size, dim: dim, board: toss > 0 ? null : board);

    if (toss <= 0) {
      return showingBack ? back() : front();
    }

    // Up and down again: highest halfway through, back where it started at the end.
    final rise = math.sin(toss * math.pi);
    // Half a turn, eased so it is quickest at the top of the arc where the record is
    // furthest away and the turn is least readable anyway.
    final turned = Curves.easeInOutSine.transform(toss) * math.pi;
    // Past a quarter turn the far side is towards you.
    final far = turned > math.pi / 2;
    final showing = far != showingBack;

    return Transform(
      alignment: Alignment.center,
      transform: Matrix4.identity()
        ..setEntry(3, 2, 0.0012)
        ..translateByDouble(0.0, -size * 0.34 * rise, 0.0, 1.0)
        ..scaleByDouble(1 + 0.12 * rise, 1 + 0.12 * rise, 1.0, 1.0)
        ..rotateX(-turned),
      // The far side of a rotated thing is a mirror of the near side, so whatever is
      // painted on it has to be turned over again to be the right way up — the front
      // coming back out of the board as much as the back going into it. Turning only
      // the back over is why a record leaving drawing mode landed upside down and then
      // snapped upright: past the halfway point it was the *front* on the far side,
      // drawn as its own mirror.
      child: far
          ? Transform(
              alignment: Alignment.center,
              transform: Matrix4.identity()..rotateX(math.pi),
              child: showing ? back() : front(),
            )
          : (showing ? back() : front()),
    );
  }
}

/// Drawing wins the gesture, or it does not happen.
///
/// A pen is not a drag that might become something else. It starts on contact, it owns
/// the pointer until it lifts, and no ancestor gets to take it away halfway — which is
/// what was happening: the player's drag-to-close and the shelf's own drags were in
/// the same arena as the pen, and a stroke that started downwards was as likely to
/// close the screen as to leave a line.
class _WhileDrawing extends StatelessWidget {
  const _WhileDrawing({
    required this.on,
    required this.onDown,
    required this.onMove,
    required this.onUp,
    required this.child,
  });

  final bool on;
  final void Function(Offset global) onDown;
  final void Function(Offset global) onMove;
  final VoidCallback onUp;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (!on) return child;
    return RawGestureDetector(
      behavior: HitTestBehavior.opaque,
      gestures: {
        _Pen: GestureRecognizerFactoryWithHandlers<_Pen>(
          _Pen.new,
          (pen) => pen
            ..onDown = onDown
            ..onMove = onMove
            ..onUp = onUp,
        ),
      },
      child: child,
    );
  }
}

/// The pen itself: a recognizer that claims the pointer as it lands.
class _Pen extends OneSequenceGestureRecognizer {
  void Function(Offset global)? onDown;
  void Function(Offset global)? onMove;
  VoidCallback? onUp;

  @override
  String get debugDescription => 'sleeve pen';

  @override
  void addAllowedPointer(PointerDownEvent event) {
    startTrackingPointer(event.pointer, event.transform);
    // Claimed on contact. Everything else in the arena loses now rather than after
    // eighteen pixels of movement, which is the part that used to be a coin toss.
    resolve(GestureDisposition.accepted);
    onDown?.call(event.position);
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerMoveEvent) {
      onMove?.call(event.position);
    } else if (event is PointerUpEvent || event is PointerCancelEvent) {
      onUp?.call();
      stopTrackingPointer(event.pointer);
    }
  }

  @override
  void didStopTrackingLastPointer(int pointer) {}
}

/// The back of the sleeve: bare board.
///
/// Drawn here rather than fetched, because there is nothing about it that belongs to
/// this record — every sleeve in the world has roughly this back until somebody prints
/// on it. Kraft card, the grain of the stock, the seam where it is folded, and corners
/// a shade darker from being handled.
class _Back extends StatelessWidget {
  const _Back({required this.size, this.dim = 1.0, this.board});

  final double size;
  final double dim;

  /// What has been written on this one, if anybody has been given the chance.
  final SleeveBoard? board;

  @override
  Widget build(BuildContext context) => SizedBox(
        width: size,
        height: size,
        child: Opacity(
          opacity: dim.clamp(0.0, 1.0),
          child: CustomPaint(
            painter: SleeveCard(),
            foregroundPainter:
                board == null ? null : SleeveInk(board: board!, size01: size),
            size: Size(size, size),
          ),
        ),
      );
}

/// The cardboard. Its pose comes from the stage; here it is just the picture.
class _Jacket extends StatelessWidget {
  const _Jacket({required this.url, this.track, required this.size, this.dim = 1.0});

  final String? url;

  /// Whose sleeve, for when there is no picture of it.
  final Track? track;
  final double size;

  /// How present it is, 0 to 1 — applied while the picture is painted rather than by
  /// an Opacity above it, which would cost an offscreen buffer every frame.
  final double dim;

  @override
  Widget build(BuildContext context) => SizedBox(
        width: size,
        height: size,
        child: Stack(
          fit: StackFit.passthrough,
          children: [
            _picture(context),
            const Positioned.fill(child: CardLight()),
          ],
        ),
      );

  Widget _picture(BuildContext context) => SizedBox(
        width: size,
        height: size,
        child: url == null
            ? (track == null
                ? const SizedBox.shrink()
                // No cover: the sleeve printed for it, as everywhere else. Only the
                // one arriving at the edge of the frame is ever less than solid, so
                // the layer an Opacity costs is paid for a moment, not a journey.
                : dim >= 1
                    ? PrintedSleeve(
                        seed: track!.id, title: track!.displayTitle, size: size)
                    : Opacity(
                        opacity: dim,
                        child: PrintedSleeve(
                            seed: track!.id, title: track!.displayTitle, size: size)))
            : Image(
                image: artwork(url!,
                    drawnAt: size, ratio: MediaQuery.devicePixelRatioOf(context)),
                fit: BoxFit.contain,
                gaplessPlayback: true,
                opacity: AlwaysStoppedAnimation(dim)),
      );
}

/// The room's light on a piece of card. Cardboard is matte: each moving head's cone
/// lays a soft wash of its colour across it, and the ball's spots land on it as
/// they land on a wall, a shade softer. Inside the sleeve's own transform, so a
/// sleeve turned to the side takes its light turned with it — and inside its
/// reflection, which is why the reflection is lit too. It also tells the room where
/// the card stands, for the wall's shadow of it.
class CardLight extends StatefulWidget {
  const CardLight({super.key});

  @override
  State<CardLight> createState() => _CardLightState();
}

class _CardLightState extends State<CardLight> {
  RoomLight? _room;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _room = RoomLightScope.maybeOf(context);
  }

  @override
  void dispose() {
    _room?.unplace(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final room = _room;
    if (room == null) return const SizedBox.shrink();
    return IgnorePointer(
      child: CustomPaint(
        painter: _CardLightPainter(
          room: room,
          placeAs: this,
          box: () => context.findRenderObject() as RenderBox?,
        ),
      ),
    );
  }
}

class _CardLightPainter extends CustomPainter {
  _CardLightPainter({required this.room, required this.placeAs, required this.box}) : super(repaint: room);
  final RoomLight room;
  final Object placeAs;
  final RenderBox? Function() box;

  @override
  void paint(Canvas canvas, Size size) {
    final b = box();
    if (b == null || !b.hasSize) return;
    // Where the card stands, as the screen sees it — through its own perspective.
    final tl = b.localToGlobal(Offset.zero), br = b.localToGlobal(Offset(size.width, size.height));
    room.place(placeAs, RRect.fromRectAndRadius(Rect.fromPoints(tl, br), const Radius.circular(2)));
    if (room.life <= 0) return;
    final blend = room.onPaper ? BlendMode.multiply : BlendMode.plus;
    final rect = Offset.zero & size;
    canvas.save();
    canvas.clipRect(rect);
    for (final (i, h) in room.heads.indexed) {
      final at = b.globalToLocal(h.at);
      final colour = room.colours.length > i ? room.colours[i] : Colors.white;
      final reach = h.rx * 1.1;
      if ((at - rect.center).distance > reach + size.longestSide) continue;
      final a = (room.onPaper ? 0.5 : 0.30) * h.level * room.life;
      canvas.drawCircle(
          at,
          reach,
          Paint()
            ..blendMode = blend
            ..shader = ui.Gradient.radial(at, reach, [
              _light(colour, a),
              _light(colour, a * 0.45),
              _light(colour, 0),
            ], const [0.0, 0.45, 1.0]));
    }
    // The record's shadow. The disc stands just behind the card, and a beam low in
    // the room or off to one side throws its edge onto the card: a soft dark crescent
    // along the record's rim, thrown away from the beam, deepest when the beam is low
    // and near.
    final disc = room.disc;
    if (disc != null) {
      final centre = b.globalToLocal(disc.center);
      final radius = (b.globalToLocal(disc.center + Offset(disc.width / 2, 0)) - centre).distance;
      for (final h in room.heads) {
        final at = b.globalToLocal(h.at);
        final away = centre - at;
        final d = away.distance;
        if (d < 1) continue;
        final near = (1 - d / (radius * 3.5)).clamp(0.0, 1.0);
        // Low: the beam under the record's middle, looking up at it.
        final low = ((at.dy - centre.dy) / radius).clamp(0.0, 1.0);
        final weight = h.level * room.life * near * (0.35 + 0.65 * low);
        if (weight < 0.02) continue;
        final by = away / d * radius * (0.08 + 0.10 * near);
        canvas.drawCircle(
            centre + by,
            radius * 1.02,
            Paint()
              ..color = Colors.black.withValues(alpha: (room.onPaper ? 0.22 : 0.34) * weight)
              ..maskFilter = MaskFilter.blur(BlurStyle.normal, radius * 0.10));
      }
    }
    final spot = Paint()..blendMode = blend;
    for (final s in room.spots) {
      final at = b.globalToLocal(s.at);
      if (!rect.contains(at)) continue;
      final a = (0.32 / math.pow(s.far, 1.3)) * room.life;
      if (a < 0.03) continue;
      final colour = room.lamps.length > s.lamp ? room.lamps[s.lamp] : Colors.white;
      canvas.save();
      canvas.translate(at.dx, at.dy);
      canvas.rotate(s.lean);
      canvas.drawRRect(
          RRect.fromRectAndRadius(Rect.fromCenter(center: Offset.zero, width: s.wide, height: s.tall), const Radius.circular(1.5)),
          spot
            ..color = _light(colour, a)
            ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 2.2));
      canvas.restore();
    }
    canvas.restore();
  }

  Color _light(Color c, double a) => room.onPaper
      ? Color.lerp(Colors.white, c, (a * 1.6).clamp(0.0, 1.0))!
      : c.withValues(alpha: a.clamp(0.0, 1.0));

  @override
  bool shouldRepaint(_CardLightPainter old) => old.room != room;
}

/// A record, as a picture that turns.
///
/// There used to be a widget here as well: a sleeve-sized record that rolled out of
/// the side of its cover and faded away, while a second, bigger one appeared on the
/// deck. The record is one object now and belongs to the deck — see [Deck.pose].
abstract final class Disc {
  /// What stands in for the address of a record's picture when it has none: a plain
  /// pressing, its label in the inks its printed sleeve uses.
  static String plain(Track track) => 'plain:${track.id}';

  /// A record, turning. Built once and rotated, rather than rebuilt every frame.
  ///
  /// Turned where it is painted, not by a Transform. A Transform whose angle changes
  /// tells the accessibility tree its geometry changed, and that walks up to the
  /// nearest semantics boundary and has everything under it worked out again — on a
  /// desktop, where Flutter keeps the accessibility tree on all the time, that was the
  /// whole booth's tree recomputed sixty times a second for each record turning, and
  /// the larger part of every frame. A picture of a record has nothing to say to a
  /// screen reader; turning it is a matter for the paint alone. The record itself is
  /// a layer of its own, so a turn is that layer drawn at a new angle, not the
  /// picture drawn again.
  static Widget spinning({
    required String url,
    required Animation<double> spin,
    required double size,
    required double roll,
    required double fade,
    double label = 0.31,
  }) =>
      RepaintBoundary(
        child: _Turning(
          spin: spin,
          roll: roll,
          child: RepaintBoundary(
            child: SizedBox(
              width: size,
              height: size,
              child: url.startsWith('plain:')
                  ? CustomPaint(
                      painter: _PlainPressing(
                          seed: int.tryParse(url.substring(6)) ?? 0,
                          label: label,
                          fade: fade),
                    )
                  : Image(
                      image: artwork(url),
                      fit: BoxFit.contain,
                      gaplessPlayback: true,
                      opacity: AlwaysStoppedAnimation(fade)),
            ),
          ),
        ),
      );
}

/// Its child, turned about its middle by [spin] (in turns) and [roll] (radians) —
/// clockwise, which from above is the way a record goes — at paint time only.
class _Turning extends SingleChildRenderObjectWidget {
  const _Turning({required this.spin, required this.roll, super.child});
  final Animation<double> spin;
  final double roll;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderTurning(spin, roll);

  @override
  void updateRenderObject(BuildContext context, _RenderTurning r) => r
    ..spin = spin
    ..roll = roll;
}

class _RenderTurning extends RenderProxyBox {
  _RenderTurning(this._spin, this._roll);

  Animation<double> _spin;
  set spin(Animation<double> v) {
    if (identical(v, _spin)) return;
    if (attached) _spin.removeListener(markNeedsPaint);
    _spin = v;
    if (attached) _spin.addListener(markNeedsPaint);
    markNeedsPaint();
  }

  double _roll;
  set roll(double v) {
    if (v == _roll) return;
    _roll = v;
    markNeedsPaint();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _spin.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _spin.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  bool get alwaysNeedsCompositing => child != null;

  final _layer = LayerHandle<TransformLayer>();

  Matrix4 get _turn {
    final angle = -(_spin.value * 2 * math.pi + _roll);
    final mid = size.center(Offset.zero);
    return Matrix4.identity()
      ..translateByDouble(mid.dx, mid.dy, 0, 1)
      ..rotateZ(angle)
      ..translateByDouble(-mid.dx, -mid.dy, 0, 1);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final c = child;
    if (c == null) return;
    _layer.layer = context.pushTransform(needsCompositing, offset, _turn, super.paint,
        oldLayer: _layer.layer);
  }

  /// Where the child is drawn, for anything that asks (localToGlobal, a test).
  /// Asked, not pushed: nothing here marks semantics dirty as the record turns.
  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) =>
      transform.multiply(_turn);

  @override
  void dispose() {
    _layer.layer = null;
    super.dispose();
  }
}

/// A record with no picture to put on its label.
///
/// The server draws a record from its cover, and a song without one had no record at
/// all: no disc on the deck, no arm, an empty stage with the controls under it. This
/// is the pressing every such song gets — black vinyl, the bands of a side, and a
/// label in the two inks its printed sleeve is made of, so the pair belong together.
class _PlainPressing extends CustomPainter {
  const _PlainPressing({required this.seed, required this.label, required this.fade});

  final int seed;
  final double label;
  final double fade;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = size.shortestSide / 2;
    if (r <= 0) return;
    final (ground, ink) = SleevePainter(seed: seed, title: '').inks;
    Color f(Color of, [double a = 1]) => of.withValues(alpha: a * fade);

    canvas.drawCircle(c, r, Paint()..color = f(const Color(0xFF131211)));
    // The grooves: fine rings, with the wider gaps between songs.
    final groove = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = math.max(0.6, r * 0.003);
    final inner = r * (label + 0.07), outer = r * 0.96;
    for (var i = 0; i < 46; i++) {
      final at = inner + (outer - inner) * i / 45;
      final gap = i % 12 == 11;
      groove.color = gap ? f(Colors.black, 0.55) : f(Colors.white, i.isEven ? 0.05 : 0.025);
      groove.strokeWidth = math.max(0.6, r * (gap ? 0.008 : 0.003));
      canvas.drawCircle(c, at, groove);
    }
    // The label, off-centre marks on it so that its turning can be seen.
    final lr = r * label;
    canvas.drawCircle(c, lr, Paint()..color = f(ground));
    canvas.drawCircle(
        c,
        lr * 0.86,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = math.max(1, lr * 0.03)
          ..color = f(ink, 0.9));
    canvas.drawRect(
        Rect.fromCenter(center: c.translate(0, -lr * 0.5), width: lr * 0.9, height: lr * 0.13),
        Paint()..color = f(ink));
    canvas.drawRect(
        Rect.fromCenter(center: c.translate(0, lr * 0.52), width: lr * 0.5, height: lr * 0.06),
        Paint()..color = f(ink, 0.7));
    canvas.drawCircle(c, math.max(1.5, r * 0.022), Paint()..color = f(const Color(0xFF0A0A0A)));
  }

  @override
  bool shouldRepaint(_PlainPressing old) =>
      old.seed != seed || old.label != label || old.fade != fade;
}

/// The record that is playing, on the deck, with the arm on it.
///
/// It belongs to the stage rather than to any one cover, and that is the point: the
/// covers move about behind it — a skip, a drag through the shelf — and the record
/// stays exactly where it is, turning, until the next one is laid on top of it. A
/// record being taken off and put back for every skip was the sleeve's idea of what
/// was happening, not the deck's.
class Deck extends StatefulWidget {
  const Deck({
    super.key,
    required this.url,
    required this.spin,
    required this.size,
    required this.drop,
    required this.arriving,
    required this.arm,
    this.sleeveAt = 0,
    this.sleeveSize = 0,
    this.armStyle = ArmStyle.classic,
    this.hand,
    this.label = 0.31,
  });

  /// The middle of the sleeve the record lives in, from the middle of the stage, and
  /// how wide that sleeve is.
  final double sleeveAt;
  final double sleeveSize;

  /// Where the record is and how big, [t] of the way out of its sleeve.
  ///
  /// One object the whole way. At 0 it is the size a record is inside its cover — a
  /// shade smaller than the sleeve — and exactly behind it, so nothing shows. It comes
  /// straight up and towards you, to where it plays, at the size it plays at.
  static ({double dy, double scale}) pose(double t,
      {required double sleeveAt,
      required double sleeveSize,
      required double drop,
      required double size}) {
    final inSleeve = sleeveSize <= 0 ? 1.0 : (sleeveSize * 0.94 / size).clamp(0.2, 1.0);
    final u = t.clamp(0.0, 1.0);
    // Up first, then forward: most of the rise is done before most of the growing, so
    // it clears the top of the cover as a record and only then comes up to size.
    final up = Curves.easeOutCubic.transform(u);
    final grow = Curves.easeInOutSine.transform(u);
    return (
      dy: sleeveAt + (drop - sleeveAt) * up,
      scale: inSleeve + (1 - inSleeve) * grow,
    );
  }

  /// Which arm is drawn on it, or none at all.
  final ArmStyle armStyle;

  /// See RecordStage.hand and RecordStage.label.
  final ArmHand? hand;
  final double label;

  /// The record that is playing now.
  final String? url;
  final Animation<double> spin;

  /// How wide a record is: the screen, less its margins.
  final double size;

  /// How far above the middle of the stage the middle of the record is.
  final double drop;

  /// How far the record that is playing has arrived, 0 to 1.
  final double arriving;

  /// Where the arm is: 0 swung aside, 1 down on the record. Pausing swings it off
  /// rather than taking the record away, which is what a deck does and what asking
  /// for the music back has to be able to undo.
  final double arm;

  @override
  State<Deck> createState() => _DeckState();
}

class _DeckState extends State<Deck> {
  /// The record actually on the deck. Not always the one asked for: a record is only
  /// ever swapped while it is down behind its sleeve, where nobody can see it happen.
  String? _shown;

  @override
  void initState() {
    super.initState();
    _shown = widget.url;
  }

  /// The room this deck stands in, remembered: an ancestor cannot be looked up
  /// from dispose, and the room has to be told the record has gone.
  RoomLight? _room;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _room = RoomLightScope.maybeOf(context);
  }

  @override
  void dispose() {
    _room?.unplace(this);
    super.dispose();
  }

  @override
  void didUpdateWidget(Deck old) {
    super.didUpdateWidget(old);
    if (_shown != widget.url && (widget.arriving <= 0.02 || _shown == null)) {
      _shown = widget.url;
    }
  }

  @override
  Widget build(BuildContext context) {
    final url = _shown;
    if (url == null) return const SizedBox.shrink();
    final arriving = widget.arriving.clamp(0.0, 1.0);
    // Everything that belongs to a record in its place — the light across it, the
    // arm, the plinth — waits until it is nearly there.
    final placed = ((arriving - 0.82) / 0.18).clamp(0.0, 1.0);

    // The stage is a square the size of the cover's box; a record is wider than that.
    // Without this, the Stack it sits in shrinks it back to the box — which is why a
    // record "the width of the screen" kept coming out cover-sized.
    //
    // The records ignore the pointer, as the whole deck used to; the arm is the one
    // thing on it a hand can take hold of.
    return OverflowBox(
        maxWidth: double.infinity,
        maxHeight: double.infinity,
        child: SizedBox(
          width: widget.size,
          // Room for the record wherever it is hung, above the middle or below it.
          height: widget.size + widget.drop.abs(),
          // The right way up, and the covers do the cutting: what shows above a cover
          // is the top of a record, so the record is drawn the way a record is and the
          // cover is simply in front of the rest of it.
          child: Stack(
            alignment: Alignment.center,
            clipBehavior: Clip.none,
            children: [
              // No plinth. The classic arm used to come with the slab a real one is
              // bolted to, drawn under the record's edge — which is honest about a
              // turntable and wrong about this screen, where there is no deck for a
              // slab to be part of and it reads as a black plate lying on the artwork.
              // The booth's decks never had one; this is the record and the arm, the
              // same way. (ClassicPlinthPainter still draws the cue lever that stood
              // on it, and is kept for a deck that wants the whole thing back.)
              if (arriving > 0) _record(url, arriving),
              // The light on it, which does not turn with it.
              //
              // A record turning under a lamp carries its highlights where the lamp
              // is: the grooves run through them and they hold still. Painted on the
              // record they would go round with the label, which is what a record does
              // not do and what the eye notices immediately.
              if (placed > 0)
                Positioned.fill(
                  child: IgnorePointer(
                    child: RepaintBoundary(
                      child: CustomPaint(
                        painter: RecordLight(
                          size: widget.size,
                          drop: widget.drop,
                          label: widget.label,
                          strength: placed,
                          spin: widget.spin,
                          room: RoomLightScope.maybeOf(context),
                          toLocal: (g) => (context.findRenderObject() as RenderBox?)?.globalToLocal(g) ?? g,
                          placeAs: this,
                        ),
                      ),
                    ),
                  ),
                ),
              // The arm comes down once the record is in its place, and swings off to
              // the side again when the music stops or the record is being changed.
              if (placed > 0 && widget.armStyle != ArmStyle.off)
                Positioned.fill(
                  child: Tonearm(
                    radius: widget.size / 2,
                    drop: widget.drop,
                    landed: math.min(Tonearm.lowering(arriving), widget.arm),
                    style: widget.armStyle,
                    hand: widget.hand,
                    label: widget.label,
                  ),
                ),
            ],
          ),
        ),
    );
  }

  /// One record on the platter: turning, dropped to the deck, and faded into the line
  /// it is cut on rather than sliced at it — a hard edge across a record reads as a
  /// mistake, and one sinking into the deck reads as a record on a deck.
  Widget _record(String url, double arriving) {
    final record = Disc.spinning(
        url: url,
        spin: widget.spin,
        size: widget.size,
        roll: 0,
        fade: 1,
        label: widget.label);
    final pose = Deck.pose(arriving,
        sleeveAt: widget.sleeveAt,
        sleeveSize: widget.sleeveSize,
        drop: widget.drop,
        size: widget.size);
    // Down the last few pixels as it lands: the click of a record being set on the
    // platter.
    final rise = (1 - Curves.easeOutBack.transform(arriving)) * widget.size * 0.03;

    // Drawn in two pieces, and that is about memory rather than looks.
    //
    // A mask is an offscreen layer the size of whatever it masks, made again for every
    // frame the record turns — a screen-wide one, three times a second, on a phone
    // that is already holding the engine, the canvas and a queue's worth of artwork.
    // On an iPhone that is how a tab gets reloaded out from under somebody. So the
    // record above the fade is drawn plainly, with no layer at all, and only the inch
    // of it that actually fades is masked.
    // Where the record stops being drawn: past its own middle, because the covers
    // stand lower than they used to and the cut has to be behind one. A fade that
    // comes out from under a cover is a record dissolving in mid-air.
    const solid = 0.56;
    const gone = 0.68;
    return IgnorePointer(
      child: Transform.translate(
      offset: Offset(0, pose.dy - rise),
      child: Transform.scale(
      scale: pose.scale,
      child: RepaintBoundary(
        child: SizedBox(
          width: widget.size,
          height: widget.size,
          child: Stack(
            children: [
              Positioned.fill(
                child: ClipRect(
                  clipper: _Band(0, solid),
                  child: record,
                ),
              ),
              Positioned.fill(
                child: ClipRect(
                  clipper: _Band(solid, gone),
                  child: ShaderMask(
                    blendMode: BlendMode.dstIn,
                    shaderCallback: (rect) => LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: const [Colors.white, Colors.transparent],
                    ).createShader(Rect.fromLTWH(
                        0, solid * widget.size, rect.width,
                        (gone - solid) * widget.size)),
                    child: record,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
      ),
      ),
    );
  }
}

/// A horizontal slice of something, as fractions of its height.
class _Band extends CustomClipper<Rect> {
  const _Band(this.from, this.to);
  final double from;
  final double to;

  @override
  Rect getClip(Size size) => Rect.fromLTRB(
      0, size.height * from, size.width, size.height * to);

  @override
  bool shouldReclip(_Band old) => old.from != from || old.to != to;
}

/// The arm, riding on the record.
///
/// It comes down after the disc has settled, not with it: a tonearm is lowered onto a
/// record that is already turning, and doing the two together looks like one object
/// arriving in two pieces. Parked it sits off to the right and slightly up; playing it
/// rests on the disc, a little in from the edge, where a needle actually sits.
///
/// Drawn rather than pictured — a line, a counterweight, a head — because at this size
/// a photograph of an arm is four grey pixels, and because it has to be the colour of
/// whatever the app is wearing.
class Tonearm extends StatelessWidget {
  const Tonearm({
    super.key,
    required this.radius,
    required this.drop,
    required this.landed,
    this.style = ArmStyle.classic,
    this.dim = 1.0,
    this.hand,
    this.label = 0.31,
  });

  /// Which arm, or none at all.
  final ArmStyle style;

  /// Where the song is and what a hand on the arm does. Without one the arm sits at
  /// the start of the side and cannot be picked up — a guest in somebody else's jam,
  /// or a phone steering a different speaker.
  final ArmHand? hand;

  /// How much of the record's radius its picture label covers.
  final double label;

  /// The disc's radius, which is the whole of the scale of this.
  final double radius;

  /// How far down the disc is right now, in pixels from the middle of the cover.
  final double drop;

  /// 0 swung aside, 1 down on the record. It is drawn at either end: an arm that is
  /// not playing anything is resting on its post, not missing.
  final double landed;

  final double dim;

  /// When the arm starts coming down, as a fraction of the disc's own journey.
  ///
  /// Only once the disc has all but stopped. The last fifth of the way is the disc
  /// settling; the arm follows that.
  static double lowering(double out) =>
      Curves.easeOutCubic.transform(((out - 0.8) / 0.2).clamp(0.0, 1.0));

  @override
  Widget build(BuildContext context) {
    if (landed < 0 || style == ArmStyle.off) return const SizedBox.shrink();
    final scheme = Theme.of(context).colorScheme;
    Widget draw(double groove, double? held, double lift) => CustomPaint(
          painter: _ArmPainter(
            slot: this.hand,
            radius: radius,
            drop: drop,
            landed: landed,
            style: style,
            scheme: scheme,
            dim: dim,
            groove: groove,
            label: label,
            held: held,
            lift: lift,
          ),
        );
    final hand = this.hand;
    if (hand == null) return IgnorePointer(child: draw(0, null, 0));
    // Its own layer: the needle creeps inwards as the song plays, and that should
    // repaint the arm and nothing else.
    return RepaintBoundary(
      child: ValueListenableBuilder<ArmReading>(
        valueListenable: hand.reading,
        builder: (context, reading, _) => ArmGrip(
          hand: hand,
          reading: reading,
          radius: radius,
          drop: drop,
          label: label,
          landed: landed,
          paint: (held, lift) => draw(reading.groove, held, lift),
        ),
      ),
    );
  }
}

class _ArmPainter extends CustomPainter {
  _ArmPainter({
    this.slot,
    required this.radius,
    required this.drop,
    required this.landed,
    required this.style,
    required this.scheme,
    required this.dim,
    this.groove = 0,
    this.label = 0.31,
    this.held,
    this.lift = 0,
  });

  final double radius;
  final double drop;
  final double landed;
  final ArmStyle style;
  final ColorScheme scheme;
  final double dim;

  /// How far through the side the song is, 0 to 1: the needle travels inwards.
  final double groove;
  final double label;

  /// The angle a hand is holding it at, if one is.
  final double? held;

  /// How far it is lifted off the record by that hand, 0 to 1.
  final double lift;

  /// Whose arm this is (its deck's hand), so each keeps its own picture of itself.
  final Object? slot;

  /// The arms, as pictures of themselves: an arm left to play its record moves a
  /// degree a minute, and drawn afresh every frame its gradients and its shadow
  /// cost the GPU a dozen and more passes a frame (see baked.dart). Held, lifted or
  /// swinging in, it is drawn as it is.
  static final _still = BakedShelf(4);

  Color get colour => scheme.onSurface;

  @override
  void paint(Canvas canvas, Size size) {
    // Where everything is: the post, the arm's length, and the angle that puts the
    // needle on the groove the song has reached. Worked out once, in one place, so
    // every style agrees about where the music is and where a hand can put it.
    final g = ArmGeometry.of(size, radius: radius, drop: drop, label: label);
    final middle = g.middle;
    final pivot = g.pivot;
    final length = g.length;

    // The headshell is bolted on at the angle that suits the start of the side, once,
    // the way a real one is — it does not turn on its own as the arm travels in.
    final playing = g.referencePoint;
    final onGroove = g.referenceAngle;

    // Parked is the same arm at a different angle, not a shorter one: an arm that
    // grew and shrank as it swung was the kind of wrong you cannot stop seeing.
    final angle = held ?? g.angle(landed: landed, groove: groove);
    final head = g.needleAt(angle);

    switch (style) {
      case ArmStyle.off:
        return;
      case ArmStyle.classic:
        final slot = this.slot;
        if (slot != null && held == null && lift == 0 && landed >= 1) {
          _still.of(slot).drawTurning(canvas, size, (radius, drop, label, dim),
              angle: angle, about: pivot, paint: (c, a) => paintClassicArm(c, g, angle: a, dim: dim));
        } else {
          paintClassicArm(canvas, g, angle: angle, lift: lift, dim: dim);
        }
      case ArmStyle.studio:
        _studio(canvas, middle, pivot, head, playing, angle, onGroove, length);
      case ArmStyle.drawn:
        _drawn(canvas, middle, pivot, head, playing, angle, onGroove, length);
      case ArmStyle.palette:
        _painted(canvas, middle, pivot, head, playing, angle, onGroove, length);
      case ArmStyle.inlay:
        _inlay(canvas, middle, pivot, head, playing, angle, onGroove, length);
    }
  }

  /// A piece of hi-fi rather than a diagram of one.
  ///
  /// Parked while the music is stopped and down on the record while it plays, so it is
  /// worth the handful of gradients it takes to read as a machined metal thing: a lit
  /// edge along the top of the tube, a turned counterweight, a gimbal it actually
  /// pivots in, and a headshell with a cartridge in it. Gradients on a paint, not
  /// layers: there is no saveLayer anywhere in here, and none of it repaints while the
  /// record turns.
  void _studio(Canvas canvas, Offset middle, Offset pivot, Offset head,
      Offset playing, double angle, double onGroove, double length) {
    // Drawn as a piece of hi-fi rather than as a diagram of one.
    //
    // It was flat line-work, which was right while the arm only appeared for a second
    // on its way down. It sits on the stage now — parked while the music is stopped,
    // down on the record while it plays — so it is worth the handful of gradients it
    // takes to make it read as a machined metal thing: a lit edge along the top of the
    // tube, a turned counterweight, a gimbal it actually pivots in, and a headshell
    // with a cartridge in it. Gradients on a paint, not layers: there is no saveLayer
    // anywhere in here, and none of it repaints while the record turns.
    // Black, and lit along its top edge so it is still an arm against a black record.
    //
    // A pale chrome arm read as a bright line laid across the record; a plain black
    // one disappears into it. What separates them is the light: the tube carries a
    // hard highlight down its whole upper edge, and everything under that falls away
    // to something darker than the record. That is also what a black tonearm looks
    // like under a lamp, which is the point.
    Color warm(Color c) => c.withValues(alpha: c.a * dim);
    final lit = warm(const Color(0xFFEFE9DC));
    final metal = warm(const Color(0xFF4A453E));
    final mid = warm(const Color(0xFF2A2724));
    final edge = warm(const Color(0xFF0B0A0A));
    final rubber = warm(const Color(0xFF08080A));
    final brass = warm(const Color(0xFFC9A24E));
    final shade = warm(const Color(0x40000000));

    final dark = Paint()..color = rubber;

    /// A round black bar lying along the x axis, lit from above: a bright line along
    /// the top of it, its own colour under that, and darker still on the underside.
    Shader barrel(double half) => ui.Gradient.linear(
          Offset(0, -half),
          Offset(0, half),
          [lit, metal, mid, edge],
          const [0.0, 0.16, 0.55, 1.0],
        );

    /// One run of tube, tapering from [from] to [to].
    void run(Offset a, Offset b, double wa, double wb, Paint paint) {
      final along = (b - a);
      final n = Offset(-along.dy, along.dx) / along.distance;
      canvas.drawPath(
        Path()
          ..moveTo(a.dx + n.dx * wa, a.dy + n.dy * wa)
          ..lineTo(b.dx + n.dx * wb, b.dy + n.dy * wb)
          ..lineTo(b.dx - n.dx * wb, b.dy - n.dy * wb)
          ..lineTo(a.dx - n.dx * wa, a.dy - n.dy * wa)
          ..close(),
        paint,
      );
    }

    // The counterweight hangs well back behind the post, and off the side of the page
    // if that is where it lands: the deck this arm belongs to carries on past the
    // edge of the screen, and a weight cut off by it says so.
    final back = -length * 0.34;
    final bend = length * 0.58;           // where the tube turns towards the record
    final tip = Offset(length, radius * 0.055);
    final wide = radius * 0.038;
    final thin = radius * 0.026;

    // Its shadow on the record: the same tube again, straight down the screen rather
    // than down the arm — a shadow falls the way the light does, not the way the
    // thing it belongs to happens to be pointing.
    canvas.save();
    canvas.translate(0, radius * 0.030);
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);
    final shadow = Paint()..color = shade;
    run(Offset(back, 0), Offset(bend, 0), wide, thin, shadow);
    run(Offset(bend, 0), tip, thin, thin, shadow);
    canvas.restore();

    canvas.save();
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);

    // The tube, in two runs with the bend between them.
    final pipe = Paint()..shader = barrel(wide);
    run(Offset(back, 0), Offset(bend, 0), wide, thin, pipe);
    run(Offset(bend, 0), tip, thin, thin, Paint()..shader = barrel(thin));
    canvas.drawCircle(Offset(bend, 0), thin, Paint()..color = metal);

    // The counterweight: a turned cylinder on the end of the stub, with the rubber
    // ring that sets the tracking weight.
    final weight = radius * 0.135;
    final barrelRect = Rect.fromCenter(
        center: Offset(back - weight * 0.55, 0),
        width: weight * 2.0,
        height: weight * 1.55);
    canvas.drawRRect(
      RRect.fromRectAndRadius(barrelRect, Radius.circular(weight * 0.5)),
      Paint()
        ..shader = ui.Gradient.linear(
          Offset(0, barrelRect.top),
          Offset(0, barrelRect.bottom),
          [edge, lit, mid, edge],
          const [0.0, 0.22, 0.62, 1.0],
        ),
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(
            center: Offset(back + weight * 0.28, 0),
            width: weight * 0.42,
            height: weight * 1.62),
        Radius.circular(weight * 0.18),
      ),
      dark,
    );
    canvas.restore();

    // The gimbal the arm turns in: a collar around the post, square to the arm, so the
    // arm is held by something rather than growing out of a dot.
    canvas.save();
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);
    final yoke = radius * 0.092;
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(center: Offset.zero, width: yoke * 1.9, height: yoke * 2.4),
        Radius.circular(yoke * 0.55),
      ),
      Paint()
        ..shader = ui.Gradient.linear(
          Offset(0, -yoke * 1.2),
          Offset(0, yoke * 1.2),
          [mid, lit, edge],
          const [0.0, 0.34, 1.0],
        ),
    );
    canvas.restore();

    // The head is bolted to the arm, at the angle that puts it square to the groove
    // where it plays.
    //
    // A groove is a circle around the middle of the record, so the cartridge has to
    // sit across the tangent at the point the needle is touching — and getting it
    // there is the entire reason a tonearm is bent at all. That bend is a fixed angle
    // between the tube and the shell, though, set once when the thing was built. It
    // was being worked out afresh from wherever the needle happened to be, so the head
    // turned on its own as the arm swung off the record, like a compass needle on the
    // end of it. This is the angle it has where it plays, kept.
    final spoke = playing - middle;
    final bolted =
        math.atan2(spoke.dy, spoke.dx) + math.pi / 2 - onGroove;
    canvas.save();
    canvas.translate(head.dx, head.dy);
    canvas.rotate(angle + bolted);
    final headLength = radius * 0.300;
    final headDepth = radius * 0.115;

    // The shell: a plate with the finger lift standing off the front of it.
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(center: Offset.zero, width: headLength, height: headDepth),
        Radius.circular(headDepth * 0.28),
      ),
      Paint()
        ..shader = ui.Gradient.linear(
          Offset(0, -headDepth / 2),
          Offset(0, headDepth / 2),
          [lit, metal, edge],
          // The same thin lit edge the tube has, rather than a shell lit down half
          // its face: one light, one direction, everything under it black.
          const [0.0, 0.20, 1.0],
        ),
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(
            center: Offset(headLength * 0.44, -headDepth * 0.16),
            width: headLength * 0.26,
            height: headDepth * 0.34),
        Radius.circular(headDepth * 0.16),
      ),
      Paint()..color = lit,
    );

    // The cartridge under it, and the brass face that says which way round it is.
    final body = Rect.fromCenter(
        center: Offset(-headLength * 0.16, headDepth * 0.52),
        width: headLength * 0.52,
        height: headDepth * 0.60);
    canvas.drawRRect(
      RRect.fromRectAndRadius(body, Radius.circular(headDepth * 0.14)),
      dark,
    );
    canvas.drawRect(
      Rect.fromLTWH(body.left, body.top + body.height * 0.18,
          body.width * 0.20, body.height * 0.42),
      Paint()..color = brass,
    );

    // The stylus: the one part of all this that is actually touching the record, and
    // the one part drawn in metal — a black needle on a black record is a rumour.
    canvas.drawLine(
      Offset(body.left + body.width * 0.28, body.bottom),
      Offset(body.left + body.width * 0.18, body.bottom + headDepth * 0.52),
      Paint()
        ..color = lit
        ..strokeWidth = headDepth * 0.11
        ..strokeCap = StrokeCap.round,
    );
    canvas.restore();

    // The post it all stands on, drawn last so the arm comes out of it rather than
    // over it: the base it is bolted to, the collar, and the anti-skate dial beside
    // it — which is there because a deck has one, and because a bare cylinder is a
    // pencil holder.
    canvas.drawOval(
      Rect.fromCenter(
          center: pivot + Offset(0, radius * 0.012),
          width: radius * 0.310,
          height: radius * 0.195),
      Paint()
        ..shader = ui.Gradient.linear(
          pivot - Offset(0, radius * 0.06),
          pivot + Offset(0, radius * 0.06),
          [mid, metal, edge],
          const [0.0, 0.40, 1.0],
        ),
    );
    canvas.drawCircle(
      pivot,
      radius * 0.100,
      Paint()
        ..shader = ui.Gradient.radial(
          pivot - Offset(radius * 0.02, radius * 0.03),
          radius * 0.08,
          [lit, mid, edge],
          const [0.0, 0.55, 1.0],
        ),
    );
    canvas.drawCircle(pivot, radius * 0.032, dark);
    final dial = pivot + Offset(radius * 0.215, radius * 0.090);
    canvas.drawCircle(dial, radius * 0.048, Paint()..color = metal);
    canvas.drawCircle(dial, radius * 0.019, Paint()..color = brass);
  }

  /// One weight of line, and nothing filled but the part that touches the record.
  ///
  /// Stylised rather than drawn from life: the same machine said in the fewest strokes
  /// that still say tonearm — a tube, a bend, a circle for the post, a ring for the
  /// weight, a bar for the head. No shading at all, because shading is what makes a
  /// drawing a picture of a thing rather than a sign for it, and a sign is what this
  /// is. It reads at any size and it never fights the artwork behind it.
  void _drawn(Canvas canvas, Offset middle, Offset pivot, Offset head,
      Offset playing, double angle, double onGroove, double length) {
    final ink = colour.withValues(alpha: dim);
    // Heavy enough to be a line rather than a hair: this is a drawing, and a drawing
    // whose lines disappear against a black record is not one.
    final weight = radius * 0.030;
    final line = Paint()
      ..color = ink
      ..style = PaintingStyle.stroke
      ..strokeWidth = weight
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    final fill = Paint()..color = ink;

    canvas.save();
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);

    final back = -length * 0.30;
    // The tube: one line with one bend, and the bend is the whole character of it.
    canvas.drawPath(
      Path()
        ..moveTo(back, 0)
        ..lineTo(length * 0.58, 0)
        ..lineTo(length, radius * 0.085),
      line,
    );
    // The counterweight: a ring on the end, not a lump. A filled circle here reads as
    // a full stop at the end of a sentence.
    canvas.drawCircle(Offset(back, 0), radius * 0.070, line);
    canvas.restore();

    // The head, bolted on at the angle that puts it square to the groove.
    final spoke = playing - middle;
    final bolted = math.atan2(spoke.dy, spoke.dx) + math.pi / 2 - onGroove;
    canvas.save();
    canvas.translate(head.dx, head.dy);
    canvas.rotate(angle + bolted);
    final shell = Rect.fromCenter(
        center: Offset.zero, width: radius * 0.26, height: radius * 0.105);
    canvas.drawRRect(
      RRect.fromRectAndRadius(shell, Radius.circular(radius * 0.020)),
      line,
    );
    // The one thing filled: the cartridge, in the colour the app is wearing, because
    // the part that touches the record is the part worth pointing at.
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(
            center: Offset(-shell.width * 0.22, shell.height * 0.62),
            width: shell.width * 0.44,
            height: shell.height * 0.60),
        Radius.circular(radius * 0.012),
      ),
      Paint()..color = scheme.primary.withValues(alpha: dim),
    );
    canvas.drawLine(
      Offset(-shell.width * 0.30, shell.height * 0.92),
      Offset(-shell.width * 0.34, shell.height * 1.55),
      line,
    );
    canvas.restore();

    // The post: a circle with a dot in it, which is the oldest way there is of drawing
    // a thing that turns.
    canvas.drawCircle(pivot, radius * 0.075, line);
    canvas.drawCircle(pivot, radius * 0.022, fill);
  }

  /// The same arm in the colours the app is already wearing.
  ///
  /// Everything else on this screen is the palette somebody chose, rounded off and
  /// laid on glass; a chrome or black arm is the one object that belongs to another
  /// room. This one is made of the theme: the tube in the primary colour with round
  /// ends, the weight and the head in its quieter relatives, and a soft shadow under
  /// it of the kind the rest of the app casts.
  void _painted(Canvas canvas, Offset middle, Offset pivot, Offset head,
      Offset playing, double angle, double onGroove, double length) {
    Color own(Color c, [double a = 1]) => c.withValues(alpha: c.a * a * dim);
    final tube = own(scheme.primary);
    final quiet = own(scheme.tertiary);
    final soft = own(scheme.primaryContainer);
    // Barely there: an offset copy of the arm at any strength reads as a second arm.
    final shadow = own(scheme.shadow, 0.12);

    final thick = radius * 0.034;
    Paint rod(Color c) => Paint()
      ..color = c
      ..style = PaintingStyle.stroke
      ..strokeWidth = thick
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    // Closer in than the studio arm's, because this one's weight is a fat capsule and
    // the post is already out at the margin.
    final back = -length * 0.22;
    final bent = Path()
      ..moveTo(back, 0)
      ..lineTo(length * 0.58, 0)
      ..lineTo(length, radius * 0.070);

    canvas.save();
    canvas.translate(0, radius * 0.020);
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);
    canvas.drawPath(bent, rod(shadow));
    canvas.restore();

    canvas.save();
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);
    canvas.drawPath(bent, rod(tube));
    // A highlight along the top of it, which is how every other surface in this app
    // says it is a surface rather than a shape.
    canvas.drawPath(
      bent,
      rod(own(scheme.onPrimary, 0.35))..strokeWidth = thick * 0.28,
    );
    // The counterweight: a soft capsule, the shape of everything else here.
    final weight = radius * 0.115;
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(
            center: Offset(back - weight * 0.30, 0),
            width: weight * 1.7,
            height: weight * 1.35),
        Radius.circular(weight * 0.68),
      ),
      Paint()..color = quiet,
    );
    canvas.restore();

    // The head, bolted on at the angle that puts it square to the groove.
    final spoke = playing - middle;
    final bolted = math.atan2(spoke.dy, spoke.dx) + math.pi / 2 - onGroove;
    canvas.save();
    canvas.translate(head.dx, head.dy);
    canvas.rotate(angle + bolted);
    final shell = Rect.fromCenter(
        center: Offset.zero, width: radius * 0.30, height: radius * 0.100);
    canvas.drawRRect(
      RRect.fromRectAndRadius(shell, Radius.circular(shell.height * 0.5)),
      Paint()..color = soft,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(
            center: Offset(-shell.width * 0.20, shell.height * 0.58),
            width: shell.width * 0.46,
            height: shell.height * 0.56),
        Radius.circular(shell.height * 0.28),
      ),
      Paint()..color = quiet,
    );
    canvas.drawLine(
      Offset(-shell.width * 0.28, shell.height * 0.86),
      Offset(-shell.width * 0.32, shell.height * 1.45),
      Paint()
        ..color = tube
        ..strokeWidth = radius * 0.014
        ..strokeCap = StrokeCap.round,
    );
    canvas.restore();

    // The post: a ring of the palette with the page showing through the middle of it.
    canvas.drawCircle(pivot, radius * 0.098, Paint()..color = tube);
    canvas.drawCircle(pivot, radius * 0.044, Paint()..color = own(scheme.surface));
    canvas.drawCircle(pivot, radius * 0.016, Paint()..color = quiet);
  }

  /// One flat shape, the way an arm looks cut out of veneer and laid into a deck.
  ///
  /// Drawn from the piece it is copied from rather than from a tonearm: a small square
  /// weight on a short neck, a *large* round bearing — the anchor of the whole shape —
  /// a long shaft tapering away from it, a hard bend near the end with a little lift
  /// standing off it, and a plain rectangular head. No line, no shading, no parts: the
  /// pieces read as pieces because of their shapes and nothing else.
  void _inlay(Canvas canvas, Offset middle, Offset pivot, Offset head,
      Offset playing, double angle, double onGroove, double length) {
    // Pale wood on whatever it is laid into, which is the one thing here that does not
    // come from the palette: an inlay is the colour of the timber it was cut from.
    final wood = const Color(0xFFE2C68F).withValues(alpha: dim);
    final fill = Paint()..color = wood;

    canvas.save();
    canvas.translate(pivot.dx, pivot.dy);
    canvas.rotate(angle);

    final bearing = radius * 0.145;   // the big circle everything hangs off
    final neck = radius * 0.030;      // the stem behind it
    final block = radius * 0.090;     // the square weight on the end of that stem
    final shaft = radius * 0.048;     // half the width of the shaft at the bearing
    final thin = radius * 0.034;      // and at the elbow
    final end = radius * 0.028;       // where it meets the head

    // The elbow: on the way to the head and a little above the line to it, so the two
    // straight runs make one bend and the shaft finishes exactly where the head is.
    // Ending it anywhere else leaves a gap between the arm and its own head, which is
    // the one thing a shape cut from a single piece of veneer cannot have.
    final elbow = Offset(length * 0.68, -radius * 0.085);

    // The neck and the weight, behind the bearing.
    canvas.drawRect(
      Rect.fromLTRB(-length * 0.30, -neck, -bearing * 0.6, neck),
      fill,
    );
    canvas.drawRect(
      Rect.fromCenter(
          center: Offset(-length * 0.325, 0),
          width: block * 1.15,
          height: block * 2.0),
      fill,
    );

    // The shaft: a long taper from the bearing to the elbow, then a straight run out
    // to the head.
    canvas.drawPath(
      Path()
        ..moveTo(0, -shaft)
        ..lineTo(elbow.dx, elbow.dy - thin)
        ..lineTo(length, -end)
        ..lineTo(length, end)
        ..lineTo(elbow.dx, elbow.dy + thin)
        ..lineTo(0, shaft)
        ..close(),
      fill,
    );

    // The finger lift: a short bar standing off the outside of the elbow, which is the
    // one detail that says this is a tonearm rather than a lever.
    canvas.save();
    canvas.translate(elbow.dx - length * 0.02, elbow.dy - radius * 0.070);
    canvas.rotate(-0.30);
    canvas.drawRect(
      Rect.fromCenter(
          center: Offset.zero, width: radius * 0.028, height: radius * 0.120),
      fill,
    );
    canvas.restore();
    canvas.restore();

    // The bearing, drawn over the shaft so the two are one piece laid on another.
    canvas.drawCircle(pivot, bearing, fill);

    // The head: a plain rectangle, bolted on at the angle that squares it to the
    // groove, sitting back over the end of the shaft so the two are joined, with the
    // cartridge stood across the front of it.
    final spoke = playing - middle;
    final bolted = math.atan2(spoke.dy, spoke.dx) + math.pi / 2 - onGroove;
    canvas.save();
    canvas.translate(head.dx, head.dy);
    canvas.rotate(angle + bolted);
    canvas.drawRect(
      Rect.fromCenter(
          center: Offset(radius * 0.010, 0),
          width: radius * 0.250,
          height: radius * 0.086),
      fill,
    );
    canvas.drawRect(
      Rect.fromCenter(
          center: Offset(-radius * 0.080, radius * 0.068),
          width: radius * 0.074,
          height: radius * 0.070),
      fill,
    );
    canvas.drawRect(
      Rect.fromLTRB(-radius * 0.100, radius * 0.098, -radius * 0.080,
          radius * 0.142),
      fill,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(_ArmPainter old) =>
      old.radius != radius ||
      old.drop != drop ||
      old.landed != landed ||
      old.style != style ||
      old.scheme != scheme ||
      old.dim != dim ||
      old.groove != groove ||
      old.label != label ||
      old.held != held ||
      old.lift != lift;
}



/// The light lying across a turning record.
///
/// Two soft bands at an angle, clipped to the record itself and fading out before the
/// line it is cut on. Drawn over the record and outside its rotation, so the grooves
/// run through the light rather than carrying it round with them — which is the whole
/// point of it, and the difference between a record turning and a picture of a record
/// being rotated.
class RecordLight extends CustomPainter {
  RecordLight({
    required this.size,
    required this.drop,
    required this.label,
    required this.strength,
    this.spin,
    this.room,
    this.toLocal,
    this.placeAs,
  }) : super(repaint: room);

  /// Whose outline to hand the room, for its shadow on the wall; null to stand
  /// nowhere.
  final Object? placeAs;

  /// The room's light, where the record stands in one: the moving heads' beams put
  /// their own pair of wedges on the grooves, along the line from the label to the
  /// head, turning as the head sweeps — which is what a record under a moving light
  /// does, and the one thing that says the light is in the room rather than painted
  /// on the page. Null, and the two fixed lamps are all there is.
  final RoomLight? room;

  /// The screen's coordinates into this painter's.
  final Offset Function(Offset global)? toLocal;

  /// How wide the record is.
  final double size;

  /// How far from the middle of the box the middle of the record is.
  final double drop;

  /// How much of the radius the picture label covers: paper does not shine.
  final double label;

  /// 0 to 1: the light comes up as the record settles into its place.
  final double strength;

  /// No longer used: the light holds still. The highlights used to rock a degree or two
  /// with every turn, on the grounds that no record is flat — but a lamp does not move,
  /// and light that wanders across a record reads as the *light* moving, which is the
  /// one thing this was here to avoid. The grooves turning under a fixed light is what
  /// says the record is turning. Kept as a parameter so nothing that builds one breaks.
  final Animation<double>? spin;

  /// The sweep round the record as stops: every lobe summed at each of [samples]
  /// points round the circle, so lobes that overlap, or straddle the seam at zero,
  /// simply add — a sweep built from each lobe's own stops had an edge wherever two
  /// met or one was cut at the seam. Each lobe is a bell [half] wide.
  static void _sweep(List<Color> colours, List<double> stops, List<(double, double, double, Color)> lobes,
      {int samples = 96}) {
    for (var i = 0; i <= samples; i++) {
      final t = i / samples;
      var sum = 0.0;
      var r = 0.0, g = 0.0, b = 0.0;
      for (final (at, half, peak, colour) in lobes) {
        var d = (t - at).abs();
        if (d > 0.5) d = 1 - d;
        if (d >= half) continue;
        final w = peak * (0.5 + 0.5 * math.cos(math.pi * d / half));
        sum += w;
        r += colour.r * w;
        g += colour.g * w;
        b += colour.b * w;
      }
      stops.add(t);
      colours.add(sum <= 0
          ? const Color(0x00FFFFFF)
          : Color.from(alpha: sum.clamp(0.0, 1.0), red: r / sum, green: g / sum, blue: b / sum));
    }
  }

  /// The lobes the room's heads put on a record whose middle is at [middle] with
  /// radius [r], as (where round the sweep from [start], how bright, in what colour):
  /// one along the line to the head and its twin straight across, brighter the nearer
  /// the head's beam is to the record. Pure, so it can be checked.
  static List<(double, double, Color)> headLobes(RoomLight room, Offset middle, double r, double start,
      Offset Function(Offset) toLocal) {
    final out = <(double, double, Color)>[];
    for (final (i, h) in room.heads.indexed) {
      final v = toLocal(h.at) - middle;
      final away = v.distance / r;
      // Within a radius of the rim the beam is on the record; four out, it is not.
      final near = (1 - (away - 1.0) / 3.0).clamp(0.0, 1.0);
      if (near <= 0) continue;
      final angle = math.atan2(v.dy, v.dx);
      var at = ((angle - start) / (2 * math.pi)) % 1.0;
      if (at < 0) at += 1;
      final peak = 0.26 * h.level * near * room.life;
      final colour = Color.lerp(room.colours.length > i ? room.colours[i] : Colors.white, Colors.white, 0.45)!;
      out.add((at, peak, colour));
      out.add(((at + 0.5) % 1.0, peak * 0.8, colour));
    }
    return out;
  }

  @override
  void paint(Canvas canvas, Size box) {
    if (strength <= 0) return;
    // Without a room to move in and with the light all the way up, it is the same
    // picture every frame: drawn once, kept as an image (see baked.dart). Both decks
    // of a booth share it.
    if (room == null && strength >= 1) {
      _still.of((box, size, drop, label)).draw(canvas, box, (box, size, drop, label), (c) => _paint(c, box));
      return;
    }
    _paint(canvas, box);
  }

  static final _still = BakedShelf(4);

  void _paint(Canvas canvas, Size box) {
    final middle = Offset(box.width / 2, box.height / 2 + drop);
    final r = size / 2;
    final disc = Rect.fromCircle(center: middle, radius: r);

    // What light does on vinyl. A groove is a tiny mirrored ridge running round the
    // record, so it only throws a lamp back at you where it runs at the right angle to
    // it — which, for rings about a centre, is along two opposite spokes. That is the
    // pair of bright wedges every record under a lamp has, fanning out from the label,
    // and it is why a straight stripe of gloss across a record never looks like one.
    //
    // Two lamps: a strong one up and to the left, a weaker one up and to the right.
    final colours = <Color>[];
    final stops = <double>[];
    // Each has a twin straight across the record, on the half that is behind the
    // covers. Not drawn: they would only show as a wedge cut off along the line the
    // record sinks into the deck at.
    // The first lobe's centre points up and to the left.
    final start = -2.20 - 0.125 * 2 * math.pi;
    // With the room lit, its lamps are the ones that count: the fixed pair steps back.
    final lit = room?.life ?? 0.0;
    final lobes = <(double, double, double, Color)>[
      (0.125, 0.105, 0.30 * strength * (1 - 0.5 * lit), Colors.white),   // the lamp
      (0.345, 0.070, 0.13 * strength * (1 - 0.5 * lit), Colors.white),   // the second lamp
      if (room != null && toLocal != null && lit > 0)
        for (final (at, peak, colour) in headLobes(room!, middle, r, start, toLocal!)) (at, 0.14, peak * strength, colour),
    ];
    _sweep(colours, stops, lobes);
    // Standing in the room: where the record is, so the wall gets its shadow.
    if (room != null && toLocal != null && placeAs != null) {
      // toLocal takes global to local; the outline goes the other way.
      final origin = -toLocal!(Offset.zero);
      final visible = Rect.fromLTRB(disc.left, disc.top, disc.right, disc.top + size * 0.62).shift(origin);
      final outline = RRect.fromRectAndRadius(visible, Radius.circular(r));
      room!.place(placeAs!, outline);
      room!.disc = RRect.fromRectAndRadius(disc.shift(origin), Radius.circular(r));
    }

    canvas.save();
    // Only where the record is actually drawn: the light cannot go on past the edge
    // the record fades out at.
    canvas.clipRect(Rect.fromLTRB(
        disc.left, disc.top, disc.right, disc.top + size * 0.62));
    // And only on the grooves: from the dead wax round the label out to the rim.
    final inner = r * math.max(label + 0.085, 0.36);
    canvas.drawPath(
      Path()
        ..fillType = PathFillType.evenOdd
        ..addOval(Rect.fromCircle(center: middle, radius: r * 0.992))
        ..addOval(Rect.fromCircle(center: middle, radius: inner)),
      Paint()
        // Turned with a matrix rather than by moving the start angle: a sweep that
        // starts below zero draws nothing at all on some renderers.
        ..shader = ui.Gradient.sweep(
          middle,
          colours,
          stops,
          TileMode.clamp,
          0,
          2 * math.pi,
          (Matrix4.identity()
                ..translateByDouble(middle.dx, middle.dy, 0, 1)
                ..rotateZ(start)
                ..translateByDouble(-middle.dx, -middle.dy, 0, 1))
              .storage,
        ),
    );
    // Each beam's own gleam on the vinyl: where a lamp's reflection sits on a black
    // glossy disc, the grooves stretch it into a soft bar along the radius — the
    // brightest part of the wedge — and as the head crosses the room the bar slides
    // across the record with it, out to the rim and off. That travelling gleam, and
    // the wedges turning under it, is what light moving over a record looks like.
    final rm = room;
    if (rm != null && toLocal != null && rm.life > 0) {
      for (final (i, h) in rm.heads.indexed) {
        final p = toLocal!(h.at) - middle;
        final d = p.distance;
        if (d < 1 || d > r * 1.7) continue;
        // On the disc while the beam is over it; off the rim, fading, as it leaves.
        final on = d <= r ? 1.0 : (1 - (d - r) / (r * 0.7)).clamp(0.0, 1.0);
        final at = middle + p * (math.min(d, r * 0.97) / d);
        final a = 0.42 * h.level * rm.life * on * strength;
        if (a < 0.01) continue;
        final colour = Color.lerp(rm.colours.length > i ? rm.colours[i] : Colors.white, Colors.white, 0.55)!;
        final angle = math.atan2(p.dy, p.dx);
        canvas.save();
        canvas.translate(at.dx, at.dy);
        canvas.rotate(angle);
        // Long along the radius, narrow across it.
        final long = r * 0.42, narrow = r * 0.11;
        canvas.drawOval(
            Rect.fromCenter(center: Offset.zero, width: long, height: narrow),
            Paint()
              ..blendMode = rm.onPaper ? BlendMode.srcOver : BlendMode.plus
              ..shader = ui.Gradient.radial(
                Offset.zero,
                long / 2,
                [colour.withValues(alpha: a), colour.withValues(alpha: a * 0.35), colour.withValues(alpha: 0)],
                const [0.0, 0.45, 1.0],
                TileMode.clamp,
                (Matrix4.identity()..scaleByDouble(1.0, narrow / long, 1.0, 1.0)).storage,
              )
              ..maskFilter = MaskFilter.blur(BlurStyle.normal, narrow * 0.35));
        canvas.restore();
      }
    }
    // The moulded rim catches the lamp as a bright thread along its edge: brightest
    // where it faces the lamp and gone by either end, the way a highlight on a curved
    // edge is. In one flat colour it stopped dead at both ends, a cut line on the rim.
    const rimMiddle = -2.20, rimSweep = 1.6;
    const rimStart = rimMiddle - rimSweep / 2;
    final rimPeak = math.min(1.0, 0.62 * strength);
    final rimWidth = math.max(1.2, r * 0.0075);
    canvas.drawArc(
      Rect.fromCircle(center: middle, radius: r - 1.2),
      rimStart,
      rimSweep,
      false,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = rimWidth
        ..maskFilter = MaskFilter.blur(BlurStyle.normal, rimWidth * 0.3)
        // Along the arc, turned to it the same way as the wedges above.
        ..shader = ui.Gradient.sweep(
          middle,
          [
            for (final f in const [0.0, 0.18, 0.62, 1.0, 0.62, 0.18, 0.0])
              Color.fromRGBO(255, 255, 255, rimPeak * f),
          ],
          const [0.0, 0.14, 0.32, 0.5, 0.68, 0.86, 1.0],
          TileMode.clamp,
          0,
          rimSweep,
          (Matrix4.identity()
                ..translateByDouble(middle.dx, middle.dy, 0, 1)
                ..rotateZ(rimStart)
                ..translateByDouble(-middle.dx, -middle.dy, 0, 1))
              .storage,
        ),
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(RecordLight old) =>
      old.size != size ||
      old.drop != drop ||
      old.label != label ||
      old.strength != strength ||
      old.room != room;
}

/// A reflection under something, on a surface that is barely there.
///
/// The stage had a shadow under the sleeve once and it read as a dark blob. This is
/// the other way of saying the same thing — that the record is standing on something —
/// and it works because it is almost invisible: a short, flipped, quickly fading copy,
/// dim enough that you would not point at it, and missed if it were gone.
class Mirror extends StatelessWidget {
  const Mirror({
    super.key,
    required this.child,
    required this.size,
    this.depth = defaultDepth,
    this.strength = 0.28,
  });

  /// How much of the height is reflected, and how much room to leave for it.
  ///
  /// A quarter. A whole mirrored copy is a puddle and a third of one reached far
  /// enough down the screen to sit behind the song's title — but a sixth, dimmed to
  /// almost nothing, was a thing you had to be told was there. This is the inch of
  /// light a record picks up from whatever it is standing on, and it is meant to be
  /// seen.
  static const double defaultDepth = 0.24;

  final Widget child;
  final double size;
  final double depth;

  /// How bright the brightest part of it is — the edge touching the record.
  final double strength;

  /// Where the fade is sampled. Enough points that a straight line between any two of
  /// them is indistinguishable from the curve.
  static const List<double> fadeStops = [0.0, 0.15, 0.3, 0.45, 0.6, 0.75, 0.9, 1.0];

  /// How much of the reflection is left, [t] of the way down it.
  ///
  /// A smoothstep, and it took three goes to arrive at one. A straight ramp to zero has
  /// a corner at the end, and the eye finds that corner and reads it as the bottom edge
  /// of a picture — which is the one thing a reflection must not have. Replacing it
  /// with a steep decay hid the corner but spent the whole visible fade in the first
  /// third of the band, so the reflection appeared to stop short and the rest of it was
  /// already invisible.
  ///
  /// This is flat at the top, steepest through the middle, and levels into nothing at
  /// the very bottom: its slope is zero at both ends, which is what fading out means
  /// and what neither of the others did.
  static double fadeAt(double t) => 1 - t * t * (3 - 2 * t);

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: size,
      height: size * depth,
      child: ShaderMask(
          blendMode: BlendMode.dstIn,
          shaderCallback: (bounds) => LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [
              for (final t in fadeStops)
                Colors.white.withValues(alpha: strength * fadeAt(t)),
            ],
            stops: fadeStops,
          ).createShader(bounds),
          // Clipped *inside* the mask, which is the whole of the white fringe.
          //
          // A ShaderMask paints its shader over its own rectangle and nothing else, and
          // dstIn leaves anything outside that rectangle alone — so the rest of the
          // reflected cover, which is a whole album tall, sat below at full brightness.
          // A clip on the outside cut it at the same line the mask ends on, and the
          // antialiased edge of that clip kept a sliver of it: one bright row, exactly
          // where the reflection is meant to have faded to nothing. Clipping first
          // means there is no unmasked content for the edge to keep.
          child: ClipRect(
            child: OverflowBox(
            alignment: Alignment.topCenter,
            maxHeight: size,
            // Flipped about its own middle, so the copy stays in the box and its top
            // edge is the record's bottom edge — which is what a reflection is.
            //
            // Flipping about the top sent the whole copy *upwards* instead, out of
            // this box and straight over the cover above it, so every sleeve was
            // wearing an upside-down picture of itself across its bottom third.
            child: Transform(
              alignment: Alignment.center,
              transform: Matrix4.identity()..scaleByDouble(1.0, -1.0, 1.0, 1.0),
              child: child,
            ),
          ),
          ),
        ),
    );
  }
}
