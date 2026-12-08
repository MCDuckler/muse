// The dancer: a photogrammetry scan of a person, rigged, put through motion capture
// and drawn live in 3D on the record's grid (show_dance_rig.dart, show_dance_draw.dart).
//
// A move is a loop of capture beats, its poses sampled eight times a beat, so it is
// played by the deck's beat — index and phase — and the steps land on the record's
// beats at any tempo; a seek lands on the same step. A record far off a capture's
// tempo dances it at half or double time.
//
// The choreography, two bars at a time (show_meme.dart's moods):
//
//   sleep   a breakdown, a quiet intro or outro, a paused deck: the calm moves at
//           half time, alone, the camera drifting round.
//   wake    the build: the moves warm toward big as the drop nears, the camera
//           pushing in and circling faster, a whip round on the last beat.
//   rage    the drop: the big moves, cut onto with a flash; others join — a trio, a
//           line doing the wave, a crowd round the dancer; the camera cuts by the bar.
//   vibe    between: the middle moves, glides between angles.
//
// Which moves: the tier for the mood, then a flavour for the record (two styles of
// the bank's seven it leans on), the tempo (a move whose capture is near the
// record's, or its half or double, dances truest), and what came lately. The next
// move starts at the beat of it whose pose — and whose motion — is nearest what the
// dancer is doing, and plays whole from there while what is left of the old pose
// fades out of it over a beat or two (DanceCarry: the body keeps its momentum, the
// new move keeps its steps), longer the further apart the two were.
//
// The company dances routines, a slot at a time (DanceRoutine): all in unison, a
// wave rippling out from the lead, a canon a beat or two behind, split between two
// moves, or call and answer — each half holding a pose while the other dances. Small
// sets change formation now and then, gliding to their new places on the beat. And
// couples: the bank's duets are two people captured dancing together (a salsa
// couple, a chicken dance side by side); the lead dances one half and a partner the
// other, where they stood, or three couples at once.
// Every choice is hashed from the record and the slot, so a record dances the same
// way twice.
//
// The dancers: two photogrammetry scans, Chris and Joe — picked in the show panel
// (ShowMacros.dancer), or "mix": each record one of them leading, the other in the
// company. Both dance the same moves, retargeted onto each ahead
// (tools/show-dance), drawn at a person's height.
//
// The stages (the scene's sim kind):
//
//   dance.disco    a lit floor of tiles chasing the beat, a mirror ball and its flecks.
//   dance.neon     a void with a scrolling grid and a low sun; the dancer black inside
//                  a neon line, echoed by ghosts of a moment ago on the drop.
//   dance.shadow   a lamp low in front, the dancer's shadow huge on a plain backdrop;
//                  three coloured lamps and three shadows on the drop.
//   dance.art      renderings: a silhouette, light trails, text, dither, a
//                  chronophotograph (DanceArt).
import 'dart:io' show Platform;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/show/show_pool.dart' show MovePool, QualityPool, StylePool, pickByWeight;
import '../../state/show/show_rig.dart' show Figure, Ground;
import '../../state/show/show_state.dart';
import '../../state/show/show_tune.dart';
import 'show_canvas.dart' show StagePrograms;
import 'show_common.dart' show crtInk, crtPaper, setFxKnobs, styleIsStage, tunedCell;
import 'show_dance_draw.dart';
import 'show_dance_rig.dart';
import 'show_dance_surface.dart';
import 'show_meme.dart' show MemeClock;
import 'show_meme_bank.dart' show MemeMood, memeHash;
import 'show_sims.dart';
import 'show_splat.dart';
import 'stage_camera.dart';

export 'show_dance_rig.dart' show DanceMove, DanceTier, DanceStyle;

/// Who dances: the dancer alone, or with others. Grid, ring and army are big — a
/// grid of dancers evenly spaced, a ring round the lead, an army in rows behind — and
/// only where the bodies are drawn on the GPU (the native stage). A couple is the
/// lead and a partner dancing a duet's two halves; couples three of them.
enum DanceTroupe { solo, duo, trio, line, crowd, grid, ring, army, couple, couples }

/// What the company does with the lead's dancing in a slot:
///
///   unison   the same steps at the same time;
///   wave     the same steps rippling out from the lead, a quarter beat a place
///            (an eighth in a big set);
///   canon    the same steps a beat behind, the next ones two — a round;
///   split    half the company dancing a move of its own;
///   answer   call and answer: two halves taking four beats each, the one holding
///            the pose it was in while the other dances (the lead dances through).
enum DanceRoutine { unison, wave, canon, split, answer }

/// Where the camera is: in front of the dancer, a few ways framed, and still.
///
/// The stylised stage adds three extreme wide angles (a ~110° lens, half a metre to
/// three quarters away, still a fixed camera): from the floor looking up the body, from just above
/// looking down on it, and face on, close enough that the hands and the head loom.
///
/// And two fisheyes: drawn through a 120° straight lens and bent into a fisheye after
/// (dance_fx.frag's mode 7) — face on, close, and from the floor.
enum DanceShot { full, front, medium, close, wide, extremeLow, extremeHigh, extremeFront, fisheye, fisheyeLow }

/// How the dancer scene (dance.art) renders the dancers, a section at a time:
///
///   mono     a flat silhouette, light on black — the shadow-play of the Bad Apple
///            video on the white background (by the difference), a window onto
///            MilkDrop through a keyhole — a chorus line of them at its height;
///   trails   a clay figure in the dark, ribbons of light swept behind its hands,
///            feet and head over the last beat or two;
///   ascii    the figure as text, each cell's brightness a glyph;
///   dither   one bit: the lit, textured figure in ordered dither, ink and paper;
///   chrono   a chronophotograph: the figure stamped every half beat (every quarter
///            in a drop), the older stamps darker behind the newest;
///   contour  a topographic map of the figures' light, lines of equal brightness;
///   halftone two inks screened at two angles, a riso print on dark paper;
///   thermal  a heat camera's false colour;
///   lines    a ridgeline plot: lines across the picture lifted by the light;
///   fluid    the figures in chrome in a coloured fluid, pushing it away as they
///            move (the native stage only);
///   viewports a model editor's grid of viewports, a dancer front on in each, every
///            model dancing the same moves, the selection stepping on the beat (the
///            native stage only);
///   plain    the models as they are: textured, in a plain light, on whatever the
///            background is (white, MilkDrop…) — no stage, no floor, no style;
///   disco    an LED floor that plays the record: every step lights the tile it
///            lands on, a kick rings out from the lead, a snare scatters sparks, the
///            bass breathes the floor and the wall; a pattern a section under it.
/// The figures are chrome throughout (the "clay" ones were porcelain).
enum DanceArt { mono, trails, ascii, dither, chrono, contour, halftone, thermal, lines, fluid, viewports, plain, disco, crt, slit, dust }

/// The renderings finished by dance_fx.frag, and its mode for each.
const danceFxMode = {DanceArt.ascii: 1, DanceArt.dither: 2, DanceArt.contour: 3, DanceArt.halftone: 4, DanceArt.thermal: 5, DanceArt.lines: 6, DanceArt.crt: 8};

/// The dance's arithmetic, apart from any drawing.
class DanceClock {
  const DanceClock._();

  /// Track beats in a slot: one choice of move, troupe and shot — four bars, the
  /// move's eight beats twice: a move danced long enough to read as dancing, not a
  /// reel of them.
  static const slotBeats = 16;

  /// How far [beats] is past the record's beat a move danced at [rate] counts from:
  /// the beat, or at half time (and slower) the first of its pair.
  static double sinceBeat(double beats, double rate) {
    final period = rate < 1 ? 1 / rate : 1.0;
    return beats - (beats / period).floorToDouble() * period;
  }

  /// How many moves of a tier a record dances: its own few, chosen once for it.
  static const vocabulary = 5;

  /// [pool] narrowed to the record's own [vocabulary] — a weighted draw without
  /// putting back, by dice that are the record's ([salt]) and the move's: the same
  /// few every time the record plays, the likelier ones likelier to be among them.
  static List<(DanceMove, double)> ownMoves(List<(DanceMove, double)> pool, int salt) {
    if (pool.length <= vocabulary) return pool;
    final keyed = [
      for (final (m, w) in pool) (m, w, math.pow(memeHash(salt % 9973, _idHash(m.id) % 99991, 13).clamp(1e-9, 1.0), 1 / w).toDouble()),
    ]..sort((a, b) => b.$3.compareTo(a.$3));
    return [for (final (m, w, _) in keyed.take(vocabulary)) (m, w)]..sort((a, b) => b.$2.compareTo(a.$2));
  }

  static int _idHash(String id) {
    var h = 0x811c9dc5;
    for (final c in id.codeUnits) {
      h = ((h ^ c) * 0x01000193) & 0x7fffffff;
    }
    return h;
  }

  /// Capture beats danced per track beat: 1, or half/double time when the record
  /// is far off the capture's tempo. A sleeping record dances at half again.
  static double rate(double trackBpm, double moveBpm, {bool sleep = false}) {
    final q = trackBpm / moveBpm;
    var r = q > 1.45 ? 0.5 : (q < 0.7 ? 2.0 : 1.0);
    if (sleep) r /= 2;
    return r;
  }

  /// How true [move] dances to a record at [trackBpm], 0..1: 1 where the capture's
  /// tempo (or its half or double) is the record's, falling off as it is stretched
  /// ([width] in octaves).
  static double tempoFit(double trackBpm, DanceMove move, {double width = 0.16}) {
    final played = trackBpm * rate(trackBpm, move.bpm);
    final l = math.log(played / move.bpm) / math.ln2;
    return math.exp(-l * l / (2 * width * width));
  }

  /// How far a pumping move may be sped up or slowed on techno: steps danced on the
  /// beat (a shuffle, a running man caught at 100) still read at a club's 130.
  static const technoStretch = 0.32;

  /// Which tier of moves the mood dances: calm asleep, big in the drop, warming
  /// through a build ([wakeK] 0..1 toward the drop), middle otherwise — a little
  /// higher on a loud record.
  static DanceTier tier(MemeMood mood, {double wakeK = 0, double energy = 0.5, double dice = 0}) => switch (mood) {
        MemeMood.sleep => DanceTier.low,
        MemeMood.rage => DanceTier.high,
        MemeMood.wake => wakeK > 0.66 ? DanceTier.high : (wakeK > 0.2 || dice < 0.5 ? DanceTier.mid : DanceTier.low),
        MemeMood.vibe => energy > 0.75 && dice < 0.35 ? DanceTier.high : (energy < 0.35 && dice < 0.4 ? DanceTier.low : DanceTier.mid),
      };

  /// A record to dance to as to techno: four to the floor at a club's tempo, few
  /// words. It wants the steady grooves, pumping on the beat, and hardly any of
  /// the party pieces.
  static bool techno(double bpm, double vocal) => bpm >= 118 && bpm <= 160 && vocal < 0.4;

  /// How much a record leans on each style. Groove always. On techno, groove all but
  /// alone. Otherwise two more by the record, and the tempo's own (a swing's bounce,
  /// a salsa's quick count). The calm ones only asleep. The fun ones — the party
  /// pieces, the cartoon — rare, and a little likelier on a sung hook, where they fit.
  static Map<DanceStyle, double> flavour(int salt, double bpm, MemeMood mood, {bool hook = false, bool techno = false}) {
    final calm = mood == MemeMood.sleep ? 1.6 : 0.04;
    if (techno) {
      return {
        DanceStyle.groove: 3.0,
        DanceStyle.latin: 0.25,
        DanceStyle.folk: 0.2,
        DanceStyle.swing: 0.08,
        DanceStyle.toon: 0.04,
        DanceStyle.party: hook ? 0.1 : 0.02,
        DanceStyle.calm: calm,
      };
    }
    final w = <DanceStyle, double>{
      DanceStyle.groove: 1.2,
      DanceStyle.latin: 0.45,
      DanceStyle.folk: 0.4,
      DanceStyle.swing: 0.25,
      DanceStyle.toon: 0.04,
      DanceStyle.party: hook ? 0.25 : 0.02,
      DanceStyle.calm: calm,
    };
    const leaning = [DanceStyle.latin, DanceStyle.folk, DanceStyle.swing, DanceStyle.groove];
    final a = leaning[(memeHash(salt % 9973, 11, 5) * leaning.length).floor() % leaning.length];
    final b = leaning[(memeHash(salt % 9973, 13, 7) * leaning.length).floor() % leaning.length];
    // A record dances mostly one way: its leaning, and a little of a second.
    w[a] = w[a]! * 4;
    w[b] = w[b]! * 1.6;
    if (bpm >= 112 && bpm <= 136) w[DanceStyle.swing] = w[DanceStyle.swing]! * 1.5;
    if (bpm < 110) w[DanceStyle.latin] = w[DanceStyle.latin]! * 1.5;
    if (bpm > 150) w[DanceStyle.folk] = w[DanceStyle.folk]! * 1.4;
    return w;
  }

  /// The moves worth dancing next, best first with their weights: [tier]'s, by the
  /// record's [flavour], by tempo, the [recent] ones held back.
  /// On [techno] the moves that pump on the beat (DanceMove.pulse) and keep the
  /// record's tempo count for more.
  /// A duet's halves are danced only as a couple: [duo] the leads' halves alone.
  static List<(DanceMove, double)> pool(List<DanceMove> moves, DanceTier tier, Map<DanceStyle, double> flavour, double bpm,
      {List<String> recent = const [], bool techno = false, bool duo = false}) {
    final out = <(DanceMove, double)>[];
    for (final m in moves) {
      if (duo ? (m.duo == null || m.part != 0) : m.duo != null) continue;
      final d = (m.tier.index - tier.index).abs();
      final fit = tempoFit(bpm, m, width: techno && m.pulse >= DanceRig.minPulseShift ? technoStretch : 0.16);
      // On techno the pumping moves most of all: the beat is what is danced.
      var w = (d == 0 ? 1.0 : (d == 1 ? 0.12 : 0.015)) * (flavour[m.style] ?? 0.3) * (techno ? (0.1 + fit) * (0.15 + 3 * m.pulse * m.pulse) : 0.2 + fit);
      final r = recent.indexOf(m.id);
      if (r >= 0) w *= r == recent.length - 1 ? 0 : 0.15;
      if (w > 0) out.add((m, w));
    }
    out.sort((a, b) => b.$2.compareTo(a.$2));
    return out;
  }

  /// One of [pool] by its weights, by the dice [d] (0..1).
  static DanceMove? draw(List<(DanceMove, double)> pool, double d) {
    if (pool.isEmpty) return null;
    final total = pool.fold<double>(0, (s, e) => s + e.$2);
    var x = d * total;
    for (final (m, w) in pool) {
      x -= w;
      if (x <= 0) return m;
    }
    return pool.last.$1;
  }

  /// The beats of [move] a dancer may step into it on: the bar's halves.
  static List<int> entries(DanceMove move) => [for (var e = 0; e < move.beats; e += 2) e];

