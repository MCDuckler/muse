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
# the Rust stage beside it (the app starts it from there), and the dancers it draws: from the
# tarball, or the desk workspace's build and the repo's assets
bindir=$(dirname "$bin")
stage=""
for s in "$bindir/wetowl-stage" "$here/../../target/release/wetowl-stage"; do
  [ -x "$s" ] && { stage=$s; break; }
done
if [ -n "$stage" ]; then
  cp "$stage" "$dest/wetowl-stage.new" && mv "$dest/wetowl-stage.new" "$dest/wetowl-stage"
else
  echo "no wetowl-stage beside it (cargo build --release -p wetowl-stage in desk/): the app falls back to the Flutter stage"
fi
dance=""
for d in "$bindir/dance" "$here/../../../app/assets/show/dance"; do
  [ -d "$d" ] && { dance=$d; break; }
done
if [ -n "$dance" ]; then
  for d in "$dance"/*/; do
    m=$(basename "$d")
    [ -f "$d/dancer.json" ] || continue
    mkdir -p "$dest/dance/$m"
    cp "$d"dancer.json "$d"dancer.bin "$d"moves.bin "$d"skin.webp "$dest/dance/$m/"
  done
fi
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
