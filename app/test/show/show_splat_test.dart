import 'package:flutter_test/flutter_test.dart';
import 'package:muse/src/state/show/show_splat.dart';
import 'package:muse/src/state/show/show_state.dart';

void main() {
  // A scan as a COLMAP-trained one lies: y down, the floor at y = 3, the room 5 units
  // high (y from -2 to 3), its middle at x 1, z -1.
  const facts = SplatFacts(count: 1000, degree: 3, mip: true, p5: [-6, -2, -6], p50: [1, 0.5, -1], p95: [8, 3, 5]);

  List<double> at(SplatFit f, List<double> p) => [
        for (var r = 0; r < 3; r++) f.rot[r] * p[0] * f.scale + f.rot[3 + r] * p[1] * f.scale + f.rot[6 + r] * p[2] * f.scale + f.offset[r],
      ];

  test('the fit stands the room on its floor round the dancers', () {
    final f = SplatFit.of(SplatSpec.standard, facts);
    expect(f.scale, closeTo(2.6 / 5, 1e-9));
    // the middle of the floor under the dancers' feet
    final floor = at(f, [1, 3, -1]);
    for (final v in floor) {
      expect(v, closeTo(0, 1e-9));
    }
    // y down: a point higher up in the scan (smaller y) is higher on the stage
    expect(at(f, [1, -2, -1])[2], closeTo(2.6, 1e-9));
  });

  test('the dancers moved in the room move the room the other way', () {
    final f = SplatFit.of(SplatSpec.standard.copyWith(x: 2, y: -1, lift: 0.5), facts);
    final floor = at(f, [1, 3, -1]);
    expect(floor[0], closeTo(-2, 1e-9));
    expect(floor[1], closeTo(1, 1e-9));
    expect(floor[2], closeTo(-0.5, 1e-9));
  });

  test('a turn keeps the floor level and the size', () {
    final f = SplatFit.of(SplatSpec.standard.copyWith(turn: 90, scale: 2), facts);
    expect(f.scale, closeTo(2 * 2.6 / 5, 1e-9));
    final a = at(f, [2, 3, -1]); // a unit across from the middle, on the floor
    expect(a[2], closeTo(0, 1e-9));
    expect(a[0], closeTo(0, 1e-9));
    expect(a[1], closeTo(f.scale, 1e-9));
  });

  test('the settings go through JSON and through the frame', () {
    final s = SplatSpec.standard.copyWith(
        path: r'X:\Code\room.ply', up: SplatUp.zUp, reach: SplatReach.far, colour: SplatColour.tint, move: SplatMove.swell, near: 2, dancers: false);
    expect(SplatSpec.fromJson(s.toJson()), s);
    final m = ShowMacros.fromJson(const ShowMacros().copyWith(splat: s).toJson());
    expect(m.splat, s);
    expect(SplatSpec.fromJson({'near': 999, 'up': 'sideways'}).near, SplatSpec.ranges['near']!.$2);
    expect(SplatSpec.fromJson({'up': 'sideways'}).up, SplatUp.yDown);
    final flat = <String, double>{};
    const ShowMacros().copyWith(splat: s).flatInto(flat);
    expect(flat['splat.ok'], 1);
  });
}