  /// Who dances slot [slot] in [mood]: often company — a partner, a trio, a line,
  /// in a drop's height a crowd — and alone mostly when it is quiet.
  static DanceTroupe troupe(MemeMood mood, int salt, int slot, {double heat = 1, bool big = false}) {
    final d = memeHash(salt % 9973, slot, 23);
    DanceTroupe by(List<(double, DanceTroupe)> odds) => odds.firstWhere((o) => d < o.$1, orElse: () => odds.last).$2;
    // With the bodies on the GPU, the big sets join in: a ring in the calm, rows
    // building, a grid or an army in the drop.
    if (big) {
      return switch (mood) {
        MemeMood.sleep => by([(0.55, DanceTroupe.solo), (0.8, DanceTroupe.duo), (1, DanceTroupe.ring)]),
        MemeMood.wake => by([(0.3, DanceTroupe.solo), (0.5, DanceTroupe.duo), (0.7, DanceTroupe.trio), (0.85, DanceTroupe.army), (1, DanceTroupe.ring)]),
        MemeMood.rage => heat < 0.7
            ? by([(0.25, DanceTroupe.trio), (0.45, DanceTroupe.line), (0.75, DanceTroupe.army), (1, DanceTroupe.grid)])
            : by([(0.35, DanceTroupe.grid), (0.6, DanceTroupe.army), (0.75, DanceTroupe.crowd), (0.9, DanceTroupe.ring), (1, DanceTroupe.line)]),
        MemeMood.vibe => by([(0.2, DanceTroupe.solo), (0.35, DanceTroupe.duo), (0.5, DanceTroupe.trio), (0.65, DanceTroupe.ring), (0.82, DanceTroupe.army), (1, DanceTroupe.grid)]),
      };
    }
    return switch (mood) {
      MemeMood.sleep => by([(0.75, DanceTroupe.solo), (1, DanceTroupe.duo)]),
      MemeMood.wake => by([(0.45, DanceTroupe.solo), (0.75, DanceTroupe.duo), (1, DanceTroupe.trio)]),
      MemeMood.rage => heat < 0.7
          ? by([(0.2, DanceTroupe.solo), (0.5, DanceTroupe.duo), (0.8, DanceTroupe.trio), (1, DanceTroupe.line)])
          : by([(0.1, DanceTroupe.solo), (0.3, DanceTroupe.trio), (0.6, DanceTroupe.line), (1, DanceTroupe.crowd)]),
      MemeMood.vibe => by([(0.3, DanceTroupe.solo), (0.6, DanceTroupe.duo), (0.85, DanceTroupe.trio), (1, DanceTroupe.line)]),
    };
  }

  /// The company as couples, now and then, where the bank has duets: a partner for
  /// the lead instead of a second dancer, three couples instead of a set — likelier
  /// on a record that leans latin, never asleep.
  static DanceTroupe paired(DanceTroupe t, MemeMood mood, Map<DanceStyle, double> flavour, int salt, int slot) {
    if (mood == MemeMood.sleep) return t;
    final total = flavour.values.fold<double>(0, (a, b) => a + b);
    final latin = total > 0 ? (flavour[DanceStyle.latin] ?? 0) / total : 0.0;
    final d = memeHash(salt % 9973, slot, 59);
    return switch (t) {
      DanceTroupe.duo => d < 0.2 + latin ? DanceTroupe.couple : t,
      DanceTroupe.trio || DanceTroupe.line || DanceTroupe.crowd => d < 0.08 + 0.5 * latin ? DanceTroupe.couples : t,
      DanceTroupe.army || DanceTroupe.grid => d < 0.06 + 0.25 * latin ? DanceTroupe.couples : t,
      _ => t,
    };
  }

  static bool isPaired(DanceTroupe t) => t == DanceTroupe.couple || t == DanceTroupe.couples;

  /// The company's routine for slot [slot].
  static DanceRoutine routine(DanceTroupe t, int salt, int slot) {
    final d = memeHash(salt % 9973, slot, 67);
    final pick = switch (t) {
      DanceTroupe.solo || DanceTroupe.couple => const [DanceRoutine.unison],
      // Mostly together: a company in step reads as a crew; the canons, the waves,
      // the split and the answers now and then.
      DanceTroupe.duo => const [DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.canon, DanceRoutine.split],
      DanceTroupe.couples => const [DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.canon, DanceRoutine.answer, DanceRoutine.unison],
      DanceTroupe.trio => const [DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.canon, DanceRoutine.split, DanceRoutine.answer],
      DanceTroupe.line => const [DanceRoutine.unison, DanceRoutine.wave, DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.canon, DanceRoutine.split, DanceRoutine.answer],
      DanceTroupe.crowd => const [DanceRoutine.unison, DanceRoutine.unison, DanceRoutine.split, DanceRoutine.wave, DanceRoutine.unison, DanceRoutine.answer],
      DanceTroupe.grid || DanceTroupe.army || DanceTroupe.ring => const [
          DanceRoutine.unison,
          DanceRoutine.unison,
          DanceRoutine.wave,
          DanceRoutine.unison,
          DanceRoutine.split,
          DanceRoutine.answer,
          DanceRoutine.unison
        ],
    };
    return pick[(d * pick.length).floor() % pick.length];
  }

  /// Which of a small set's formations slot [slot] stands in (0 the one it walked in
  /// as): it changes every so often, not every slot.
  static int formation(DanceTroupe t, int salt, int slot) {
    final count = switch (t) {
      DanceTroupe.duo => 3,
      DanceTroupe.trio || DanceTroupe.line || DanceTroupe.couples => 4,
      _ => 1,
    };
    if (count == 1) return 0;
    final d = memeHash(salt % 9973, slot ~/ 2, 71);
    return d < 0.45 ? 0 : 1 + ((d - 0.45) / 0.55 * (count - 1)).floor().clamp(0, count - 2);
  }

  /// The camera for cut [cut] in [mood]: always from the front, framed wider or
  /// closer; the whole troupe when there is one. [weight] leans each framing (the
  /// camera's rules, StylePool.shot); where it has every one the mood and the troupe
  /// allow at nought, any other it has not, else the front.
  static DanceShot shot(MemeMood mood, int salt, int cut, DanceTroupe troupe, {bool art = false, double Function(DanceShot)? weight}) {
    final d = memeHash(salt % 9973, cut, 41);
    // The stylised stage draws `full` as `front`: weighed as it is drawn. (All at 1,
    // a pick by weight is the plain pick: the hash's place in the list.)
    double w(DanceShot s) => weight == null ? 1 : weight(art && s == DanceShot.full ? DanceShot.front : s);
    // The stylised stage's extreme wide angles: most in a drop, never asleep.
    if (art) {
      final e = memeHash(salt % 9973, cut, 43);
      if (e < _extremeOdds(mood)) {
        final x = pickByWeight([for (final s in _extremes) (s, w(s))], d);
        if (x != null) return x;
      }
    }
    return pickByWeight([for (final s in _candidates(mood, troupe)) (s, w(s))], d) ??
        pickByWeight([for (final s in const [DanceShot.front, DanceShot.medium, DanceShot.wide, DanceShot.close]) (s, w(s))], d) ??
        DanceShot.front;
  }

  static double _extremeOdds(MemeMood mood) => switch (mood) {
        MemeMood.rage => 0.55,
        MemeMood.wake => 0.4,
        MemeMood.vibe => 0.35,
        MemeMood.sleep => 0.0,
      };

  static const _extremes = [
    DanceShot.extremeLow,
    DanceShot.fisheye,
    DanceShot.extremeFront,
    DanceShot.fisheyeLow,
    DanceShot.extremeHigh,
    DanceShot.fisheye,
  ];

  /// The framings the mood and the troupe allow, as often as each comes.
  static List<DanceShot> _candidates(MemeMood mood, DanceTroupe troupe) {
    if (troupe == DanceTroupe.line || troupe == DanceTroupe.crowd || troupe == DanceTroupe.couples) {
      return const [DanceShot.wide, DanceShot.wide, DanceShot.wide, DanceShot.full];
    }
    if (isBig(troupe)) return const [DanceShot.front, DanceShot.front, DanceShot.front, DanceShot.full, DanceShot.full];
    return switch (mood) {
      MemeMood.sleep => const [DanceShot.full, DanceShot.front],
      MemeMood.wake => const [DanceShot.front, DanceShot.medium],
      MemeMood.rage => const [DanceShot.full, DanceShot.front, DanceShot.medium, DanceShot.close],
      MemeMood.vibe => const [DanceShot.full, DanceShot.front, DanceShot.full, DanceShot.medium, DanceShot.close],
    };
  }

  /// The stylised stage's rendering for its [n]th section in [mood]: the calm ones
  /// asleep, the moving ones in a drop, any between; never [not] again.
  static DanceArt art(MemeMood mood, int salt, int n, {DanceArt? not, bool gpu = false}) {
    final pool = [
      for (final a in switch (mood) {
        MemeMood.sleep => [DanceArt.mono, DanceArt.ascii, DanceArt.dither, DanceArt.contour, DanceArt.lines, DanceArt.fluid, DanceArt.plain],
        MemeMood.wake => [DanceArt.ascii, DanceArt.dither, DanceArt.trails, DanceArt.mono, DanceArt.halftone, DanceArt.thermal, DanceArt.lines, DanceArt.viewports, DanceArt.plain, DanceArt.disco],
        MemeMood.rage => [DanceArt.trails, DanceArt.chrono, DanceArt.mono, DanceArt.thermal, DanceArt.halftone, DanceArt.fluid, DanceArt.viewports, DanceArt.plain, DanceArt.disco],
        MemeMood.vibe => DanceArt.values,
      })
        // The image treatments (ascii, dither, halftone, thermal, lines, contour) are
        // the conductor's (the frame's rig's treatment, state/show/show_engine.dart),
        // as for every scene: this clock picks the stage's own — those switched on,
        // and that the rules let stand on the ground on now; the GPU-only ones where
        // there is no GPU.
        if (!treatmentFxMode.containsKey(a.name) && StylePool.allows(Figure.dancers, a.name) && (gpu || (a != DanceArt.fluid && a != DanceArt.viewports))) a,
    ];
    if (pool.isEmpty) return not ?? DanceArt.plain;
    final d = memeHash(salt % 9973, n, 97);
    // As likely as the hands want each (how often: rarely, normal, often).
    var a = StylePool.pick(pool, d, (x) => StylePool.weight(Figure.dancers, x.name))!;
    if (a == not && pool.length > 1) a = pool[(pool.indexOf(a) + 1) % pool.length];
    return a;
  }

  static bool isBig(DanceTroupe t) => t == DanceTroupe.grid || t == DanceTroupe.ring || t == DanceTroupe.army;

  /// How many beats a camera holds: long, and a little shorter in the drop.
  static int hold(MemeMood mood) => switch (mood) {
        MemeMood.rage => 8,
        MemeMood.sleep => 32,
        _ => 16,
      };
}

/// A camera placed: round the dancer by [yaw] (0 straight in front), at [height],
/// [dist] away, looking at [aim] high, [fov] wide, its horizon tipped by [roll].
class DanceFrame {
  const DanceFrame(this.yaw, this.height, this.dist, this.aim, this.fov, [this.roll = 0, this.ahead = 0]);
  final double yaw, height, dist, aim, fov, roll;

  /// How far behind the lead (away from the camera) the camera looks: the middle of a
  /// big set.
  final double ahead;

  static DanceFrame of(DanceShot s, DanceTroupe t) {
    // The extreme wide angles: close to the lead whatever the company — in a big set
    // the rows behind rush away into the distance.
    switch (s) {
      // Close enough that the body fills the picture and breaks out of it: the lens's
      // width is in the perspective, not in empty room round a small figure.
      case DanceShot.extremeLow:
        return const DanceFrame(0.16, 0.12, 0.72, 1.35, 1.95, 0.07);
      case DanceShot.extremeHigh:
        return const DanceFrame(-0.14, 1.95, 0.62, 1.2, 1.92, -0.05);
      case DanceShot.extremeFront:
        return const DanceFrame(0.0, 1.3, 0.58, 1.15, 1.95);
      // The fisheyes: the straight lens a full 120° (the bend needs it), close in.
      case DanceShot.fisheye:
        return const DanceFrame(0.06, 1.25, 0.72, 1.05, fisheyeFov, 0.1);
      case DanceShot.fisheyeLow:
        return const DanceFrame(0.14, 0.18, 0.66, 1.25, fisheyeFov, 0.06);
      default:
        break;
    }
    // The big sets from the front and above, so every row shows: still a front view.
    if (DanceClock.isBig(t)) {
      // Looking down onto the middle of the set, so the rows behind stand clear of the
      // ones in front.
      final ahead = switch (t) {
        DanceTroupe.grid => 3.2,
        DanceTroupe.army => 2.6,
        _ => 0.6,
      };
      return switch (s) {
        DanceShot.full => DanceFrame(0.2, 7.0, 10.5, 0.3, 0.6, 0, ahead),
        _ => DanceFrame(0.0, 6.2, 10.0, 0.4, 0.6, 0, ahead),
      };
    }
    final wide = t == DanceTroupe.solo ? 1.0 : (t == DanceTroupe.duo || t == DanceTroupe.trio || t == DanceTroupe.couple ? 1.3 : 1.6);
    return switch (s) {
      DanceShot.full => DanceFrame(0.3, 1.3, 4.4 * wide, 0.95, 0.62),
      DanceShot.front => DanceFrame(0.0, 1.2, 4.1 * wide, 0.95, 0.62),
      DanceShot.medium => const DanceFrame(0.15, 1.3, 3.3, 1.02, 0.6),
      DanceShot.close => const DanceFrame(0.1, 1.45, 2.5, 1.2, 0.6),
      DanceShot.wide || _ => DanceFrame(0.1, 1.6, 4.6 * wide, 0.85, 0.62),
    };
  }

  /// The straight lens a fisheye shot is drawn through, and the fisheye's angle at
  /// the picture's top edge.
  static const fisheyeFov = 2.094; // 120°: past its 60° the fisheye's circle is black
  static const fisheyeEdge = 1.25; // 72° at the top edge: the lens's circle shows, the middle looms

  static bool isFisheye(DanceShot s) => s == DanceShot.fisheye || s == DanceShot.fisheyeLow;

  static DanceFrame lerp(DanceFrame a, DanceFrame b, double t) {
    double l(double x, double y) => x + (y - x) * t;
    return DanceFrame(l(a.yaw, b.yaw), l(a.height, b.height), l(a.dist, b.dist), l(a.aim, b.aim), l(a.fov, b.fov), l(a.roll, b.roll), l(a.ahead, b.ahead));
  }

  /// Where [s] has taken this framing (CameraSweep): never below the floor.
  DanceFrame swept(SweepMove s) => s == CameraSweep.none
      ? this
      : DanceFrame(yaw + s.yaw, math.max(0.08, height + s.rise * dist), dist * s.dist, aim, fov, roll + s.roll, ahead);

  DanceFrame turned(double by, {double closer = 1, double roll = 0}) => DanceFrame(yaw + by, height, dist * closer, aim, fov, this.roll + roll, ahead);

  DanceCam cam(Size size, {double shake = 0}) {
    final eye = V3(math.sin(yaw) * dist, ahead - math.cos(yaw) * dist, height);
    return DanceCam(eye: eye, target: V3(0, ahead, aim + shake * 0.01), size: size, fov: fov, roll: roll);
  }
}

/// The dancers to pick from, by id (`assets/show/dance/<id>/`) and name.
class DanceModels {
  const DanceModels._();
  static const all = [
    ('chris', 'Chris (scan)'),
    ('joe', 'Joe (scan)'),
  ];

  /// Each record its own lead, the troupe of the others.
  static const mix = 'mix';

  /// Who may dance in a mix: all but those switched [off] (all of them off is none).
  static List<String> pool(Iterable<String> off) {
    final on = [for (final m in all) if (!off.contains(m.$1)) m.$1];
    return on.isEmpty ? [for (final m in all) m.$1] : on;
  }

  /// The lead for record [salt] when the panel says [choice], [off] switched off.
  static String lead(String? choice, int salt, [Iterable<String> off = const []]) {
    if (choice != null && choice != mix && all.any((m) => m.$1 == choice)) return choice;
    final p = pool(off);
    return p[(memeHash(salt % 9973, 17, 29) * p.length).floor() % p.length];
  }

