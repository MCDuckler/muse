import 'dart:io';

/// An iPhone's mobile data, by the names of the interfaces that have an address: en0 is
/// its Wi-Fi, pdp_ip its data. Wi-Fi wins when both are up, as it does for the phone's
/// own traffic. iOS has no public "is this metered" to ask.
Future<bool> onCellular() async {
  final up = await NetworkInterface.list();
  bool has(bool Function(String) named) => up.any((i) =>
      named(i.name) && i.addresses.any((a) => !a.isLoopback && !a.isLinkLocal));
  if (has((n) => n == 'en0' || n.startsWith('wlan') || n.startsWith('eth'))) return false;
  return has((n) =>
      n.startsWith('pdp_ip') || n.startsWith('rmnet') || n.startsWith('ccmni'));
}
