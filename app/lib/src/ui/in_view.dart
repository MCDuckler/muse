import 'package:flutter/widgets.dart';

/// Whether the app is on the screen at all.
///
/// For a screen's own refresh timer: hidden behind the home screen or another app, a
/// poll is a request and a radio wake-up that nobody will see the answer to. Inactive
/// still counts — a pulled-down notification shade, or a desk window without focus,
/// is an app somebody can still see.
bool appInView() {
  final s = WidgetsBinding.instance.lifecycleState;
  return s == null || s == AppLifecycleState.resumed || s == AppLifecycleState.inactive;
}

/// And whether this screen is: the app is in view and nothing opaque has been pushed
/// over it (a covered route has its tickers off, which is how Flutter says so).
bool screenInView(BuildContext context) =>
    appInView() && context.mounted && TickerMode.valuesOf(context).enabled;