  /// Member [i]'s model: the lead's, or in a mix one of the others on.
  static String member(String? choice, int salt, int i, [Iterable<String> off = const []]) {
    if (choice != null && choice != mix) return lead(choice, salt, off);
    final first = lead(choice, salt, off);
    final others = [for (final m in pool(off)) if (m != first) m];
    if (others.isEmpty) return first;
    return others[(memeHash(salt % 9973, 31 + i, 37) * others.length).floor() % others.length];
  }
}

/// The rig and the skin of one dancer, read once per process.
class DanceAssets {
  DanceAssets._(this.name);
  final String name;
  static final _all = <String, DanceAssets>{};

  static DanceAssets of(String name) => _all.putIfAbsent(name, () {
        final a = DanceAssets._(name);
        a.loaded = a._load();
        return a;
      });

  @visibleForTesting
  static void put(String name, DanceRig rig, ui.Image skin) => _all[name] = DanceAssets._(name)
    ..rig = rig
    ..skin = skin;

  Future<void> loaded = Future.value();
  DanceRig? rig;
  ui.Image? skin;
  bool get ready => rig != null && skin != null;
  String get dir => 'assets/show/dance/$name/';

  Future<void> _load() async {
    try {
      rig = await DanceRig.load(rootBundle, dir);
      final data = await rootBundle.load('${dir}skin.webp');
      final codec = await ui.instantiateImageCodec(data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes));
      skin = (await codec.getNextFrame()).image;
      codec.dispose();
    } catch (e) {
      // ignore: avoid_print
      print('dance $name: $e');
    }
  }
}

/// One line of dancing: a move playing from an anchor, the one before it (danced on
/// by anyone a beat or so behind, until their turn comes), and what is left of the
/// pose it was in when it changed (DanceCarry) — for the lead's half and, in a duet,
/// the partner's.
class _Track {
  DanceMove? move, prev;
  double at = 0, phase = 0, rate = 1;
  double pAt = 0, pPhase = 0, pRate = 1;
  double blendLen = 0;
  final carry = <DanceCarry?>[null, null];

  double beatOf(double beats) => phase + (beats - at) * rate;

  void switchTo(DanceMove m, double beats, double entry, double rate, double blend) {
    prev = move;
    pAt = at;
    pPhase = phase;
    pRate = this.rate;
    move = m;
    at = beats;
    // On the record's beat: the entry beat is where the record's beat began (at half
    // time, its pair of beats), not wherever in the beat the change came — else the
    // move would dance that fraction off the beat until the next.
    phase = entry + DanceClock.sinceBeat(beats, rate) * rate;
    this.rate = rate;
    blendLen = prev == null ? 0 : blend;
  }

  /// The same move on at a new rate, kept on the beat: the nearest place in it that
  /// is (less than half a beat of it away).
  void retime(double beats, double rate) {
    if (move == null || rate == this.rate) return;
    final into = DanceClock.sinceBeat(beats, rate) * rate;
    phase = (beatOf(beats) - into).roundToDouble() + into;
    at = beats;
    this.rate = rate;
  }

  /// The pose at track beat [beats] into [out]: the lead's half, or with [partner] the
  /// partner's half of a duet (the move itself when it is not one).
  bool pose(DanceRig rig, double beats, DancePose out, {bool partner = false}) {
    final m0 = move;
    if (m0 == null) return false;
    final p0 = prev;
    if (p0 != null && blendLen > 0 && beats < at) {
      // Someone behind the lead, not there yet: still in the move before.
      final pm = rig.move(p0.id) ?? p0;
      rig.sample(partner ? rig.partnerOf(pm) : pm, pPhase + (beats - pAt) * pRate, out);
      return true;
    }
    // Another model dances the same move from its own table.
    final m = rig.move(m0.id) ?? m0;
    rig.sample(partner ? rig.partnerOf(m) : m, beatOf(beats), out);
    if (blendLen > 0) carry[partner ? 1 : 0]?.apply(out, beats - at);
    return true;
  }
}

/// What a member dances: the lead's line or the company's own ([own]), [delay] beats
/// behind, the partner's half of a duet; and in call and answer ([group] ≥ 0) the
/// four-beat turns it holds still in, counted from beat [at].
typedef _Line = ({bool own, double delay, bool partner, int group, double at});

/// A dancer in the company: what it dances (and what it danced, eased out of for a
/// beat from [lineAt]), where it stands (and where it stood, glided from over two
/// beats from [spotAt]), its place counted out from the lead ([rank]) and its half of
/// the company ([group]), and how far in it has come.
class _Member {
  _Member(this.spot, {double delay = 0, bool own = false, bool partner = false, this.rank = 1, this.group = 0, this.from = Offset.zero})
      : line = (own: own, delay: delay, partner: partner, group: -1, at: 0);
  DanceSpot spot;
  DanceSpot? spotWas;
  double spotAt = -99;
  DanceBody? body;
  String? model;
  _Line line;
  _Line? was;
  double lineAt = -99;
  final int rank, group;

  /// Where it comes in from (an offset on the floor) and how far in it is, 0..1.
  Offset from;
  double inK = 0;
  bool leaving = false;

  void dance(_Line l, double beats) {
    if (l == line) return;
    was = line;
    lineAt = beats;
    line = l;
  }

  /// Off to [s] (keeping which way round it dances: a mirror flipped mid-move jumps).
  void moveTo(DanceSpot s, double beats) {
    final o = spot;
    if (o.x == s.x && o.y == s.y) return;
    spotWas = spotNow(beats);
    spotAt = beats;
    spot = DanceSpot(x: s.x, y: s.y, yaw: s.yaw, mirror: o.mirror, scale: o.scale);
  }

  /// Where it stands at [beats] (gliding to a new place for two beats).
  DanceSpot spotNow(double beats) {
    final w = spotWas;
    if (w == null) return spot;
    final k = ((beats - spotAt) / 2).clamp(0.0, 1.0);
    if (k >= 1) return spot;
    final e = k * k * (3 - 2 * k);
    // The mirror flips at the halfway mark, mid-stride.
    return DanceSpot(x: w.x + (spot.x - w.x) * e, y: w.y + (spot.y - w.y) * e, yaw: w.yaw + (spot.yaw - w.yaw) * e, mirror: spot.mirror, scale: spot.scale);
  }
}

class DanceSim implements SimLayer {
  DanceSim(this.kind, {this.gpu = false}) : assets = DanceAssets.of('chris') {
    for (final m in DanceModels.all) {
      DanceAssets.of(m.$1);
    }
    // A rendering forced from outside, for a look at one: WETOWL_DANCE_ART=ascii.
    try {
      final forced = Platform.environment['WETOWL_DANCE_ART'];
      if (forced != null) _forcedArt = DanceArt.values.where((a) => a.name == forced).firstOrNull;
      _forcedModel = Platform.environment['WETOWL_DANCE_MODEL'];
      final t = Platform.environment['WETOWL_DANCE_TROUPE'];
      if (t != null) _forcedTroupe = DanceTroupe.values.where((x) => x.name == t).firstOrNull;
      final sh = Platform.environment['WETOWL_DANCE_SHOT'];
      if (sh != null) _forcedShot = DanceShot.values.where((x) => x.name == sh).firstOrNull;
    } catch (_) {}
  }
  DanceArt? _forcedArt;

  /// A troupe forced from outside, for a look at one: WETOWL_DANCE_TROUPE=grid.
  DanceTroupe? _forcedTroupe;

  /// A framing forced from outside: WETOWL_DANCE_SHOT=extremeLow.
  DanceShot? _forcedShot;

  /// A dancer forced from outside: WETOWL_DANCE_MODEL=joe (or mix).
  String? _forcedModel;
  @override
  final String kind;

  /// Drawn by the native stage: its bodies skinned there (DanceBody.gpu), the frame a
  /// list of commands ([record]) rather than a picture.
  final bool gpu;

  /// The scan's: the moves' table and the poses' arithmetic go by it.
  final DanceAssets assets;

  /// A model's assets when they are in, the scan's otherwise.
  DanceAssets _ready(String id) {
    final a = DanceAssets.of(id);
    return a.ready ? a : assets;
  }

  /// How much bigger a model is drawn, so every dancer stands about a person's
  /// height — within reason: a round burger stays a short one.
  static double _scaleOf(DanceRig rig) => rig.height > 0.3 ? (1.75 / rig.height).clamp(0.8, 1.2) : 1;

  ui.Image? _out;
  double _t = 0;
  double? _dropAt, _awayWas;
  String? _sectionWas;
  int _slot = -999, _cut = -999;

  /// The framing the hands held at the last cut (StylePool.heldShot): a new one cuts.
  String? _heldWas;
  final _lead = _Track(), _alt = _Track();
  final _recent = <String>[];
  DanceTroupe _troupe = DanceTroupe.solo;
  final _members = <_Member>[];
  DanceShot _shot = DanceShot.full;

  /// The shot's travel in a loud part.
  final _sweep = CameraSweep();
  DanceArt? _art;
  ui.FragmentShader? _fx;
  static ui.Image? _glyphs;

  /// The rendering the frame asked for last (RigFigure.style), to see it let go.
  String? _styledWas;
  static const _ramp = ' .:-=+*#%@';
  final _histW = Float64List(DanceRigLimits.bones * 12);
  final _p3 = Float64List(3);
  int _sectionSlot = -1;

  /// What was danced in each slot of each kind of section, by `section|slot in it`:
  /// the lead's move and its entry, the company, and the slot the routine was dealt
  /// for. A chorus or a drop that comes round again is danced the same way — a
  /// record's choreography, not a fresh shuffle each time. Forgotten with the record.
  final _book = <String, ({String move, int entry, DanceTroupe troupe, int slot})>{};
  int? _bookSalt;
  int _frames = 0;
  int _auditionWaits = 0;
  (DanceTier, Map<DanceStyle, double>, bool, bool)? _altDue;
  int _altDueFrame = 0;
  DanceTroupe? _troupeDrawn;
  Size? _sizeWas;
  DanceArt? _artWas;

  DanceBody? _hero;
  String? _heroModel;
  final _bodies = <String, DanceBody>{};
  double _heroScale = 1;
  DancePose? _pose, _was, _held;
  final _ghosts = <DanceBody>[];
  String? _ghostModel;

  /// The lead model's light mesh [i] for ghosts and stamps.
  DanceBody _ghost(DanceRig rig, int i) {
    if (_ghostModel != _heroModel) {
      _ghosts.clear();
      _ghostModel = _heroModel;
    }
    final lod = rig.meshes.length > 1 ? rig.meshes[1] : rig.meshes.first;
    while (_ghosts.length <= i) {
      _ghosts.add(DanceBody(lod, _ready(_heroModel ?? 'chris').skin!, gpu: gpu));
    }
    return _ghosts[i];
  }

  @override
  ui.Image? frame(ShowState st, double dt, int w, int h, StagePrograms p) => _run(st, dt, w, h, p, null);

  /// The frame as the native stage's commands ([gpu] sims only): [w]×[h] the picture
  /// the commands' 2D is in. Null while the assets are not in yet.
  Float32List? record(ShowState st, double dt, int w, int h, NativeDanceSurface surface) {
    _run(st, dt, w, h, null, surface);
    return _recorded ? surface.finish() : null;
  }

  bool _recorded = false;

  /// The frame wants drawing finer than the picture (a fisheye's middle is magnified).
  bool get wantsDetail => DanceFrame.isFisheye(_shot);

