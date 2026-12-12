import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Whether the phone is in Battery Saver.
///
/// Android only (see PowerSaving.kt); false everywhere else, and false until the
/// platform has answered. Read through [PowerSavingScope] so that a change redraws
/// whatever asked — see `stillness` in ui/motion.dart.
class PowerSaving {
  PowerSaving._();

  static final ValueNotifier<bool> on = ValueNotifier(false);
  static bool _started = false;

  static void start() {
    if (_started || kIsWeb || defaultTargetPlatform != TargetPlatform.android) return;
    _started = true;
    const EventChannel('muse/power').receiveBroadcastStream().listen(
      (v) => on.value = v == true,
      // No answer is not Battery Saver: the app moves as it always has.
      onError: (Object _) {},
    );
  }
}

/// Puts [PowerSaving.on] where `stillness` can depend on it, so turning Battery Saver
/// on or off reaches every widget that asked without anything rebuilding by hand.
class PowerSavingScope extends InheritedNotifier<ValueNotifier<bool>> {
  PowerSavingScope({super.key, required super.child})
      : super(notifier: PowerSaving.on);

  static bool of(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<PowerSavingScope>()
          ?.notifier
          ?.value ??
      false;
}
