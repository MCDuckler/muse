// The splat room's settings (the scene `splat-room`, lib/src/ui/show/show_splat.dart):
// which scan, how it is fitted round the dancers, and how the beat changes it — kept
// in the pool, carried to every stage with the frame's macros.
//
// The beat changes the scan's own colours and places, never paints over them: a
// splat's colour is brightened, turned round the hue circle or pulled toward a tint
// by its own light; its place pushed away from the camera, scattered, swollen or
// lifted. How much a splat is touched goes by its distance from the camera ([reach]):
// the near ones, the far ones, all alike, or a ring running out from the camera on
// each hit.
import 'dart:convert';
import 'dart:math' as math;

/// Which way the scan stands: the axis that is up in its file. COLMAP's, and most
/// trainers', is y down.
enum SplatUp { yDown, yUp, zUp, zDown }

/// What sets the beat off.
enum SplatSource { kick, snare, bass, beat, energy }

/// Which splats the beat touches, by their distance from the camera.
enum SplatReach { near, far, ring, all }

/// What the beat does to a splat's colour.
enum SplatColour { none, glow, hue, tint }

/// What the beat does to a splat's place.
enum SplatMove { none, push, scatter, swell, lift }

class SplatSpec {
  const SplatSpec({
    this.path = '',
    this.up = SplatUp.yDown,
    this.scale = 1,
    this.turn = 0,
    this.x = 0,
    this.y = 0,
    this.lift = 0,
    this.dancers = true,
    this.cut = 0.03,
    this.shine = true,
    this.source = SplatSource.kick,
    this.reach = SplatReach.ring,
    this.near = 1,
    this.far = 8,
    this.speed = 4,
    this.width = 0.8,
    this.colour = SplatColour.glow,
    this.colourAmount = 0.8,
    this.move = SplatMove.push,
    this.moveAmount = 0.3,
    this.decay = 0.5,
  });

  /// The .ply on this computer, or empty for none.
  final String path;

  final SplatUp up;

  /// × the fit's own size (which makes the room's height, its middle 90%, 2.6 m).
  final double scale;

  /// Turned round the dancers, degrees.
  final double turn;

  /// Where the dancers stand in the room, metres from its middle; and the floor
  /// raised or lowered under them.
  final double x, y, lift;

  /// The dancers in the room, or the room alone (the camera dances on either way).
  final bool dancers;

  /// The faintest splat drawn (its opacity, 0..1): higher clears the haze.
  final double cut;

  /// The scan's colours as they change with the angle (its harmonics); off, flat
  /// and a little quicker.
  final bool shine;

  final SplatSource source;
  final SplatReach reach;

  /// Near and far: where [SplatReach.near] fades out and [SplatReach.far] fades in,
  /// metres from the camera.
  final double near, far;

  /// The ring's speed (metres a beat) and its width (metres).
  final double speed, width;

  final SplatColour colour;

  /// How hard the beat changes the colours, 0..2.
  final double colourAmount;

  final SplatMove move;

  /// How hard the beat moves the splats, 0..2.
  final double moveAmount;

  /// How long a hit lasts, in beats.
  final double decay;

  static const standard = SplatSpec();

  /// Whether there is a scan to draw.
  bool get on => path.isNotEmpty;

  SplatSpec copyWith({
    String? path,
    SplatUp? up,
    double? scale,
    double? turn,
    double? x,
    double? y,
    double? lift,
    bool? dancers,
    double? cut,
    bool? shine,
    SplatSource? source,
    SplatReach? reach,
    double? near,
    double? far,
    double? speed,
    double? width,
    SplatColour? colour,
    double? colourAmount,
    SplatMove? move,
    double? moveAmount,
    double? decay,
  }) =>
      SplatSpec(
        path: path ?? this.path,
        up: up ?? this.up,
        scale: scale ?? this.scale,
        turn: turn ?? this.turn,
        x: x ?? this.x,
        y: y ?? this.y,
        lift: lift ?? this.lift,
        dancers: dancers ?? this.dancers,
        cut: cut ?? this.cut,
        shine: shine ?? this.shine,
        source: source ?? this.source,
        reach: reach ?? this.reach,
        near: near ?? this.near,
        far: far ?? this.far,
        speed: speed ?? this.speed,
        width: width ?? this.width,
        colour: colour ?? this.colour,
        colourAmount: colourAmount ?? this.colourAmount,
        move: move ?? this.move,
        moveAmount: moveAmount ?? this.moveAmount,
        decay: decay ?? this.decay,
      );

  /// The knobs' reach, for the panel and for reading a document.
  static const ranges = <String, (double, double)>{
    'scale': (0.1, 5),
    'turn': (-180, 180),
    'x': (-10, 10),
    'y': (-10, 10),
    'lift': (-3, 3),
    'cut': (0, 0.6),
    'near': (0, 30),
    'far': (0.5, 60),
    'speed': (0.5, 20),
    'width': (0.1, 5),
    'colourAmount': (0, 2),
    'moveAmount': (0, 2),
    'decay': (0.05, 4),
  };