  ui.Image? _run(ShowState st, double dt, int w, int h, StagePrograms? p, NativeDanceSurface? native) {
    _recorded = false;
    final rig = assets.rig, skin = assets.skin;
    if (rig == null || skin == null) return null;
    _t += dt;
    final m = st.master;
    final f = st.flat;
    final playing = m.playing && m.beatIndex != null;
    final bpm = (m.bpm ?? 0) > 1 ? m.bpm! : 120.0;
    final beats = !playing
        ? _t * bpm / 60
        : (m.barIndex != null && m.beatInBar != null ? m.barIndex! * 4 + m.beatInBar! + m.beatPhase : m.beatIndex! + m.beatPhase);
    final salt = m.trackId ?? 0;

    // The drop, remembered past the deck's two beats (as the meme edit does).
    final away = m.dropBeatsAway;
    if (playing) {
      final was = _awayWas;
      if (away != null && away <= 0 && away > -2.5 && (was == null || was > 0)) _dropAt = beats + away;
      if (m.section == 'drop' && _sectionWas != 'drop' && (_dropAt == null || beats - _dropAt! > 8)) _dropAt = beats;
      final d = _dropAt;
      if (d != null && (beats - d < -1 || beats - d > 64)) _dropAt = null;
    }
    final sectionTurned = playing && _sectionWas != null && m.section != _sectionWas;
    _awayWas = away;
    _sectionWas = m.section;
    final since = _dropAt == null ? null : beats - _dropAt!;
    final mood = playing ? MemeClock.mood(m, sinceDrop: since) : MemeMood.sleep;
    final heat = mood == MemeMood.rage ? MemeClock.heat(m, sinceDrop: since) : 0.0;
    final wakeK = mood == MemeMood.wake ? MemeClock.wakeK(m) : 0.0;
    final kick = f['dyn.hit.kick'] ?? 0;

    final choice = _forcedModel ?? st.macros.dancer;
    final leadA = _ready(DanceModels.lead(choice, salt, st.macros.dancersOff));
    if (_hero == null || _heroModel != leadA.name) {
      _hero = _bodies.putIfAbsent('${leadA.name}/lead', () => DanceBody(leadA.rig!.meshes.first, leadA.skin!, gpu: gpu));
      _heroModel = leadA.name;
    }
    final leadRig = leadA.rig!;
    _heroScale = _scaleOf(leadRig);
    _pose ??= DancePose(rig.bones);

    // ---- the choreography: a slot every two bars; a drop or a new section a slot of its own.
    final n = (beats / DanceClock.slotBeats).floor();
    final dropNow = since != null && since >= 0 && since < 0.5 && _lead.move?.tier != DanceTier.high;
    final sectionNow = sectionTurned && _sectionSlot != n;
    final sleep = mood == MemeMood.sleep;
    // The stage's own rendering a section at a time — and at once when one from the
    // frame (the hands', the conductor's treatment) is let go, so it does not linger.
    // By the slot it turns on, not a count of this stage's own: every stage on the
    // record (the booth's preview, a window) picks the same, and a seek back too.
    final styled = st.rig.figure.style;
    final letGo = styled == null && _styledWas != null;
    _styledWas = styled;
    if (_art == null || dropNow || sectionNow || letGo) {
      // The session's seed with the record's: another night, other styles.
      _art = _forcedArt ?? DanceClock.art(mood, salt ^ st.macros.seed, n, not: letGo ? null : _art, gpu: gpu);
    }
    // The hands' own rendering, from the frame (the show's rig): on at once.
    if (styled != null) {
      final want = DanceArt.values.where((a) => a.name == styled).firstOrNull;
      if (want != null && (gpu || (want != DanceArt.fluid && want != DanceArt.viewports))) _art = want;
    }
    // The splat room: the bodies plainly lit in the scan, unless the hands ask for a
    // rendering.
    if (kind == 'dance.room' && styled == null) _art = DanceArt.plain;
    // Told back, so the rules for one look of the dancers (the plain ones over
    // MilkDrop, the silhouettes a keyhole onto it) apply as the clock turns.
    if (_art != null) {
      StylePool.now[Figure.dancers] = _art!.name;
    } else {
      StylePool.now.remove(Figure.dancers);
    }
    if (_lead.move == null || n != _slot || dropNow || sectionNow) {
      if (sectionNow) _sectionSlot = n;
      final keep = _lead.move != null && !dropNow && !sectionNow && sleep && _lead.rate < 1 && n.isOdd;
      final tier = DanceClock.tier(mood, wakeK: wakeK, energy: m.energy, dice: memeHash(salt % 9973, n, 3));
      final techno = DanceClock.techno(bpm, m.vocal);
      final flavour = DanceClock.flavour(salt, bpm, mood, hook: m.hook && m.vocal > 0.3, techno: techno);
      final big = gpu && QualityPool.bigTroupes;
      var troupe = dropNow ? DanceClock.troupe(MemeMood.rage, salt, n + 1, big: big) : DanceClock.troupe(mood, salt, n, heat: heat, big: big);
      // The stylised stage on a canvas dances alone, but for a line of silhouettes in
      // a drop; on the GPU it takes any company (the chronophotograph alone).
      troupe = switch (_art) {
        DanceArt.chrono || DanceArt.viewports => DanceTroupe.solo,
        DanceArt.mono => troupe,
        _ when big => troupe,
        _ => troupe == DanceTroupe.crowd || troupe == DanceTroupe.line ? DanceTroupe.trio : troupe,
      };
      if (!keep) troupe = DanceClock.paired(troupe, mood, flavour, salt, n);
      // A section come round again: as it was danced before (its first eight slots).
      if (_bookSalt != salt) {
        _book.clear();
        _bookSalt = salt;
      }
      final inSection = n - _sectionSlot;
      final bookKey = playing && m.section != null && _sectionSlot >= 0 && inSection < 8 ? '${m.section}|$inSection' : null;
      final again = bookKey == null ? null : _book[bookKey];
      final againMove = again == null ? null : rig.move(again.move);
      if (againMove != null) troupe = again!.troupe;
      if (_forcedTroupe != null) troupe = _forcedTroupe!;
      if (keep && DanceClock.isPaired(_troupe)) troupe = _troupe;
      if (!keep) {
        final blend = dropNow ? 0.0 : (sleep ? 2.0 : 1.0);
        if (againMove != null) {
          _replay(rig, _lead, againMove, again!.entry, bpm, beats, sleep: sleep, blend: blend);
        } else {
          _step(rig, _lead, tier, flavour, bpm, beats, salt, n,
              sleep: sleep, blend: blend, techno: techno, duo: DanceClock.isPaired(troupe) && rig.hasDuets);
        }
        // The others' own line on the next frame: the slot's work split in two.
        _altDue = (tier, flavour, techno, dropNow);
      }
      // No duet to dance (none in the bank, none this slot): a partner becomes a second dancer.
      if (DanceClock.isPaired(troupe) && _lead.move?.duo == null) troupe = troupe == DanceTroupe.couple ? DanceTroupe.duo : DanceTroupe.line;
      final dealt = againMove != null ? again!.slot : n;
      if (bookKey != null && again == null && !keep && _lead.move != null) {
        _book[bookKey] = (move: _lead.move!.id, entry: _lead.phase.round(), troupe: troupe, slot: n);
      }
      _setTroupe(troupe, salt, dealt, instant: dropNow);
      _routine(troupe, salt, dealt, n, beats);
      _slot = n;
    }
    final due = _altDue;
    if (due != null && (_altDueFrame++ > 0 || dropNow)) {
      _step(rig, _alt, due.$1, due.$2, bpm, beats, salt + 977, n, sleep: sleep, blend: due.$4 ? 0 : 1, quiet: true, techno: due.$3);
      _altDue = null;
      _altDueFrame = 0;
    }
    _lead.retime(beats, DanceClock.rate(bpm, _lead.move!.bpm, sleep: sleep));
    if (_alt.move != null) _alt.retime(beats, DanceClock.rate(bpm, _alt.move!.bpm, sleep: sleep));

    // ---- the camera: in front, cut to another framing after a while, on a drop and
    // on a new section — every bar in a drop, every two in a chorus (StageCamera.drive),
    // where the picture also punches with the music. Still in a quiet part; in a loud
    // one each shot travels (CameraSweep): round, in, back and up, over the crowd.
    final drive = StageCamera.drive(m);
    final hold = cutHold(DanceClock.hold(mood), drive);
    final cutN = hold * 100000 + (beats / hold).floor();
    final shotWas = _shot, troupeWas = _troupeDrawn;
    final held = StylePool.held(Figure.dancers);
    if (cutN != _cut || dropNow || sectionNow || held != _heldWas) {
      _cut = cutN;
      _heldWas = held;
      _shot = _forcedShot ??
          DanceShot.values.where((x) => x.name == held).firstOrNull ??
          DanceClock.shot(mood, salt, cutN, _troupe, art: true, weight: (x) => StylePool.shot(Figure.dancers, x.name));
      // The silhouettes, the text and the dots read best square on.
      if (_shot == DanceShot.full) _shot = DanceShot.front;
      StylePool.shotNow[Figure.dancers] = _shot.name;
      final close = _shot != DanceShot.front && _shot != DanceShot.wide && _shot != DanceShot.medium;
      _sweep.cut(beats, hold, playing ? drive : 0, memeHash(salt % 9973, cutN, 331),
          close: close, over: DanceClock.isBig(_troupe), drop: dropNow);
    }
    final frame = DanceFrame.of(_shot, _troupe).swept(_sweep.at(beats, playing ? drive : 0, dt));
    final sizeNow = Size(w.toDouble(), h.toDouble());
    final still = _shot == shotWas && _troupe == troupeWas && sizeNow == _sizeWas && _art == _artWas && !_sweep.moving;
    _troupeDrawn = _troupe;
    _sizeWas = sizeNow;
    _artWas = _art;
    final size = Size(w.toDouble(), h.toDouble());
    final cam = frame.cam(size);

    // ---- the troupe's poses; everyone bobs on the beat (but asleep): by the grid, so
    // exactly on it — the kick heard comes a few frames late — as deep as the low end
    // is loud (a breakdown hardly bobs), deeper on techno.
    final pose = _pose!;
    final onBeat = playing ? math.exp(-(beats - beats.floorToDouble()) * 7) * ((f['dyn.band.low'] ?? 0) * 1.4).clamp(0.0, 1.0) : kick;
    final bob = sleep ? 0.0 : (DanceClock.techno(bpm, m.vocal) ? 0.034 : 0.022) * math.max(onBeat, playing ? 0.0 : kick);
    final bodies = <(DanceBody, DanceSpot, double)>[]; // body, spot, depth
    _lead.pose(leadRig, beats, pose);
    pose.hips[2] -= bob / _heroScale;
    _hero!.pose(leadRig, pose);
    final heroSpot = DanceSpot(scale: _heroScale);
    _hero!.place(heroSpot);
    bodies.add((_hero!, heroSpot, cam.project(const V3(0, 0, 1)).$3));
    // Poses worked out this frame, by model and line: the lead's first.
    final shared = <String, DanceBody>{'$_heroModel|${(own: false, delay: 0.0, partner: false, group: -1, at: 0.0)}': _hero!};
    for (var i = 0; i < _members.length; i++) {
      final mb = _members[i];
      mb.inK = (mb.inK + (mb.leaving ? -1 : 1) * dt * bpm / 60 / 1.0).clamp(0.0, 1.0);
      if (mb.inK <= 0 && mb.leaving) continue;
      final ma = _ready(DanceModels.member(choice, salt, i, st.macros.dancersOff));
      final mr = ma.rig!;
      if (mb.body == null || mb.model != ma.name) {
        // Bodies kept by model and place in the troupe, so a new troupe reuses them.
        mb.body = _bodies.putIfAbsent('${ma.name}/$i', () => DanceBody(mr.meshes.length > 1 ? mr.meshes[1] : mr.meshes.first, ma.skin!, gpu: gpu));
        mb.model = ma.name;
      }
      final body = mb.body!;
      final sc = _scaleOf(mr);
      final e = mb.inK * mb.inK * (3 - 2 * mb.inK);
      final s = mb.spotNow(beats);
      final gliding = beats - mb.spotAt < 2;
      final spot = DanceSpot(x: s.x + mb.from.dx * (1 - e), y: s.y + mb.from.dy * (1 - e), yaw: s.yaw, mirror: s.mirror, scale: s.scale * sc);
      // The others at thirty frames a second, by turns: every other frame each draws
      // what it drew the frame before (the camera is still between cuts). Not while
      // walking in, off or to a new place, nor on a cut.
      body.hold = still && mb.inK >= 1 && !mb.leaving && !gliding && (_frames + i).isOdd;
      if (!body.hold) {
        final easing = mb.was != null && beats - mb.lineAt < 1;
        // On the GPU, a model dancing the same line as one already posed this frame
        // takes its pose (a grid of thirty-four is a handful of poses).
        final key = easing ? null : '${ma.name}|${mb.line}';
        final twin = gpu && key != null ? shared[key] : null;
        if (twin != null) {
          body.copyPose(twin);
        } else {
          _linePose(mr, mb.line, beats, pose);
          if (easing) {
            // Out of what it danced before, over a beat.
            final was = _was ??= DancePose(rig.bones);
            _linePose(mr, mb.was!, beats, was);
            final k = beats - mb.lineAt;
            was.blendToward(pose, k * k * (3 - 2 * k));
            pose.copyFrom(was);
          }
          pose.hips[2] -= bob / sc;
          body.pose(mr, pose);
          if (key != null) shared[key] = body;
        }
        body.place(spot);
      }
      bodies.add((body, spot, cam.project(V3(spot.x, spot.y, 1)).$3));
    }
    _members.removeWhere((mb) => mb.leaving && mb.inK <= 0);
    bodies.sort((a, b) => b.$3.compareTo(a.$3));
    for (final (b, _, _) in bodies) {
      b.begin();
    }
    _frames++;
    // The dancers' bones, for the scene that takes over from them (the flock seeds
    // its birds along them and starts from this camera).
    DanceHandoff.note(bodies, leadRig, cam);

    // ---- the picture
    final look = _Look(st, f, mood, beats, since, heat, wakeK, kick);
    // Under a transformation the style's pass is the stage's, over what that made
    // (show_common.dart styleIsStage): drawn as for it here, its pass left out.
    final postNow = danceFxMode.containsKey(_art) && !(styleIsStage(st.rig) && _art?.name == st.rig.figure.style);
    if (native != null) {
      native.camera(cam);
      _paint(native, size, cam, look, bodies, leadRig, beats, dt);
      if (postNow) {
        final q = _postParams(look, h);
        final k = fxKnobs(st.macros.tune, _fxName);
        native.post(
            mode: q.mode,
            cell: q.cell,
            ink: q.ink,
            paper: q.paper,
            tint: q.tint,
            glyphs: _ramp.length,
            pop: look.kick.clamp(0.0, 1.0),
            popAt: _popAt,
            time: _t,
            knobs: [k.weight, k.spacing, k.height, k.gain, k.size]);
      }
      if (DanceFrame.isFisheye(_shot)) {
        native.post(
            mode: 7,
            cell: DanceFrame.fisheyeEdge,
            ink: Colors.white,
            paper: Colors.black,
            tint: math.tan(DanceFrame.fisheyeFov / 2),
            glyphs: _ramp.length,
            pop: look.kick.clamp(0.0, 1.0),
            popAt: const Offset(0.5, 0.5),
            time: _t);
      }
      _recorded = true;
      return null;
    }
    final rec = ui.PictureRecorder();
    _paint(CanvasDanceSurface(Canvas(rec)), size, cam, look, bodies, leadRig, beats, dt);
    final pic = rec.endRecording();
    var img = pic.toImageSync(w, h);
    pic.dispose();
    if (postNow && p != null) img = _post(img, w, h, p, look);
    if (DanceFrame.isFisheye(_shot) && p != null) img = _post(img, w, h, p, look, lens: true);
    _out?.dispose();
    _out = img;
    return img;
  }

  /// The stage and the bodies on it, onto [c].
  void _paint(DanceSurface c, Size size, DanceCam cam, _Look look, List<(DanceBody, DanceSpot, double)> bodies, DanceRig leadRig, double beats, double dt) {
    _dtNow = dt;
    if (kind == 'dance.room') {
      _roomStage(c, size, cam, look, bodies);
      return;
    }
    _artStage(c, size, cam, look, bodies, leadRig, beats);
  }

  /// The splat room's beat (show_splat.dart).
  final _room = SplatStage();

  /// The splat room (show_splat.dart): the bodies under a plain daylight, then the
  /// scan over them by the same camera, behind their depth. Where the stage cannot
  /// draw a room (the Flutter stage), the dancers on black.
  void _roomStage(DanceSurface c, Size s, DanceCam cam, _Look l, List<(DanceBody, DanceSpot, double)> bodies) {
    final spec = l.st.macros.splat;
    final native = c is NativeDanceSurface;
    final mid = cam.at(const V3(0, 0, 1.15));
    _popAt = Offset(mid.dx / s.width, mid.dy / s.height);
    c.fill(Offset.zero & s, Colors.black);
    if (spec.dancers || !spec.on) {
      for (final (b, _, _) in bodies) {
        c.body(
            b,
            cam,
            DanceLook3(
              key: const V3(-0.35, -0.8, 0.65),
              keyColor: const Color(0xfffffaf2),
              keyK: 0.55,
              fill: const Color(0xffc8ccd4),
              fillK: 0.3,
              ambient: 0.5,
              rimK: 0,
              alpha: native ? 1 : 254 / 255,
            ),
            blend: native ? BlendMode.srcOver : BlendMode.src);
      }
    }
    if (!native) return;
    final tint = l.st.palette.accent.withSaturation(0.9).withLightness(0.6).toColor();
    final p = _room.frame(spec, l.st, _dtNow, l.beats, tint);
    if (p != null) c.splat(p);
  }

  /// A member's pose for line [l] at [beats], into [out]. In call and answer a turn
  /// held still is the pose the turn began in; out of one, the dancer eases back
  /// into the steps over three quarters of a beat.
  void _linePose(DanceRig mr, _Line l, double beats, DancePose out) {
    final track = l.own && _alt.move != null ? _alt : _lead;
    final t = beats - l.delay;
    if (l.group >= 0) {
      final w = ((t - l.at) / 4).floor();
      final w0 = l.at + w * 4;
      if ((w + l.group).isOdd) {
        track.pose(mr, w0, out, partner: l.partner);
        return;
      }
      final k = (t - w0) / 0.75;
      if (w > 0 && k < 1) {
        final held = _held ??= DancePose(mr.bones);
        track.pose(mr, w0 - 4, held, partner: l.partner);
        track.pose(mr, t, out, partner: l.partner);
        held.blendToward(out, k * k * (3 - 2 * k));
        out.copyFrom(held);
        return;
      }
    }
    track.pose(mr, t, out, partner: l.partner);
  }

  /// The company's routine and places (DanceClock.routine, .formation):
  /// [slot] the slot it is dealt for (an earlier one when a section is danced again),
  /// [now] the slot it is danced in.
  void _routine(DanceTroupe t, int salt, int slot, int now, double beats) {
    final r = DanceClock.routine(t, salt, slot);
    final at = (now * DanceClock.slotBeats).toDouble();
    final big = DanceClock.isBig(t);
    final live = [for (final mb in _members) if (!mb.leaving) mb];
    for (final mb in live) {
      final p = mb.line.partner;
      // The lead's partner dances with the lead, whatever the others do.
      final lead = p && mb.rank == 0;
      final _Line l = lead
          ? (own: false, delay: 0.0, partner: true, group: -1, at: 0.0)
          : switch (r) {
              DanceRoutine.unison => (own: false, delay: 0.0, partner: p, group: -1, at: 0.0),
              DanceRoutine.wave => (own: false, delay: math.min(1.5, mb.rank * (big ? 0.125 : 0.25)), partner: p, group: -1, at: 0.0),
              DanceRoutine.canon => (own: false, delay: mb.rank.isOdd ? 1.0 : 2.0, partner: p, group: -1, at: 0.0),
              DanceRoutine.split => (own: mb.group == 1, delay: 0.0, partner: p, group: -1, at: 0.0),
              DanceRoutine.answer => (own: false, delay: 0.0, partner: p, group: mb.group, at: at),
            };
      mb.dance(l, beats);
    }
    final f = DanceClock.formation(t, salt, slot);
    final spots = _formation(t, f);
    if (spots == null || spots.length != live.length) return;
    for (var i = 0; i < live.length; i++) {
      live[i].moveTo(spots[i], beats);
    }
  }

