// The splat room's own part of its scene's page (state/show/show_splat.dart's
// SplatSpec, kept in the pool): which scan, how it stands round the dancers, and how
// the beat changes it — what sets it off, which splats it reaches by their distance
// from the camera, what it does to their colours and their places. SHOW IT puts the
// room on the stage, held.
part of 'show_room.dart';

class _SplatTab extends StatefulWidget {
  const _SplatTab({required this.show});
  final ShowEngine show;

  @override
  State<_SplatTab> createState() => _SplatTabState();
}

class _SplatTabState extends State<_SplatTab> {
  ShowEngine get show => widget.show;
  Timer? _poll;

  @override
  void initState() {
    super.initState();
    // The scan is read on the stage's own thread: what it has got to, now and then.
    _poll = Timer.periodic(const Duration(milliseconds: 700), (_) {
      if (mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    _poll?.cancel();
    super.dispose();
  }

  void _put(SplatSpec Function(SplatSpec) f) => show.setPool(show.pool.copyWith(splat: f(show.pool.splat)));

  Future<void> _pick() async {
    final file = await FilePicker.pickFile(type: FileType.custom, allowedExtensions: ['ply'], dialogTitle: 'A Gaussian splat (.ply)');
    final path = file?.path;
    if (path == null || !mounted) return;
    _put((s) => s.copyWith(path: path));
    SplatStage.want(path);
  }

  String _status(SplatSpec spec) {
    if (!SplatStage.drawable) return 'This stage cannot draw a room: the native stage (Linux, Windows) draws it; here the dancers dance on black.';
    if (!spec.on) return 'No scan yet: pick a .ply (a 3D Gaussian splat as trained, uncompressed).';
    final (state, facts) = SplatStage.facts();
    return switch (state) {
      1 => 'Reading the scan…',
      2 when facts != null =>
        '${_thousands(facts.count)} splats · colour by angle to degree ${facts.degree}${facts.mip ? ' · antialiased (mip)' : ''}',
      -1 => 'The stage could not read it (the log says why): an uncompressed binary .ply is wanted.',
      _ => 'Shown on the stage the first time the room is on.',
    };
  }

  static String _thousands(int n) => n.toString().replaceAllMapped(RegExp(r'(\d)(?=(\d{3})+$)'), (m) => '${m[1]},');

  Widget _row(String word, String hint, Widget child) => Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [_Head(word, hint: hint), child]),
      );

  Widget _chip(String label, bool lit, VoidCallback onTap, {String? tip}) => Padding(
        padding: const EdgeInsets.only(right: 4, bottom: 4),
        child: Tooltip(
          message: tip ?? label,
          waitDuration: const Duration(milliseconds: 500),
          child: InkWell(
            onTap: () {
              feel(Feel.pick);
              onTap();
            },
            borderRadius: BorderRadius.circular(6),
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 120),
              padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
              decoration: BoxDecoration(
                color: lit ? Console.a.withValues(alpha: 0.18) : Console.raised,
                borderRadius: BorderRadius.circular(6),
                border: Border.all(color: lit ? Console.a : Console.line, width: lit ? 1.5 : 1),
              ),
              child: Text(label, style: Console.label(9.5, color: lit ? Console.a : Console.ink)),
            ),
          ),
        ),
      );

  Widget _knob(String key, String label, String tip, double v, double rest, SplatSpec Function(double) set, {String unit = '', bool bipolar = false}) {
    final r = SplatSpec.ranges[key]!;
    return Padding(
      padding: const EdgeInsets.only(right: 14),
      child: Knob(
        value: v.clamp(r.$1, r.$2),
        min: r.$1,
        max: r.$2,
        rest: rest,
        bipolar: bipolar,
        size: 34,
        label: label,
        tooltip: '$tip: ${v.toStringAsFixed(2)}$unit (double-click: ${rest.toStringAsFixed(rest == rest.roundToDouble() ? 0 : 2)}$unit)',
        onChanged: (x) => _put((_) => set(x)),
      ),
    );
  }

  static String _sourceTip(SplatSource s) => switch (s) {
        SplatSource.kick => 'The kick drum',
        SplatSource.snare => 'The snare (and claps)',
        SplatSource.bass => 'The low end, as loud as it is',
        SplatSource.beat => 'Every beat of the grid, exactly on it',
        SplatSource.energy => 'How much is going on: a slow swell, no hits',
      };

  static String _reachTip(SplatReach r) => switch (r) {
        SplatReach.near => 'The splats near the camera, fading out by FAR',
        SplatReach.far => 'The splats far from the camera, fading in from NEAR',
        SplatReach.ring => 'A ring running out from the camera on each hit, from NEAR at RING SPEED',
        SplatReach.all => 'Every splat alike',
      };

  static String _colourTip(SplatColour c) => switch (c) {
        SplatColour.none => 'The scan\'s colours as they are',
        SplatColour.glow => 'Brighter on the hit',
        SplatColour.hue => 'Turned round the colour circle, their light kept',
        SplatColour.tint => 'Pulled toward the record\'s accent colour, by their own light',
      };

  static String _moveTip(SplatMove m) => switch (m) {
        SplatMove.none => 'Every splat stays where it is',
        SplatMove.push => 'Pushed away from the camera',
        SplatMove.scatter => 'Shaken apart, each its own way',
        SplatMove.swell => 'Each splat bigger: the room goes soft',
        SplatMove.lift => 'Lifted off the floor',
      };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: show,
        builder: (context, _) {
          final spec = show.pool.splat;
          final on = show.state.scene == 'splat-room';
          return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Row(children: [
              Expanded(
                child: Text(
                    'A scanned room (a Gaussian splat) round the dancers, seen by their camera. The beat changes the scan\'s own colours and places, by how far each splat is from the camera.',
                    style: TextStyle(fontSize: 11, color: Console.quiet)),
              ),
              IntrinsicWidth(
                child: Pad(
                  icon: Icons.play_arrow,
                  label: on ? 'ON THE STAGE' : 'SHOW IT',
                  height: 26,
                  lit: on,
                  colour: Console.a,
                  tooltip: 'The room on the stage now, held until you let go (HOLD)',
                  onTap: spec.on ? () => show.play(const Combo(ground: 'black', scene: 'splat-room', style: 'plain')) : null,
                ),
              ),
            ]),
            const SizedBox(height: 8),
            _row(
              'SCAN',
              'a .ply on this computer, read by the stage',
              Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Row(children: [
                  Expanded(
                    child: Text(spec.on ? spec.path : '—',
                        style: TextStyle(fontSize: 12, color: Console.ink), maxLines: 1, overflow: TextOverflow.ellipsis),
                  ),
                  _Word(label: 'PICK…', lit: false, tooltip: 'Choose the .ply', onTap: _pick),
                  if (spec.on) _Word(label: 'NONE', lit: false, tooltip: 'No room', onTap: () => _put((s) => s.copyWith(path: ''))),
                ]),
                const SizedBox(height: 4),
                Text(_status(spec), style: TextStyle(fontSize: 10.5, color: Console.faint)),
              ]),
            ),
            _row(
              'UP',
              'which way the scan stands (most trainers: y down)',
              Wrap(children: [
                for (final u in SplatUp.values)
                  _chip(
                      switch (u) {
                        SplatUp.yDown => 'Y DOWN',
                        SplatUp.yUp => 'Y UP',
                        SplatUp.zUp => 'Z UP',
                        SplatUp.zDown => 'Z DOWN',
                      },
                      spec.up == u,
                      () => _put((s) => s.copyWith(up: u))),
              ]),
            ),
            _row(
              'FIT',
              'the room round the dancers: its size, its turn, where they stand, the floor',
              _Line(children: [
                _knob('scale', 'SIZE', 'The room\'s size, × the fit (which makes it 2.6 m high)', spec.scale, 1, (x) => spec.copyWith(scale: x), unit: '×'),
                _knob('turn', 'TURN', 'The room turned round the dancers', spec.turn, 0, (x) => spec.copyWith(turn: x), unit: '°', bipolar: true),
                _knob('x', 'X', 'Where the dancers stand, across the room', spec.x, 0, (x) => spec.copyWith(x: x), unit: ' m', bipolar: true),
                _knob('y', 'Y', 'Where the dancers stand, along the room', spec.y, 0, (x) => spec.copyWith(y: x), unit: ' m', bipolar: true),
                _knob('lift', 'FLOOR', 'The floor raised or lowered under them', spec.lift, 0, (x) => spec.copyWith(lift: x), unit: ' m', bipolar: true),
                _knob('cut', 'HAZE', 'The faintest splat drawn: higher clears the haze', spec.cut, 0.03, (x) => spec.copyWith(cut: x)),
                _Word(
                    label: 'DANCERS',
                    lit: spec.dancers,
                    tooltip: 'The dancers in the room, or the room alone (the camera dances on either way)',
                    onTap: () => _put((s) => s.copyWith(dancers: !s.dancers))),
                _Word(
                    label: 'SHINE',
                    lit: spec.shine,
                    tooltip: 'The scan\'s colours changing with the angle (off: flat, and quicker)',
                    onTap: () => _put((s) => s.copyWith(shine: !s.shine))),
              ]),
            ),
            _row(
              'BEAT',
              'what sets it off',
              Wrap(children: [
                for (final x in SplatSource.values) _chip(x.name.toUpperCase(), spec.source == x, () => _put((s) => s.copyWith(source: x)), tip: _sourceTip(x)),
              ]),
            ),
            _row(
              'REACH',
              'which splats it touches, by their distance from the camera',
              Wrap(children: [
                for (final x in SplatReach.values) _chip(x.name.toUpperCase(), spec.reach == x, () => _put((s) => s.copyWith(reach: x)), tip: _reachTip(x)),
              ]),
            ),
            _row(
              'DISTANCE',
              'metres from the camera; the hit\'s length in beats',
              _Line(children: [
                _knob('near', 'NEAR', 'Where NEAR fades out from, FAR fades in from, and the ring starts', spec.near, 1, (x) => spec.copyWith(near: x), unit: ' m'),
                _knob('far', 'FAR', 'Where NEAR has faded out and FAR is whole', spec.far, 8, (x) => spec.copyWith(far: x), unit: ' m'),
                _knob('speed', 'RING SPEED', 'How fast the ring runs out', spec.speed, 4, (x) => spec.copyWith(speed: x), unit: ' m a beat'),
                _knob('width', 'RING WIDTH', 'How thick the ring is', spec.width, 0.8, (x) => spec.copyWith(width: x), unit: ' m'),
                _knob('decay', 'DECAY', 'How long a hit lasts', spec.decay, 0.5, (x) => spec.copyWith(decay: x), unit: ' beats'),
              ]),
            ),
            _row(
              'COLOUR',
              'what the hit does to the scan\'s colours (changed, never replaced)',
              _Line(children: [
                for (final x in SplatColour.values) _chip(x.name.toUpperCase(), spec.colour == x, () => _put((s) => s.copyWith(colour: x)), tip: _colourTip(x)),
                const SizedBox(width: 10),
                _knob('colourAmount', 'AMOUNT', 'How hard the hit changes the colours', spec.colourAmount, 0.8, (x) => spec.copyWith(colourAmount: x)),
              ]),
            ),
            _row(
              'MOVE',
              'what the hit does to the splats\' places',
              _Line(children: [
                for (final x in SplatMove.values) _chip(x.name.toUpperCase(), spec.move == x, () => _put((s) => s.copyWith(move: x)), tip: _moveTip(x)),
                const SizedBox(width: 10),
                _knob('moveAmount', 'AMOUNT', 'How hard the hit moves them', spec.moveAmount, 0.3, (x) => spec.copyWith(moveAmount: x)),
              ]),
            ),
            Align(
              alignment: Alignment.centerLeft,
              child: _Word(
                label: 'RESET THE BEAT',
                lit: false,
                tooltip: 'The beat\'s settings back as shipped (the scan and its fit kept)',
                onTap: () => _put((s) {
                  const d = SplatSpec.standard;
                  return s.copyWith(
                      source: d.source,
                      reach: d.reach,
                      near: d.near,
                      far: d.far,
                      speed: d.speed,
                      width: d.width,
                      colour: d.colour,
                      colourAmount: d.colourAmount,
                      move: d.move,
                      moveAmount: d.moveAmount,
                      decay: d.decay);
                }),
              ),
            ),
          ]);
        },
      );
}