  Map<String, dynamic> toJson() => {
        'path': path,
        'up': up.name,
        'scale': scale,
        'turn': turn,
        'x': x,
        'y': y,
        'lift': lift,
        'dancers': dancers,
        'cut': cut,
        'shine': shine,
        'source': source.name,
        'reach': reach.name,
        'near': near,
        'far': far,
        'speed': speed,
        'width': width,
        'colour': colour.name,
        'colourAmount': colourAmount,
        'move': move.name,
        'moveAmount': moveAmount,
        'decay': decay,
      };

  factory SplatSpec.fromJson(Object? j) {
    if (j is! Map) return standard;
    const s = standard;
    double k(String key, double rest) {
      final v = j[key];
      final r = ranges[key];
      if (v is! num) return rest;
      return r == null ? v.toDouble() : v.toDouble().clamp(r.$1, r.$2);
    }

    T one<T extends Enum>(List<T> all, Object? v, T rest) => all.where((x) => x.name == v).firstOrNull ?? rest;
    return SplatSpec(
      path: j['path'] is String ? j['path'] as String : s.path,
      up: one(SplatUp.values, j['up'], s.up),
      scale: k('scale', s.scale),
      turn: k('turn', s.turn),
      x: k('x', s.x),
      y: k('y', s.y),
      lift: k('lift', s.lift),
      dancers: j['dancers'] is bool ? j['dancers'] as bool : s.dancers,
      cut: k('cut', s.cut),
      shine: j['shine'] is bool ? j['shine'] as bool : s.shine,
      source: one(SplatSource.values, j['source'], s.source),
      reach: one(SplatReach.values, j['reach'], s.reach),
      near: k('near', s.near),
      far: k('far', s.far),
      speed: k('speed', s.speed),
      width: k('width', s.width),
      colour: one(SplatColour.values, j['colour'], s.colour),
      colourAmount: k('colourAmount', s.colourAmount),
      move: one(SplatMove.values, j['move'], s.move),
      moveAmount: k('moveAmount', s.moveAmount),
      decay: k('decay', s.decay),
    );
  }

  @override
  bool operator ==(Object other) => other is SplatSpec && jsonEncode(other.toJson()) == jsonEncode(toJson());
  @override
  int get hashCode => jsonEncode(toJson()).hashCode;
}

/// Where a scan lies, as the stage read it: for the fit.
class SplatFacts {
  const SplatFacts({required this.count, required this.degree, required this.mip, required this.p5, required this.p50, required this.p95});
  final int count, degree;
  final bool mip;

  /// x, y, z of the solid splats at 5%, 50% and 95%.
  final List<double> p5, p50, p95;
}

/// The room fitted round the dancers: the scan's point p stands at
/// rot · (p · scale) + offset, in the stage's metres (z up, the dancers on the floor
/// at the origin). [rot] is column-major, as GL takes it.
class SplatFit {
  const SplatFit(this.rot, this.scale, this.offset);
  final List<double> rot;
  final double scale;
  final List<double> offset;

  /// The scan's up axis into z, then turned [SplatSpec.turn] round it.
  static SplatFit of(SplatSpec s, SplatFacts f) {
    // columns: where the scan's x, y and z go
    final List<List<double>> axes = switch (s.up) {
      SplatUp.yDown => [
          [1, 0, 0],
          [0, 0, -1],
          [0, 1, 0]
        ],
      SplatUp.yUp => [
          [1, 0, 0],
          [0, 0, 1],
          [0, -1, 0]
        ],
      SplatUp.zUp => [
          [1, 0, 0],
          [0, 1, 0],
          [0, 0, 1]
        ],
      SplatUp.zDown => [
          [1, 0, 0],
          [0, -1, 0],
          [0, 0, -1]
        ],
    };
    final a = s.turn * 3.141592653589793 / 180;
    final c = math.cos(a), sn = math.sin(a);
    final rot = <double>[
      for (final col in axes) ...[c * col[0] - sn * col[1], sn * col[0] + c * col[1], col[2]],
    ];
    final upAxis = s.up == SplatUp.yDown || s.up == SplatUp.yUp ? 1 : 2;
    final down = s.up == SplatUp.yDown || s.up == SplatUp.zDown;
    final height = (f.p95[upAxis] - f.p5[upAxis]).abs();
    final scale = (height > 1e-6 ? 2.6 / height : 1.0) * s.scale;
    // The anchor: the middle of the room across, its floor (the low 5% of the solid
    // splats) under it.
    final anchor = [f.p50[0], f.p50[1], f.p50[2]];
    anchor[upAxis] = down ? f.p95[upAxis] : f.p5[upAxis];
    final offset = <double>[
      for (var r = 0; r < 3; r++) -(rot[r] * anchor[0] + rot[3 + r] * anchor[1] + rot[6 + r] * anchor[2]) * scale,
    ];
    // The dancers stand at x, y in the room: the room moves the other way.
    offset[0] -= s.x;
    offset[1] -= s.y;
    offset[2] -= s.lift;
    return SplatFit(rot, scale, offset);
  }
}