  /// A small set's places in formation [f] (0 the one it walks in as), in the order
  /// _setTroupe makes its members; null where it has only the one.
  static List<DanceSpot>? _formation(DanceTroupe t, int f) {
    List<DanceSpot> pairs(List<(double, double)> xy) => [
          for (final (x, y) in xy) ...[DanceSpot(x: -x, y: y), DanceSpot(x: x, y: y, mirror: true)]
        ];
    return switch (t) {
      DanceTroupe.duo => [
          [const DanceSpot(x: 1.3, y: 0.6, mirror: true)],
          [const DanceSpot(x: -1.3, y: 0.6, mirror: true)],
          [const DanceSpot(x: 0.9, y: 1.3, mirror: true)],
        ][f % 3],
      DanceTroupe.trio => pairs([
          [(1.4, 1.1)],
          [(0.9, 1.8)],
          [(1.9, 0.3)],
          [(0.65, 2.0)],
        ][f % 4]),
      DanceTroupe.line => [
          // the staggered line it walks in as, a wedge, a row behind, a diamond
          [(1.2, 0.15), (2.4, 0.3)],
          [(1.1, 1.0), (2.2, 2.0)],
          [(1.0, 1.6), (2.6, 1.6)],
          [(1.4, 0.9), (0.7, 2.1)],
        ][f % 4]
            .indexed
            .expand((e) => [DanceSpot(x: -e.$2.$1, y: e.$2.$2 + 0.15 * e.$1), DanceSpot(x: e.$2.$1, y: e.$2.$2 + 0.15 * e.$1 + 0.15, mirror: true)])
            .toList(),
      DanceTroupe.couples => [
          const DanceSpot(),
          for (final (x, y) in [(2.7, 1.5), (2.2, 2.5), (3.1, 0.5), (1.6, 2.2)].skip(f % 4).take(1)) ...[
            DanceSpot(x: -x, y: y, mirror: true),
            DanceSpot(x: -x, y: y, mirror: true),
            DanceSpot(x: x, y: y),
            DanceSpot(x: x, y: y),
          ],
        ],
      _ => null,
    };
  }

  /// A new move on [track]: one of the pool ([duo]: a duet's lead half), starting at
  /// the beat whose pose — and motion — is nearest what the dancer is doing now; what
  /// is left of the old pose fades out of it (DanceCarry) over [blend] beats, longer
  /// the further apart the two were.
  void _step(DanceRig rig, _Track track, DanceTier tier, Map<DanceStyle, double> flavour, double bpm, double beats, int salt, int slot,
      {required bool sleep, double blend = 1, bool quiet = false, bool techno = false, bool duo = false}) {
    // The pool's say: the moves switched off are out, the favourites count for more.
    final offMoves = MovePool.off;
    final moves = offMoves.isEmpty ? rig.moves : [for (final m in rig.moves) if (!offMoves.contains(m.id)) m];
    final bank = moves.isEmpty ? rig.moves : moves;
    var pool = DanceClock.pool(bank, tier, flavour, bpm, recent: quiet ? [if (track.move != null) track.move!.id] : _recent, techno: techno, duo: duo);
    // The record's own few moves (the same whatever was danced last), the company's too.
    final own = {for (final (m, _) in DanceClock.ownMoves(DanceClock.pool(bank, tier, flavour, bpm, techno: techno, duo: duo), salt)) m.id};
    final mine = [for (final e in pool) if (own.contains(e.$1.id) || MovePool.favourites.contains(e.$1.id)) e];
    if (mine.isNotEmpty) pool = mine;
    final stars = MovePool.favourites;
    if (stars.isNotEmpty) pool = [for (final (m, w) in pool) (m, stars.contains(m.id) ? w * 2.5 : w)];
    // A move asked for by hand: the lead dances it now, whatever the dice say.
    final asked = quiet ? null : MovePool.audition;
    if (asked != null) {
      final m = rig.move(asked);
      if (m != null && (duo == (m.duo != null))) {
        pool = [(m, 1.0)];
        MovePool.audition = null;
      } else if (m != null) {
        // Not for this slot's company (a duet asked of a solo, or the reverse): kept
        // for the next slot that fits, let go after a while.
        if (_auditionWaits++ > 4) {
          MovePool.audition = null;
          _auditionWaits = 0;
        }
      } else {
        MovePool.audition = null;
      }
    }
    if (pool.isEmpty) return;
    const h = 0.25; // a quarter beat: how far back a motion is read
    final now = DancePose(rig.bones), was = DancePose(rig.bones);
    final had = track.pose(rig, beats, now) && track.pose(rig, beats - h, was);
    final from = had ? rig.keyJoints(now) : null;
    final fromWas = had ? rig.keyJoints(was) : null;
    // The likeliest few by the dice, then each at its best entry; the nearest pose wins
    // among those (the dice still have the most say).
    final picks = <DanceMove>{};
    for (var k = 0; k < 5 && picks.length < 4; k++) {
      final mv = DanceClock.draw(pool, memeHash(salt % 9973, slot * 7 + k, 7));
      if (mv != null) picks.add(mv);
    }
    if (pool.length == 1) picks.add(pool.first.$1);
    DanceMove? best;
    var bestE = 0, bestScore = double.infinity, bestD = 0.0;
    final probe = DancePose(rig.bones), probeWas = DancePose(rig.bones);
    var order = 0;
    for (final mv in picks) {
      final rate = DanceClock.rate(bpm, mv.bpm, sleep: sleep);
      for (final e in DanceClock.entries(mv)) {
        var d = 0.0, dv = 0.0;
        if (from != null) {
          rig.sample(mv, e.toDouble(), probe);
          final to = rig.keyJoints(probe);
          d = DanceRig.poseDistance(from, to);
          // How differently the joints are moving (metres a beat): a hand swinging up
          // stepping into one swinging down reads as a jolt, however near the poses.
          rig.sample(mv, e - h * rate, probeWas);
          dv = DanceRig.motionDistance(from, fromWas!, to, rig.keyJoints(probeWas)) / h;
        }
        // Earlier picks are the dice's favourites: a small handicap for later ones.
        final score = d + 0.08 * dv + order * 0.04 + e * 0.002;
        if (score < bestScore) {
          bestScore = score;
          best = mv;
          bestE = e;
          bestD = d;
        }
      }
      order++;
    }
    if (best == null) return;
    _enter(rig, track, best, bestE, bestD, bpm, beats, sleep: sleep, blend: blend, quiet: quiet, now: had ? now : null);
  }

  /// [track] into [best] at its beat [bestE], [bestD] metres from the pose it is in
  /// ([now], when it was dancing): what is left of the old pose fades out of the new
  /// move (DanceCarry) over [blend] beats, longer the further apart the two were.
  void _enter(DanceRig rig, _Track track, DanceMove best, int bestE, double bestD, double bpm, double beats,
      {required bool sleep, double blend = 1, bool quiet = false, DancePose? now}) {
    final had = now != null;
    final was = DancePose(rig.bones);
    final rate = DanceClock.rate(bpm, best.bpm, sleep: sleep);
    final len = blend <= 0 ? 0.0 : blend * (0.8 + 2.5 * bestD).clamp(0.8, 1.8);
    // The old poses the carry starts from: the lead's half and, where a duet is
    // involved, the partner's (who was dancing the lead's move if it was no duet).
    // Its speed read over a sixteenth (the moves are sampled every eighth, straight
    // between: the speed it has right now).
    const hc = 1 / 16;
    final pair = best.duo != null || track.move?.duo != null;
    DancePose? pNow, pWas;
    if (pair && len > 0 && had) {
      pNow = DancePose(rig.bones);
      pWas = DancePose(rig.bones);
      track.pose(rig, beats, pNow, partner: true);
      track.pose(rig, beats - hc, pWas, partner: true);
    }
    if (len > 0 && had) track.pose(rig, beats - hc, was);
    track.switchTo(best, beats, bestE.toDouble(), rate, len);
    if (len > 0 && had) {
      final to = DancePose(rig.bones), toWas = DancePose(rig.bones);
      void carry(int part, DancePose a, DancePose aWas) {
        final mv = part == 1 ? rig.partnerOf(best) : best;
        rig.sample(mv, bestE.toDouble(), to);
        rig.sample(mv, bestE - hc * rate, toWas);
        (track.carry[part] ??= DanceCarry(rig.bones)).start(a, aWas, to, toWas, hc, len);
      }

      carry(0, now, was);
      if (pNow != null) {
        carry(1, pNow, pWas!);
      } else {
        track.carry[1]?.len = 0;
      }
    }
    if (!quiet) {
      _recent.add(best.id);
      if (_recent.length > 5) _recent.removeAt(0);
    }
  }

  /// [track] back into [move] at its beat [entry], as it was danced the last time
  /// the record was here.
  void _replay(DanceRig rig, _Track track, DanceMove move, int entry, double bpm, double beats, {required bool sleep, double blend = 1}) {
    final now = DancePose(rig.bones);
    final had = track.pose(rig, beats, now);
    var d = 0.0;
    if (had) {
      final probe = DancePose(rig.bones);
      rig.sample(move, entry.toDouble(), probe);
      d = DanceRig.poseDistance(rig.keyJoints(now), rig.keyJoints(probe));
    }
    _enter(rig, track, move, entry, d, bpm, beats, sleep: sleep, blend: blend, now: had ? now : null);
  }

  /// The troupe for a slot: the others walk in from the wings (or are simply there,
  /// on a drop's cut) and walk off when the dancer goes back to dancing alone.
  void _setTroupe(DanceTroupe t, int salt, int slot, {bool instant = false}) {
    if (t == _troupe && _members.where((m) => !m.leaving).isNotEmpty == (t != DanceTroupe.solo)) return;
    _troupe = t;
    for (final mb in _members) {
      mb.leaving = true;
      if (instant) mb.inK = 0;
    }
    final spots = <_Member>[];
    switch (t) {
      case DanceTroupe.solo:
        break;
      case DanceTroupe.duo:
        spots.add(_Member(_formation(t, 0)![0], group: 1, from: const Offset(4, 0)));
      case DanceTroupe.trio:
        final f = _formation(t, 0)!;
        spots
          ..add(_Member(f[0], group: 1, from: const Offset(-4, 1)))
          ..add(_Member(f[1], group: 1, from: const Offset(4, 1)));
      case DanceTroupe.line:
        final f = _formation(t, 0)!;
        for (var k = 1; k <= 4; k++) {
          final sp = f[k - 1];
          // The inner pair answers the outer one.
          spots.add(_Member(sp, rank: k, group: k <= 2 ? 0 : 1, delay: 0.25 * k, from: Offset(sp.x.sign * 5, 0)));
        }
      case DanceTroupe.grid:
        // Seven across, five deep, evenly spaced, the lead in the front middle.
        for (var row = 0; row < 5; row++) {
          for (var col = -3; col <= 3; col++) {
            if (row == 0 && col == 0) continue;
            final x = col * 1.35, y = row * 1.6;
            spots.add(_Member(DanceSpot(x: x, y: y, mirror: col.isOdd), rank: row + col.abs(), group: row.isOdd ? 1 : 0, from: Offset(x.sign * 6 + 0.01, row * 0.5)));
          }
        }
      case DanceTroupe.ring:
        // Twelve round the lead.
        for (var i = 0; i < 12; i++) {
          final a = math.pi * 2 * i / 12 + math.pi / 2;
          final x = math.cos(a) * 3.3, y = math.sin(a) * 3.3 + 0.6;
          spots.add(_Member(DanceSpot(x: x, y: y, mirror: i.isOdd), rank: math.min(i, 12 - i) + 1, group: i % 2, from: Offset(x * 0.6, y * 0.6 + 4)));
        }
      case DanceTroupe.army:
        // Rows behind the lead, eight across, offset like bricks.
        for (var row = 1; row <= 3; row++) {
          for (var k = 0; k < 8; k++) {
            final x = (k - 3.5) * 1.25 + (row.isOdd ? 0.3 : -0.3), y = row * 1.7;
            spots.add(_Member(DanceSpot(x: x, y: y, mirror: k.isOdd), rank: row * 2 + (x.abs() / 1.25).round(), group: row % 2, from: Offset(x.sign * 7, 0)));
          }
        }
      case DanceTroupe.crowd:
        for (var i = 0; i < 6; i++) {
          final a = math.pi * (0.15 + 0.7 * i / 5);
          final r = 2.2 + 0.5 * memeHash(salt % 9973, slot * 3 + i, 61);
          final x = -math.cos(a) * r, y = math.sin(a) * r * 0.8 + 0.4;
          spots.add(_Member(DanceSpot(x: x, y: y, yaw: -x * 0.12, mirror: i.isOdd),
              rank: i + 1, group: i % 3 == 1 ? 1 : 0, delay: i.isEven ? 0 : 0.5, own: i % 3 == 1, from: Offset(x.sign * 5, 2)));
        }
      case DanceTroupe.couple:
        // The partner, where the duet puts them round the couple's middle.
        spots.add(_Member(const DanceSpot(), partner: true, rank: 0, group: -1, from: const Offset(4, 0.3)));
      case DanceTroupe.couples:
        // The lead's couple in the middle, one either side behind, each a half of the
        // company.
        final f = _formation(t, 0)!;
        spots.add(_Member(f[0], partner: true, rank: 0, group: -1, from: const Offset(4, 0.3)));
        for (var k = 0; k < 4; k++) {
          final sp = f[k + 1];
          spots.add(_Member(sp, partner: k.isOdd, rank: 1, group: k < 2 ? 0 : 1, from: Offset(sp.x.sign * 5, 0.5)));
        }
    }
    for (final s in spots) {
      if (instant) s.inK = 1;
    }
    if (instant) _members.removeWhere((m) => m.leaving);
    _members.addAll(spots);
  }

  // ------------------------------------------------------------------ stages

  /// A backdrop washed from [top] to [bottom] down the picture: vertex colours, one
  /// draw — a gradient fill costs three render passes on Impeller GLES, and a baked
  /// picture of one has to be baked again for every frame the palette moves.
  void _wash(DanceSurface c, Size s, Color top, Color bottom) {
    final q = DanceQuads()
      ..tri(Offset.zero, Offset(s.width, 0), Offset(s.width, s.height), top, top, bottom)
      ..tri(Offset.zero, Offset(s.width, s.height), Offset(0, s.height), top, bottom, bottom);
    q.draw(c, blend: BlendMode.src);
  }

  /// A backdrop of [outer] with a soft glow of [inner] at [at], [radius] wide.
  void _glow(DanceSurface c, Size s, Offset at, double radius, Color inner, Color outer) {
    c.fill(Offset.zero & s, outer);
    final q = DanceQuads();
    const seg = 32;
    for (var i = 0; i < seg; i++) {
      final a0 = i / seg * math.pi * 2, a1 = (i + 1) / seg * math.pi * 2;
      q.tri(at, at + Offset(math.cos(a0), math.sin(a0)) * radius, at + Offset(math.cos(a1), math.sin(a1)) * radius, inner, outer, outer);
    }
    q.draw(c);
  }

