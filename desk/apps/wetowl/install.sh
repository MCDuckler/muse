#!/bin/bash
# Installs a release build of WetOwl (GPUI) for this user: the binary in
# ~/.local/opt/wetowl-app (copied: a running one keeps its file), the launcher
# io.wetowl.WetOwl.desktop. Beside the egui Desk and the Flutter app, which keep theirs.
#   install.sh [PATH-TO-BINARY]   (default: target/release/wetowl, or $CARGO_TARGET_DIR's)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# (unpacked from the release's tarball: the binary beside this script)
if [ -z "${1:-}" ] && [ -x "$here/wetowl" ]; then set -- "$here/wetowl"; fi
bin=${1:-${CARGO_TARGET_DIR:-$here/target}/release/wetowl}
[ -x "$bin" ] || { echo "no binary at $bin (cargo build --release first)"; exit 1; }
dest=$HOME/.local/opt/wetowl-app
mkdir -p "$dest" "$HOME/.local/share/applications" "$HOME/.local/state"
cp "$bin" "$dest/wetowl.new" && mv "$dest/wetowl.new" "$dest/wetowl"
# the launcher runs it through run.sh, which keeps its output in ~/.local/state
printf '#!/bin/sh\nexec "%s/wetowl" "$@" >> "%s/.local/state/wetowl-app.log" 2>&1\n' "$dest" "$HOME" > "$dest/run.sh"
chmod +x "$dest/run.sh"
# the icon, at every size a dock or a menu asks for
for n in 16 24 32 48 64 128 256 512; do
  d="$HOME/.local/share/icons/hicolor/${n}x${n}/apps"; mkdir -p "$d"
  install -m 644 "$here/data/icons/$n.png" "$d/io.wetowl.WetOwl.png"
done
gtk-update-icon-cache -q -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
sed "s|@BIN@|$dest/run.sh|" "$here/data/io.wetowl.WetOwl.desktop" > "$HOME/.local/share/applications/io.wetowl.WetOwl.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "installed $dest/wetowl ($(du -h "$dest/wetowl" | cut -f1)), launcher WetOwl Music"
