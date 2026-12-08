// The splat room: a Gaussian splat scan of a room (a 3DGS .ply on this computer,
// state/show/show_splat.dart's SplatSpec) drawn by the native stage
// (native/stage/src/splat.h) round the dancers, by their camera — the scene
// `splat-room` is the dancers' (show_dance.dart, the sim `dance.room`), so the room's
// camera is the dancers' camera, cut for cut and sweep for sweep.
//
// The dancers are drawn first and leave their depth; the room is laid over them
// sorted back to front, each splat tested against that depth: a dancer hides what is
// behind them, and the splats in front of a dancer lie over them.
//
// This side keeps the beat: what sets it off (the kick, the snare, the low end, every
// beat, the energy), a hit held for [SplatSpec.decay] beats, and the ring — born on
// each hit at [SplatSpec.near] metres from the camera and running out at
// [SplatSpec.speed] metres a beat — and hands the stage how hard to touch the
// colours and the places this frame.
//
// The Flutter stage (a Mac, an iPhone, the web) cannot draw the room: there the
// dancers dance on black.
import 'dart:math' as math;

import 'package:flutter/painting.dart';

import '../../state/show/show_splat.dart';
import '../../state/show/show_state.dart';
import 'native_stage.dart';

class SplatStage {
  double _env = 0, _ringAge = 99, _srcWas = 0;
  int? _beatWas;
  String? _asked;

  /// The scan the stage has been asked for (it reads it once; asking again is
  /// nothing).
  static void want(String path) => NativeStage.instance?.splatLoad(path);

  /// How far the stage has got with the scan: 0 none, 1 reading, 2 ready, -1 failed;
  /// and where it lies, once ready.
  static (int, SplatFacts?) facts() => NativeStage.instance?.splatInfo() ?? (0, null);

  /// Whether this stage can draw a room at all.
  static bool get drawable => NativeStage.instance?.splats ?? false;

  /// The beat's hit, 0..1, from [s]'s source.
  static double source(SplatSpec s, ShowState st, double beats) {
    final f = st.flat;
    return switch (s.source) {
      SplatSource.kick => st['kick'].clamp(0.0, 1.0),
      SplatSource.snare => (f['dyn.hit.snare'] ?? st['snare']).clamp(0.0, 1.0),
      SplatSource.bass => (f['dyn.band.low'] ?? 0).clamp(0.0, 1.0),
      SplatSource.beat => st.master.playing ? math.exp(-(beats - beats.floorToDouble()) * 6) : 0.0,
      SplatSource.energy => st['intensity'].clamp(0.0, 1.0),
    };
  }

  /// kSplat's floats for this frame (splat.h's SplatRoom::draw), or null while there
  /// is no scan to draw. [tint] is what the tint pulls toward.
  List<double>? frame(SplatSpec s, ShowState st, double dt, double beats, Color tint) {
    if (!s.on) return null;
    if (_asked != s.path) {
      _asked = s.path;
      want(s.path);
    }
    final (state, facts) = SplatStage.facts();
    if (state != 2 || facts == null) return null;

    final bpm = (st.master.bpm ?? 120).clamp(40.0, 220.0);
    final beatSec = 60 / bpm;
    final src = source(s, st, beats);
    // The hit: up at once, down over its decay.
    final fall = math.exp(-dt / math.max(0.02, s.decay * beatSec));
    _env = math.max(src, _env * fall);
    // The ring: a new one on each hit (the source up past a half from under a third,
    // or each beat where the beat is the source).
    final bi = beats.floor();
    final hit = s.source == SplatSource.beat ? (st.master.playing && _beatWas != null && bi != _beatWas) : (src > 0.5 && _srcWas < 0.35);
    _beatWas = bi;
    if (src > 0.5 || src < 0.35) _srcWas = src;
    _ringAge = hit ? 0 : _ringAge + dt / beatSec;
    final ringFade = math.exp(-_ringAge / math.max(0.05, s.decay * 2));
    final k = s.reach == SplatReach.ring ? ringFade : _env;

    final fit = SplatFit.of(s, facts);
    final moveScale = switch (s.move) {
      SplatMove.push => 0.3,
      SplatMove.scatter => 0.06,
      SplatMove.swell => 0.5,
      SplatMove.lift => 0.25,
      SplatMove.none => 0.0,
    };
    final near = math.min(s.near, s.far - 0.1), far = math.max(s.far, s.near + 0.1);
    return [
      ...fit.rot,
      fit.scale,
      ...fit.offset,
      s.cut,
      s.shine ? 3 : 0,
      s.reach.index.toDouble(),
      near,
      far,
      s.near + _ringAge * s.speed,
      s.width,
      s.colour == SplatColour.none ? 0 : s.colourAmount * k,
      s.move == SplatMove.none ? 0 : s.moveAmount * moveScale * k,
      s.colour.index.toDouble(),
      s.move.index.toDouble(),
      tint.r,
      tint.g,
      tint.b,
      st.now.millisecondsSinceEpoch / 1000 % 10000,
    ];
  }
}