  /// Beams from a truss at the back, sweeping the floor (the room's and the disco's drop).
  void _beams(DanceSurface c, DanceCam cam, _Look l, List<Color> colors, double k) {
    final q = DanceQuads();
    for (var i = 0; i < 6; i++) {
      final x = -3.0 + i * 1.2;
      final apex = V3(x, 4.5, 4.6);
      final sw = math.sin(l.beats * math.pi / 4 + i * 0.9) * 2.6;
      final foot = V3(x * 0.4 + sw, -1.0 + math.cos(l.beats * math.pi / 8 + i) * 1.2, 0);
      final d = (foot - apex).unit;
      final side = d.cross(const V3(0, -1, 0)).unit * 0.22;
      final col = colors[i % colors.length];
      final a = cam.at(apex), b = cam.at(foot + side), cc = cam.at(foot - side);
      q.tri(a, b, cc, col.withValues(alpha: 0.32 * k), col.withValues(alpha: 0.02 * k), col.withValues(alpha: 0.02 * k));
    }
    q.draw(c, blend: BlendMode.plus);
  }

  /// On a drop's landing, rings across the floor.
  void _rings(DanceSurface c, DanceCam cam, _Look l, Color color) {
    final since = l.since;
    if (since == null || since < 0 || since >= 4) return;
    final r = since / 4;
    final q = DanceQuads();
    const seg = 40;
    final rad = 0.6 + 5 * r, wdt = 0.08 + 0.2 * r;
    for (var i = 0; i < seg; i++) {
      final t0 = i / seg * math.pi * 2, t1 = (i + 1) / seg * math.pi * 2;
      V3 at(double t, double rr) => V3(math.cos(t) * rr, math.sin(t) * rr, 0.01);
      q.quad(cam, at(t0, rad), at(t1, rad), at(t1, rad + wdt), at(t0, rad + wdt), color.withValues(alpha: 0.6 * (1 - r)));
    }
    q.draw(c, blend: BlendMode.plus);
  }

  /// The body lit for the room: the key warm from the front left, the rim the light's.
  DanceLook3 _lit(_Look l, Color light, {double dim = 1, bool lead = true, double alpha = 1}) {
    final pal = l.st.palette;
    return DanceLook3(
      keyColor: Color.lerp(const Color(0xfffff2e6), light, 0.25)!,
      keyK: 0.6 + 0.2 * l.beat,
      fill: pal.secondary.withLightness(0.55).toColor(),
      fillK: 0.25,
      ambient: 0.5,
      rim: light,
      rimK: dim < 1 || !lead ? 0 : (0.55 + 0.5 * l.kick * (l.rage ? 1 : 0.4)),
      dim: dim,
      alpha: alpha,
    );
  }

  void _ball(DanceSurface c, DanceCam cam, _Look l, List<Color> cols) {
    const centre = V3(0, 0.9, 3.6);
    const rad = 0.32;
    final q = DanceQuads();
    final spin = l.t * 0.6;
    const la = 8, lo = 16;
    for (var i = 0; i < la; i++) {
      for (var j = 0; j < lo; j++) {
        final t0 = math.pi * i / la - math.pi / 2, t1 = math.pi * (i + 1) / la - math.pi / 2;
        final p0 = 2 * math.pi * j / lo + spin, p1 = 2 * math.pi * (j + 1) / lo + spin;
        V3 at(double t, double p) => centre + V3(math.cos(t) * math.cos(p) * rad, math.cos(t) * math.sin(p) * rad, math.sin(t) * rad);
        // facing the camera? only the near half
        final mid = at((t0 + t1) / 2, (p0 + p1) / 2);
        if ((mid - centre).dot(cam.eye - centre) < 0) continue;
        final glint = memeHash(i, j + (l.t * 4).floor(), 3);
        final g = glint > 0.9 - 0.2 * l.top ? Colors.white : Color.lerp(const Color(0xff303038), const Color(0xffa0a0b0), glint)!;
        q.quad(cam, at(t0, p0), at(t0, p1), at(t1, p1), at(t1, p0), g);
      }
    }
    q.draw(c);
  }

  // ------------------------------------------------------------------ the disco floor

  /// The floor's tiles: [_tilesX] across, [_tilesY] back, [_tileM] metres each,
  /// round the middle of the stage.
  static const _tilesX = 15, _tilesY = 11, _tileM = 0.56;

  /// How lit each tile is from what has happened — a step on it, a snare's spark —
  /// carried from frame to frame so it fades rather than blinks; and the kicks'
  /// rings (the beat each was born on, and where).
  final _floorLit = Float32List(_tilesX * _tilesY), _floorSpark = Float32List(_tilesX * _tilesY);
  final _floorRings = <(double, double, double)>[];
  double _kickWas = 0, _snareWas = 0, _dtNow = 1 / 60;
  int _sparks = 0;

  /// The tile under a point of the floor, as its index, or -1 off the floor.
  static int _tileAt(double x, double y) {
    final i = (x / _tileM + _tilesX / 2).floor(), j = (y / _tileM + _tilesY / 2).floor();
    return i < 0 || j < 0 || i >= _tilesX || j >= _tilesY ? -1 : j * _tilesX + i;
  }

  /// The disco: an LED floor that plays the record. Every step lights the tile it
  /// lands on; every kick sends a ring out from the lead; a snare scatters sparks;
  /// the bass breathes the floor and the wall behind it. Under that, a pattern for
  /// the section: a slow wave asleep, a chase stepping on the beat awake, the bands
  /// as an equaliser in the heat, the rows running at the camera through a build; a
  /// drop lands white. The dancers stand in its light, reflected in its glass.
  void _discoStage(DanceSurface c, Size s, DanceCam cam, _Look l, List<(DanceBody, DanceSpot, double)> bodies) {
    final pal = l.st.palette;
    final dt = _dtNow;
    final beatN = l.beats.floor(), barN = beatN ~/ 4;
    final hues = [pal.primary, pal.secondary, pal.accent];
    Color hue(int i, [double light = 0.56]) => hues[i % 3].withSaturation(0.95).withLightness(light).toColor();
    final since = l.since;
    final dropK = since != null && since >= 0 && since < 2 ? (1 - since / 2) * (1 - since / 2) : 0.0;
    final native = c is NativeDanceSurface;

    // 1. The room: near black, the back wall lit low in the bar's colour, breathing
    //    with the bass and the beat.
    c.fill(Offset.zero & s, const Color(0xff030205));
    final (wx, wy, wd) = cam.project(const V3(0, _tilesY * _tileM / 2 + 1.6, 0.5));
    if (wd > DanceCam.near) {
      final at = Offset(wx, wy), r = s.width * 0.8;
      final inner = hue(barN, 0.5).withValues(alpha: (0.14 + 0.36 * l.low + 0.18 * l.beat + 0.4 * dropK).clamp(0.0, 1.0));
      final outer = inner.withValues(alpha: 0);
      final q = DanceQuads();
      const seg = 28;
      for (var i = 0; i < seg; i++) {
        final a0 = i / seg * math.pi * 2, a1 = (i + 1) / seg * math.pi * 2;
        q.tri(at, at + Offset(math.cos(a0) * r, math.sin(a0) * r * 0.42), at + Offset(math.cos(a1) * r, math.sin(a1) * r * 0.42), inner, outer, outer);
      }
      q.draw(c, blend: BlendMode.plus);
    }

    // 2. What happened since the last frame: the steps, the kicks, the snares.
    final fade = math.exp(-dt / 0.5), sparkFade = math.exp(-dt / 0.16);
    for (var i = 0; i < _floorLit.length; i++) {
      _floorLit[i] *= fade;
      _floorSpark[i] *= sparkFade;
    }
    for (final (b, _, _) in bodies) {
      final lead = identical(b, _hero);
      for (final foot in const ['Foot_L', 'Foot_R']) {
        final p = b.jointWorld(foot, 0.6);
        if (p == null || p.z > 0.22) continue;
        final at = _tileAt(p.x, p.y);
        if (at < 0) continue;
        final k = (1 - p.z / 0.22) * (lead ? 1.0 : 0.7);
        if (_floorLit[at] < k) _floorLit[at] = k;
      }
    }
    final from = _hero?.spot;
    if (l.kick > 0.55 && _kickWas < 0.35) _floorRings.add((l.beats, from?.x ?? 0, from?.y ?? 0));
    _kickWas = l.kick;
    _floorRings.removeWhere((r) => l.beats - r.$1 > 1.6 || l.beats < r.$1);
    if (l.snare > 0.5 && _snareWas < 0.3) {
      _sparks++;
      for (var n = 0, many = 4 + (8 * l.energy).round(); n < many; n++) {
        _floorSpark[(memeHash(_sparks, n, 41) * _floorSpark.length).floor() % _floorSpark.length] = 1;
      }
    }
    _snareWas = l.snare;

    // 3. The lead's light: the floor's colour on the dancers, and their steps'.
    final rim = Color.lerp(hue(barN + 1, 0.62), Colors.white, dropK)!;

    // 4. The tiles: the section's pattern, the steps, the rings, the sparks; each a
    //    lit glass square, brighter at its middle, with a halo where it is lit.
    final pattern = l.rage ? 2 : (l.build > 0.25 ? 3 : (l.sleep ? 0 : 1));
    final grout = DanceQuads(), faces = DanceQuads(), halos = DanceQuads();
    const gap = 0.045, dark = Color(0xff07060b);
    for (var j = 0; j < _tilesY; j++) {
      for (var i = 0; i < _tilesX; i++) {
        final x0 = (i - _tilesX / 2) * _tileM, y0 = (j - _tilesY / 2) * _tileM;
        final cx = x0 + _tileM / 2, cy = y0 + _tileM / 2;
        final p00 = cam.project(V3(x0 + gap, y0 + gap, 0)), p10 = cam.project(V3(x0 + _tileM - gap, y0 + gap, 0));
        final p11 = cam.project(V3(x0 + _tileM - gap, y0 + _tileM - gap, 0)), p01 = cam.project(V3(x0 + gap, y0 + _tileM - gap, 0));
        if (p00.$3 < DanceCam.near || p10.$3 < DanceCam.near || p11.$3 < DanceCam.near || p01.$3 < DanceCam.near) continue;
        final r = math.sqrt(cx * cx + cy * cy);
        // Into the dark at the edges and the back: the floor is lit round the dancers.
        final away = (1 - r / 5.4).clamp(0.12, 1.0);
        double base;
        var baseCol = Color.lerp(hue(barN), hue(barN + 1), i / (_tilesX - 1))!;
        switch (pattern) {
          case 0:
            // Asleep: a slow wave out from the middle, as deep as the bass.
            base = 0.02 + 0.3 * math.pow(0.5 + 0.5 * math.sin(l.beats * math.pi / 4 - r * 1.3), 3) * (0.35 + 0.65 * l.low);
          case 1:
            // Awake: a chase stepping on the beat, the bass glowing under it.
            final on = (i + 2 * j + beatN) % 5 == 0;
            base = 0.02 + (on ? 0.25 + 0.55 * l.beat : 0.06 * l.low);
          case 2:
            // The heat: the bands as an equaliser, the lows in the middle and the
            // highs at the sides, each column as tall as its band, hotter at its top.
            final side = (i - (_tilesX - 1) / 2).abs() / ((_tilesX - 1) / 2);
            final band = side < 0.5 ? l.low + (l.mid - l.low) * side * 2 : l.mid + (l.high - l.mid) * (side - 0.5) * 2;
            final tall = math.pow(band.clamp(0.0, 1.0), 1.5) * 0.9 * _tilesY;
            base = j < tall ? 0.35 + 0.55 * (j + 1) / math.max(tall, 1) : 0.02;
            baseCol = Color.lerp(hue(barN), hue(barN + 2), (j / _tilesY).clamp(0.0, 1.0))!;
          default:
            // A build: the rows running at the camera, faster and brighter as it builds.
            final row = _tilesY - 1 - (l.beats * (1 + 3 * l.build)) % _tilesY;
            base = 0.02 + 0.85 * math.max(0.0, 1 - (j - row).abs() / 1.2) * (0.35 + 0.65 * l.build);
        }
        if (pattern != 2) base *= away;
        var ring = 0.0;
        for (final (born, rx, ry) in _floorRings) {
          final age = l.beats - born, w = math.sqrt((cx - rx) * (cx - rx) + (cy - ry) * (cy - ry)) - age * 4.5;
          ring = math.max(ring, math.exp(-w * w / 0.1) * (1 - age / 1.6) * away);
        }
        final at = j * _tilesX + i;
        final step = _floorLit[at], spark = _floorSpark[at];
        // Each thing that lights a tile lights it its own colour: the section's pattern
        // the bar's two, a step the lead's light, a kick's ring the third, a snare's
        // spark and a drop white.
        final sum = base + step + ring + spark + dropK;
        final k = math.pow(sum.clamp(0.0, 1.0), 1.25).toDouble();
        final w = math.max(sum, 1e-4);
        Color mixIn(Color a, Color b, double t) => Color.lerp(a, b, t.clamp(0.0, 1.0))!;
        var col = baseCol;
        col = mixIn(col, rim, step / w);
        col = mixIn(col, hue(barN + 2, 0.6), ring / (base + step + ring).clamp(1e-4, 9));
        col = mixIn(col, Colors.white, (spark + dropK) / w + (k > 0.9 ? (k - 0.9) * 4 : 0));
        final lit = k;
        final centre = Color.lerp(dark, col, lit)!.withValues(alpha: 0.7 + 0.28 * lit);
        final edge = Color.lerp(dark, col, lit * 0.45)!.withValues(alpha: 0.6 + 0.3 * lit);
        // The grout: the whole tile dark, so nothing behind the floor shows between them.
        final g00 = cam.project(V3(x0, y0, 0)), g10 = cam.project(V3(x0 + _tileM, y0, 0));
        final g11 = cam.project(V3(x0 + _tileM, y0 + _tileM, 0)), g01 = cam.project(V3(x0, y0 + _tileM, 0));
        if (g00.$3 > DanceCam.near && g10.$3 > DanceCam.near && g11.$3 > DanceCam.near && g01.$3 > DanceCam.near) {
          const groutCol = Color(0xff040307);
          grout
            ..tri(Offset(g00.$1, g00.$2), Offset(g10.$1, g10.$2), Offset(g11.$1, g11.$2), groutCol)
            ..tri(Offset(g00.$1, g00.$2), Offset(g11.$1, g11.$2), Offset(g01.$1, g01.$2), groutCol);
        }
        final pc = cam.project(V3(cx, cy, 0));
        final o = Offset(pc.$1, pc.$2), a = Offset(p00.$1, p00.$2), b = Offset(p10.$1, p10.$2), cc = Offset(p11.$1, p11.$2), d = Offset(p01.$1, p01.$2);
        faces
          ..tri(o, a, b, centre, edge, edge)
          ..tri(o, b, cc, centre, edge, edge)
          ..tri(o, cc, d, centre, edge, edge)
          ..tri(o, d, a, centre, edge, edge);
        if (lit > 0.3) {
          // The halo: the light spilling past the tile's edge onto its neighbours.
          const spill = 0.5;
          Offset out(double x, double y) {
            final p = cam.project(V3(x, y, 0));
            return Offset(p.$1, p.$2);
          }
          final e0 = out(x0 - _tileM * spill, y0 - _tileM * spill), e1 = out(x0 + _tileM * (1 + spill), y0 - _tileM * spill);
          final e2 = out(x0 + _tileM * (1 + spill), y0 + _tileM * (1 + spill)), e3 = out(x0 - _tileM * spill, y0 + _tileM * (1 + spill));
          final hot = col.withValues(alpha: 0.38 * lit * lit), none = col.withValues(alpha: 0);
          halos
            ..tri(o, e0, e1, hot, none, none)
            ..tri(o, e1, e2, hot, none, none)
            ..tri(o, e2, e3, hot, none, none)
            ..tri(o, e3, e0, hot, none, none);
        }
      }
    }
    grout.draw(c);
    // The reflections in the glass: on the grout, under the lit tiles.
    for (final (b, _, _) in bodies) {
      if (bodies.length > 4 && !identical(b, _hero)) continue;
      c.body(b, cam, _lit(l, rim, dim: 0.3, lead: false), underFloor: true);
    }
    faces.draw(c);
    halos.draw(c, blend: BlendMode.plus);
    for (final (b, _, _) in bodies) {
      c.floorShadow(b, cam, const V3(-0.2, -0.3, 1), const Color(0xff020203));
    }

    // 5. Over it: the mirror ball's glints, the beams in the heat and through a
    //    build, a drop's rings; then the dancers, lit by the floor.
    final cols = [hue(0, 0.6), hue(1, 0.6), hue(2, 0.62)];
    _ball(c, cam, l, cols);
    if (l.rage || l.build > 0.5) _beams(c, cam, l, cols, l.rage ? 0.5 + 0.5 * l.kick : l.build);
    _rings(c, cam, l, cols[2]);
    // On a canvas the bodies are marked (alpha 254/255, replacing), so the blend knows
    // them from the floor; the native stage has their coverage itself.
    for (final (b, _, _) in bodies) {
      c.body(b, cam, _lit(l, rim, lead: identical(b, _hero), alpha: native ? 1 : 254 / 255), blend: native ? BlendMode.srcOver : BlendMode.src);
    }
  }

  // ------------------------------------------------------------------ the stylised stage

  /// Where the figure's middle is on the picture (0..1), for the ascii's pop.
  Offset _popAt = const Offset(0.5, 0.45);

  void _artStage(DanceSurface c, Size s, DanceCam cam, _Look l, List<(DanceBody, DanceSpot, double)> bodies, DanceRig rig, double beats) {
    final pal = l.st.palette;
    final mid = cam.at(const V3(0, 0, 1.15));
    _popAt = Offset(mid.dx / s.width, mid.dy / s.height);
    switch (_art ?? DanceArt.mono) {
      case DanceArt.disco:
        _discoStage(c, s, cam, l, bodies);
      case DanceArt.mono:
        // Flat silhouettes, light on black: the page is the background's — on white
        // the difference makes them ink, on MilkDrop the keyhole makes them windows.
        const paper = Color(0xff000000);
        const ink = Color(0xfff3f2ee);
        c.fill(Offset.zero & s, paper);
        // The kick: the figure a hair bigger for a moment.
        _hero!.place(DanceSpot(scale: _heroScale * (1 + 0.018 * l.kick)));
        // On a canvas the bodies are marked (alpha 254/255, replacing), as the plain
        // look's are, so the blend knows them: the keyhole onto the background goes
        // through them. The native stage has their coverage itself.
        final native = c is NativeDanceSurface;
        for (final (b, _, _) in bodies) {
          c.body(b, cam, DanceLook3(flat: ink, textured: false, shadeFlat: false, alpha: native ? 1 : 254 / 255), twoSided: true, blend: native ? BlendMode.srcOver : BlendMode.src);
        }
      case DanceArt.trails:
        // The studio (its wash and its floor) only on black: on any other background
        // the background is the setting.
        c.fill(Offset.zero & s, Colors.black);
        if (l.ownSetting) {
          final deep = HSLColor.fromAHSL(1, pal.primary.hue, 0.35, 0.035).toColor();
          _wash(c, s, deep, const Color(0xff020203));
          _studioFloor(c, cam, l, bodies, pal.accent.withSaturation(0.3).withLightness(0.7).toColor());
        }
        _ribbons(c, cam, l, rig, beats, [
          pal.accent.withSaturation(0.9).withLightness(0.65).toColor(),
          pal.secondary.withSaturation(0.9).withLightness(0.6).toColor(),
          pal.primary.withSaturation(0.8).withLightness(0.7).toColor(),
        ]);
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, pal.accent.withLightness(0.7).toColor()), twoSided: true);
        }
      case DanceArt.ascii:
        // The figure lit bright on black; the finish turns it to text.
        c.fill(Offset.zero & s, Colors.black);
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, Colors.white), twoSided: true);
        }
      case DanceArt.dither:
        final top = HSLColor.fromAHSL(1, pal.primary.hue, 0.25, 0.3).toColor();
        if (l.ownSetting) {
          _glow(c, s, Offset(s.width / 2, s.height * 0.42), s.height * 0.9, top, Colors.black);
        } else {
          c.fill(Offset.zero & s, Colors.black);
        }
        // The chrome figure: its reflections are what the dots draw.
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, Colors.white), twoSided: true);
        }
      case DanceArt.contour:
      case DanceArt.halftone:
      case DanceArt.thermal:
      case DanceArt.lines:
      case DanceArt.crt:
        // The figures bright on black; the finish draws them its own way.
        c.fill(Offset.zero & s, Colors.black);
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, Colors.white), twoSided: true);
        }
      case DanceArt.fluid:
        c.fill(Offset.zero & s, Colors.black);
        if (c is NativeDanceSurface) {
          c.fluid(_splats(cam, bodies, s, l), [for (final (b, _, _) in bodies) b], [
            pal.primary.withSaturation(0.85).withLightness(0.5).toColor(),
            pal.secondary.withSaturation(0.85).withLightness(0.5).toColor(),
            pal.accent.withSaturation(0.9).withLightness(0.55).toColor(),
          ], l.kick, l.rage ? 1.0 : (l.sleep ? 0.45 : 0.75));
        }
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, pal.accent.withLightness(0.75).toColor()), twoSided: true);
        }
      case DanceArt.viewports:
        _viewports(c, s, l, beats);
      case DanceArt.dust:
        // The scans as dust: points over their skin that a drop blows off them, which
        // hang in the air, swirl, and come back to the body.
        c.fill(Offset.zero & s, Colors.black);
        final d = _dustNow(l, bodies.length);
        for (final (b, _, _) in bodies) {
          c.dust(b, cam, d);
        }
      case DanceArt.plain:
      case DanceArt.slit:
        // (The slit-scan: the plain bodies, which the stage draws out along their
        // own time — show_common.dart's treatOf, native/stage/src/fx.h.)
        // The models as they are, and nothing else: the scan's skin under a plain
        // daylight — no floor, no shadow, no studio, no page: the background is the
        // page (white, MilkDrop, anything). Drawn at alpha 254/255 (replacing, not
        // blending) so a canvas knows the bodies (under.frag's band).
        c.fill(Offset.zero & s, Colors.black);
        for (final (b, _, _) in bodies) {
          c.body(
              b,
              cam,
              const DanceLook3(
                key: V3(-0.35, -0.8, 0.65),
                keyColor: Color(0xfffffaf2),
                keyK: 0.55,
                fill: Color(0xffc8ccd4),
                fillK: 0.3,
                ambient: 0.5,
                rimK: 0,
                alpha: 254 / 255,
              ),
              blend: BlendMode.src);
        }
      case DanceArt.chrono:
        c.fill(Offset.zero & s, l.ownSetting ? const Color(0xff060606) : Colors.black);
        if (l.ownSetting) _studioFloor(c, cam, l, bodies, pal.primary.withSaturation(0.3).withLightness(0.7).toColor());
        _stamps(c, cam, l, rig, beats, pal.primary.withSaturation(0.3).withLightness(0.6).toColor());
        for (final (b, _, _) in bodies) {
          c.body(b, cam, _chrome(l, Colors.white), twoSided: true);
        }
    }
  }

  /// The dust as the record has it now: a drop blows it off the bodies (out in a beat,
  /// held in the air six, back over eight), a phrase now and then the same less far,
  /// asleep it drifts off and back; the kick shivers it. Coloured by the skin, a light
  /// of the palette, or the palette up the body — another every sixteen bars.
  DanceDust _dustNow(_Look l, int bodies) {
    final pal = l.st.palette;
    final salt = (l.st.master.trackId ?? 0) % 9973;
    double burst(double since) => since < 0
        ? 0
        : since < 1
            ? Curves.easeOutCubic.transform(since)
            : since < 7
                ? 1
                : since < 15
                    ? 1 - Curves.easeInOutCubic.transform((since - 7) / 8)
                    : 0;
    var k = l.since == null ? 0.0 : burst(l.since!);
    final phrase = (l.beats / 32).floor();
    if (!l.sleep && memeHash(salt, phrase, 59) < 0.35) k = math.max(k, 0.7 * burst(l.beats - phrase * 32));
    if (l.sleep) k = math.max(k, 0.12 + 0.14 * (0.5 + 0.5 * math.sin(l.beats * math.pi / 16)));
    final mode = (memeHash(salt, (l.beats / 64).floor(), 61) * 3).floor().clamp(0, 2);
    return DanceDust(
      size: 0.0055,
      explode: k,
      swirl: 0.6 + 0.8 * l.energy,
      rise: 0.35 + 0.3 * l.build,
      time: l.t,
      mode: mode,
      a: mode == 0 ? Colors.white : pal.accent.withSaturation(0.45).withLightness(0.85).toColor(),
      b: pal.primary.withSaturation(0.8).withLightness(0.55).toColor(),
      alpha: 0.45,
      density: (1.6 / math.max(1, bodies)).clamp(0.2, 1.0),
      shimmer: (l.kick + 0.5 * l.snare).clamp(0.0, 1.5),
    );
  }

  /// A model editor's viewports: the picture cut into a grid of panels, each a
  /// dancer seen straight on over the editor's ground grid, shaded by turns
  /// (textured, chrome, solid), every model dancing the lead's moves; the panel
  /// whose turn it is on the beat is outlined as the selection.
  void _viewports(DanceSurface c, Size s, _Look l, double beats) {
    final st = l.st;
    final salt = st.master.trackId ?? 0;
    final (cols, rows) = switch (l.mood) {
      MemeMood.sleep => (2, 2),
      MemeMood.rage => memeHash(salt % 9973, (beats / 16).floor(), 5) < 0.5 ? (4, 3) : (3, 3),
      _ => (3, 2),
    };
    c.fill(Offset.zero & s, const Color(0xff050506));
    final models = DanceModels.pool(st.macros.dancersOff);
    final pose = _pose!;
    final bob = l.sleep ? 0.0 : 0.022 * l.kick;
    final posed = <String, DanceBody>{};
    const gutter = 3.0;
    final cw = s.width / cols, ch = s.height / rows;
    final step = (l.beats * (l.rage ? 2 : 1)).floor();
    final pal = st.palette;
    final sel = HSLColor.fromAHSL(1, 30, 0.95, 0.58).toColor(); // the editor's orange
    for (var r = 0; r < rows; r++) {
      for (var k = 0; k < cols; k++) {
        final i = r * cols + k;
        final rect = Rect.fromLTWH(k * cw + gutter, r * ch + gutter, cw - 2 * gutter, ch - 2 * gutter);
        // the panel: a soft vertical wash, an editor's grey kept dark (MilkDrop shows
        // through it under the contrast)
        final q = DanceQuads()
          ..tri(rect.topLeft, rect.topRight, rect.bottomRight, const Color(0xff19191c), const Color(0xff19191c), const Color(0xff0c0c0e))
          ..tri(rect.topLeft, rect.bottomRight, rect.bottomLeft, const Color(0xff19191c), const Color(0xff0c0c0e), const Color(0xff0c0c0e));
        q.draw(c, blend: BlendMode.src);
        c.clip(rect);
        // a front camera framing one dancer in this panel: the whole picture's size,
        // its focal length the panel's, its middle moved to the panel's
        const fov = 0.6, dist = 4.0, height = 1.15, aim = 0.92;
        final focal = rect.height / 2 / math.tan(fov / 2);
        final full = 2 * math.atan(s.height / 2 / focal);
        final cam = DanceCam(
          eye: const V3(0, -dist, height),
          target: const V3(0, 0, aim),
          size: s,
          fov: full,
          shift: Offset((rect.center.dx - s.width / 2) / s.width, (rect.center.dy - s.height / 2) / s.height),
        );
        c.camera(cam);
        // the ground grid, a metre a line, the two axes in red and green
        final g = DanceQuads();
        for (var x = -4; x <= 4; x++) {
          final axis = x == 0;
          final col = axis ? const Color(0xff9a3b3b).withValues(alpha: 0.0) : const Color(0x33a0a0a8);
          g.quad(cam, V3(x - 0.008, -2, 0), V3(x + 0.008, -2, 0), V3(x + 0.008, 6, 0), V3(x - 0.008, 6, 0), col);
        }
        for (var y = -2; y <= 6; y++) {
          final col = y == 0 ? const Color(0xff9a3b3b) : const Color(0x33a0a0a8);
          g.quad(cam, V3(-4, y - 0.008, 0), V3(4, y - 0.008, 0), V3(4, y + 0.008, 0), V3(-4, y + 0.008, 0), col);
        }
        g.quad(cam, const V3(-0.01, -2, 0), const V3(0.01, -2, 0), const V3(0.01, 6, 0), const V3(-0.01, 6, 0), const Color(0xff5a8a3a));
        g.draw(c);
        // the dancer: the panels' models by turns, all on the lead's line
        final model = models[(i + salt) % models.length];
        final a = _ready(model);
        final rig = a.rig!;
        final body = _bodies.putIfAbsent('viewport/$model/$i', () => DanceBody(rig.meshes.first, a.skin!, gpu: gpu));
        final twin = posed[model];
        final sc = _scaleOf(rig);
        if (twin != null) {
          body.copyPose(twin);
        } else {
          _lead.pose(rig, beats, pose);
          pose.hips[2] -= bob / sc;
          body.pose(rig, pose);
          posed[model] = body;
        }
        body.place(DanceSpot(scale: sc));
        final look = switch (i % 3) {
          0 => _lit(l, pal.accent.withLightness(0.7).toColor()),
          1 => _chrome(l, pal.accent.withLightness(0.75).toColor()),
          _ => DanceLook3(flat: const Color(0xff8a8a90), textured: false, rim: Colors.white, rimK: 0.2, key: const V3(-0.4, -0.8, 0.6)),
        };
        c.floorShadow(body, cam, const V3(0.25, -0.35, 1), const Color(0xff101012));
        c.body(body, cam, look, twoSided: true);
        c.clip(null);
        // the selection: the panel whose turn it is, outlined
        if (step % (rows * cols) == i) {
          final o = DanceQuads();
          const t = 2.0;
          for (final e in [
            Rect.fromLTWH(rect.left, rect.top, rect.width, t),
            Rect.fromLTWH(rect.left, rect.bottom - t, rect.width, t),
            Rect.fromLTWH(rect.left, rect.top, t, rect.height),
            Rect.fromLTWH(rect.right - t, rect.top, t, rect.height),
          ]) {
            o
              ..tri(e.topLeft, e.topRight, e.bottomRight, sel)
              ..tri(e.topLeft, e.bottomRight, e.bottomLeft, sel);
          }
          o.draw(c);
        }
      }
    }
  }

  /// Where the fluid is pushed: every body's hands, feet and head, where they are on
  /// the picture and how fast they move there (against last frame), as splats — the
  /// lead's first, then the others' hands, up to thirty-two.
  List<(double, double, double, double, double)> _splats(DanceCam cam, List<(DanceBody, DanceSpot, double)> bodies, Size s, _Look l) {
    final out = <(double, double, double, double, double)>[];
    final now = <(DanceBody, String), Offset>{};
    final dt = (l.t - _splatT).clamp(1 / 240, 0.1);
    _splatT = l.t;
    for (final (b, _, _) in bodies) {
      final lead = identical(b, _hero);
      for (final j in lead ? const ['Hand_L', 'Hand_R', 'Toes_L', 'Toes_R', 'Head'] : const ['Hand_L', 'Hand_R']) {
        if (out.length >= 32) break;
        final p = b.jointWorld(j, j == 'Head' ? 0.16 : 0.08);
        if (p == null) continue;
        final (x, y, d) = cam.project(p);
        if (d < DanceCam.near) continue;
        final at = Offset(x, y);
        now[(b, j)] = at;
        final was = _jointsWas[(b, j)];
        if (was == null) continue;
        final v = (at - was) / dt;
        // as wide as a hand is near, wider for the head
        final r = cam.scaleAt(d) * (j == 'Head' ? 0.22 : 0.14);
        out.add((x, y, v.dx, v.dy, r));
      }
    }
    _jointsWas
      ..clear()
      ..addAll(now);
    return out;
  }

  final _jointsWas = <(DanceBody, String), Offset>{};
  double _splatT = 0;

  /// The figure in polished chrome (DanceBody's chrome): the studio round it in its
  /// surface, faintly tinted by the record's colour, a rim of [rim]. [dim] scales it
  /// all (an afterimage's share).
  DanceLook3 _chrome(_Look l, Color rim, {double dim = 1}) => DanceLook3(
        textured: false,
        chrome: true,
        keyColor: Color.lerp(Colors.white, l.st.palette.secondary.withSaturation(0.6).withLightness(0.75).toColor(), 0.18)!,
        rim: rim,
        rimK: 0.25 + 0.2 * l.beat,
        dim: dim,
      );

  /// A studio floor under the figure: a soft pool of light and the figure's shadow
  /// in it, so it stands somewhere rather than floating in the dark.
  void _studioFloor(DanceSurface c, DanceCam cam, _Look l, List<(DanceBody, DanceSpot, double)> bodies, Color light) {
    final q = DanceQuads();
    const seg = 28;
    final o = cam.at(const V3(0, 0, 0));
    final k = 0.16 + 0.05 * l.beat;
    for (var i = 0; i < seg; i++) {
      final t0 = i / seg * math.pi * 2, t1 = (i + 1) / seg * math.pi * 2;
      q.tri(o, cam.at(V3(math.cos(t0) * 2.4, math.sin(t0) * 1.6, 0)), cam.at(V3(math.cos(t1) * 2.4, math.sin(t1) * 1.6, 0)), light.withValues(alpha: k),
          light.withValues(alpha: 0), light.withValues(alpha: 0));
    }
    q.draw(c, blend: BlendMode.plus);
    for (final (b, _, _) in bodies) {
      c.floorShadow(b, cam, const V3(0.25, -0.35, 1), const Color(0xff030303));
    }
  }

  /// Light swept behind the hands, the feet and the head: where they were over the
  /// last beat or two, as ribbons thinning and fading into the past.
  void _ribbons(DanceSurface c, DanceCam cam, _Look l, DanceRig rig, double beats, List<Color> cols) {
    final span = switch (l.mood) {
      MemeMood.rage => 1.75,
      MemeMood.sleep => 2.0,
      MemeMood.wake => 1.25,
      MemeMood.vibe => 1.4,
    };
    const n = 30;
    final joints = [('Hand_L', 0.09, 0.07, 0), ('Hand_R', 0.09, 0.07, 0), ('Toes_L', 0.05, 0.045, 1), ('Toes_R', 0.05, 0.045, 1), ('Head', 0.16, 0.05, 2)];
    final ids = [for (final j in joints) rig.bone(j.$1)];
    final pts = [for (var j = 0; j < joints.length; j++) List<Offset>.filled(n + 1, Offset.zero)];
    final px = [for (var j = 0; j < joints.length; j++) List<double>.filled(n + 1, 0)];
    final pose = _pose!;
    for (var k = 0; k <= n; k++) {
      _lead.pose(rig, beats - span * k / n, pose);
      rig.solve(pose, _histW);
      for (var j = 0; j < joints.length; j++) {
        if (ids[j] < 0) continue;
        DanceRig.jointAt(_histW, ids[j], joints[j].$2, _p3);
        final (x, y, d) = cam.project(V3(_p3[0], _p3[1], _p3[2]) * _heroScale);
        pts[j][k] = Offset(x, y);
        px[j][k] = cam.scaleAt(d);
      }
    }
    final q = DanceQuads();
    final glow = 0.75 + 0.25 * l.beat;
    for (var j = 0; j < joints.length; j++) {
      if (ids[j] < 0) continue;
      final p = pts[j];
      final col = cols[joints[j].$4];
      Offset side(int k) {
        final a = p[math.max(0, k - 1)], b = p[math.min(n, k + 1)];
        final d = b - a;
        final len = d.distance;
        return len < 1e-3 ? Offset.zero : Offset(-d.dy / len, d.dx / len);
      }

      for (var k = 0; k < n; k++) {
        final t0 = k / n, t1 = (k + 1) / n;
        final kw = 1 + 0.45 * l.kick;
        final w0 = joints[j].$3 * kw * px[j][k] * math.pow(1 - t0, 0.6), w1 = joints[j].$3 * kw * px[j][k + 1] * math.pow(1 - t1, 0.6);
        final c0 = col.withValues(alpha: (glow * math.pow(1 - t0, 1.5)).clamp(0.0, 1.0));
        final c1 = col.withValues(alpha: (glow * math.pow(1 - t1, 1.5)).clamp(0.0, 1.0));
        final s0 = side(k) * w0.toDouble(), s1 = side(k + 1) * w1.toDouble();
        q.tri(p[k] + s0, p[k] - s0, p[k + 1] - s1, c0, c0, c1);
        q.tri(p[k] + s0, p[k + 1] - s1, p[k + 1] + s1, c0, c1, c1);
      }
    }
    q.draw(c, blend: BlendMode.plus);
  }

  /// The chronophotograph's stamps: the figure where it was every half beat (a
  /// quarter in a drop), translucent and added, so they glow where they overlap,
  /// fading with age; the newest comes in bright.
  void _stamps(DanceSurface c, DanceCam cam, _Look l, DanceRig rig, double beats, Color tint) {
    final step = l.rage ? 0.25 : 0.5;
    final count = l.rage ? 8 : 6;
    final pose = _pose!;
    final last = (beats / step).floor() * step;
    for (var k = count; k >= 1; k--) {
      final g = _ghost(rig, k - 1);
      _lead.pose(rig, last - (k - 1) * step - (beats - last < 0.02 ? step : 0), pose);
      g.pose(rig, pose);
      g.place(DanceSpot(scale: _heroScale));
      final age = (k - 1) / count;
      final fresh = k == 1 ? (1 - (beats - last) / (step * 0.6)).clamp(0.0, 1.0) : 0.0;
      final k0 = (0.42 * math.pow(1 - age, 1.6) + 0.25 * fresh).toDouble();
      c.body(g, cam, _chrome(l, Color.lerp(tint, Colors.white, 0.3)!, dim: k0), twoSided: true, blend: BlendMode.plus);
    }
  }

  /// The ascii or dither finish over the stylised stage's picture.
  ui.Image _post(ui.Image img, int w, int h, StagePrograms p, _Look l, {bool lens = false}) {
    final program = p.sims['dance_fx'];
    if (program == null) return img;
    final fx = _fx ??= program.fragmentShader();
    final glyphs = _glyphs ??= _makeGlyphs();
    final (:mode, :ink, :paper, :cell, :tint) = lens
        ? (mode: 7, ink: Colors.white, paper: Colors.black, cell: DanceFrame.fisheyeEdge, tint: math.tan(DanceFrame.fisheyeFov / 2))
        : _postParams(l, h);
    fx
      ..setFloat(0, w.toDouble())
      ..setFloat(1, h.toDouble())
      ..setFloat(2, mode.toDouble())
      ..setFloat(3, cell)
      ..setFloat(4, ink.r)
      ..setFloat(5, ink.g)
      ..setFloat(6, ink.b)
      ..setFloat(7, paper.r)
      ..setFloat(8, paper.g)
      ..setFloat(9, paper.b)
      ..setFloat(10, tint)
      ..setFloat(11, _ramp.length.toDouble())
      ..setFloat(12, l.kick.clamp(0.0, 1.0))
      ..setFloat(13, _popAt.dx)
      ..setFloat(14, _popAt.dy)
      ..setFloat(15, _t)
      // The figure's coverage out (uCoverageOut): the lens passes the marks through;
      // a treatment marks its glyphs, dots and lines, so a window or a keyhole knows them.
      ..setFloat(16, lens ? 1 : 2)
      ..setImageSampler(0, img)
      ..setImageSampler(1, glyphs);
    setFxKnobs(fx, 17, l.st, lens ? null : _fxName);
    final r = ui.PictureRecorder();
    Canvas(r).drawRect(Rect.fromLTWH(0, 0, w.toDouble(), h.toDouble()), Paint()..shader = fx);
    final pic = r.endRecording();
    final out = pic.toImageSync(w, h);
    pic.dispose();
    img.dispose();
    return out;
  }

  /// The ascii's or the dither's colours and cell for a picture [h] high.
  ({int mode, Color ink, Color paper, double cell, double tint}) _postParams(_Look l, int h) {
    final q = _postDrawn(l, h);
    // Through the hands' knobs for the treatment (state/show/show_tune.dart).
    final t = tunedCell(l.st, _fxName, q.cell, q.tint);
    return (mode: q.mode, ink: q.ink, paper: q.paper, cell: t.cell, tint: t.tint);
  }

  /// The treatment the finish draws, by name (show_tune.dart's): the ascii where the
  /// art is none of them.
  String get _fxName => _art != null && treatmentFxMode.containsKey(_art!.name) ? _art!.name : 'ascii';

  /// The finish's colours and cell as the look draws them, before the knobs.
  ({int mode, Color ink, Color paper, double cell, double tint}) _postDrawn(_Look l, int h) {
    final pal = l.st.palette;
    final mode = danceFxMode[_art] ?? 1;
    final dark = HSLColor.fromAHSL(1, pal.primary.hue, 0.45, 0.035).toColor();
    return switch (_art) {
      DanceArt.dither => (mode: mode, ink: const Color(0xffeee7d6), paper: HSLColor.fromAHSL(1, pal.primary.hue, 0.4, 0.07).toColor(), cell: math.max(2.0, h / 220), tint: 0.0),
      DanceArt.contour => (mode: mode, ink: pal.accent.withSaturation(0.85).withLightness(0.62).toColor(), paper: dark, cell: 0.0, tint: 0.0),
      DanceArt.halftone => (mode: mode, ink: pal.primary.withSaturation(0.9).withLightness(0.55).toColor(), paper: const Color(0xff050506), cell: math.max(4.0, h / (l.rage ? 80 : 110)), tint: 0.0),
      DanceArt.thermal => (mode: mode, ink: Colors.white, paper: Colors.black, cell: 0.0, tint: 0.0),
      DanceArt.crt => (mode: mode, ink: crtInk, paper: crtPaper, cell: math.max(3.0, h / (l.rage ? 110 : 135)), tint: 0.2),
      DanceArt.lines => (mode: mode, ink: pal.accent.withSaturation(0.35).withLightness(0.85).toColor(), paper: const Color(0xff030303), cell: math.max(5.0, h / 72), tint: 0.0),
      _ => (mode: mode, ink: pal.accent.withSaturation(0.55).withLightness(0.78).toColor(), paper: const Color(0xff040404), cell: h / (l.rage ? 52 : 40), tint: 0.2),
    };
  }

  /// The glyph ramp, light to dense, white on clear, side by side, as RGBA bytes:
  /// for the native stage's ascii.
  static Future<(int, int, Uint8List)?> glyphBytes() async {
    final img = _glyphs ??= _makeGlyphs();
    final data = await img.toByteData(format: ui.ImageByteFormat.rawRgba);
    return data == null ? null : (img.width, img.height, data.buffer.asUint8List());
  }

  static int get glyphCount => _ramp.length;

  /// The glyph ramp as an image, for a treatment pass over any scene (show_canvas.dart).
  static ui.Image get glyphAtlas => _glyphs ??= _makeGlyphs();

  /// The glyph ramp, light to dense, white on clear, side by side.
  static ui.Image _makeGlyphs() {
    const gw = 24.0, gh = 40.0;
    final r = ui.PictureRecorder();
    final c = Canvas(r);
    for (var i = 0; i < _ramp.length; i++) {
      final tp = TextPainter(
        text: TextSpan(text: _ramp[i], style: const TextStyle(fontFamily: 'monospace', fontSize: 34, height: 1, color: Colors.white, fontWeight: FontWeight.w600)),
        textDirection: TextDirection.ltr,
      )..layout();
      tp.paint(c, Offset(i * gw + (gw - tp.width) / 2, (gh - tp.height) / 2));
      tp.dispose();
    }
    final pic = r.endRecording();
    final img = pic.toImageSync((gw * _ramp.length).round(), gh.round());
    pic.dispose();
    return img;
  }

  /// Over it all: the drop's flash, brief.
  @override
  void dispose() {
    for (final b in [..._bodies.values, ..._ghosts]) {
      b.dispose();
    }
    _fx?.dispose();
    _fx = null;
    _out?.dispose();
    _out = null;
  }
}

/// What the dancers leave for the scene after them: every body's bones as segments
/// in the world (a joint to its parent), and the camera they were seen by. The flock
/// (show_flock.dart) seeds its birds along them and holds that camera for a bar, so
/// the dancer turns into birds where she stood. Fresh for a few seconds.
class DanceHandoff {
  const DanceHandoff._();
  static const _most = 12 * 32;

  /// x0 y0 z0 x1 y1 z1 per segment, [count] of them.
  static final segments = Float32List(_most * 6);
  static int count = 0;
  static V3 eye = const V3(0, -4, 1.2), target = const V3(0, 0, 1);
  static double fov = 0.62, roll = 0;
  static DateTime at = DateTime.fromMillisecondsSinceEpoch(0);

  static bool get fresh => count > 0 && DateTime.now().difference(at) < const Duration(seconds: 3);

  static void note(List<(DanceBody, DanceSpot, double)> bodies, DanceRig rig, DanceCam cam) {
    var n = 0;
    for (final (b, _, _) in bodies) {
      for (var i = 0; i < rig.bones && n < _most; i++) {
        final p = rig.parent[i];
        if (p < 0) continue;
        final a = b.jointWorld(rig.names[i], 0), q = b.jointWorld(rig.names[p], 0);
        if (a == null || q == null) continue;
        final o = n * 6;
        segments[o] = a.x;
        segments[o + 1] = a.y;
        segments[o + 2] = a.z;
        segments[o + 3] = q.x;
        segments[o + 4] = q.y;
        segments[o + 5] = q.z;
        n++;
      }
      if (n >= _most) break;
    }
    if (n == 0) return;
    count = n;
    eye = cam.eye;
    target = cam.target;
    fov = cam.fov;
    roll = cam.roll;
    at = DateTime.now();
  }
}

/// The frame's facts the stages read.
class _Look {
  _Look(this.st, Map<String, double> f, this.mood, this.beats, this.since, this.heat, this.wakeK, this.kick)
      : beat = f['dyn.beat.decay'] ?? 0,
        snare = f['dyn.hit.snare'] ?? 0,
        top = f['dyn.hit.top'] ?? 0,
        low = f['dyn.band.low'] ?? 0,
        mid = f['dyn.band.mid'] ?? 0,
        high = f['dyn.band.high'] ?? 0,
        build = f['master.build.k'] ?? 0,
        energy = f['dyn.energy'] ?? 0,
        t = st.now.millisecondsSinceEpoch / 1000 % 10000;
  final ShowState st;
  final MemeMood mood;

  /// On black: the stage draws its own setting (a wash, a floor, a glow); on any
  /// other background that is the setting, and the figure stands alone on it.
  bool get ownSetting => st.rig.ground.kind == Ground.black;
  final double beats, heat, wakeK, kick, beat, t;

  /// The snare's and the top's hits, the bands' levels (0..1, each against its own
  /// recent range), how far into a build, the energy.
  final double snare, top, low, mid, high, build, energy;
  final double? since;
  bool get rage => mood == MemeMood.rage;
  bool get sleep => mood == MemeMood.sleep;
}
