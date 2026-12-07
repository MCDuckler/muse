#!/bin/bash
# Installs WetOwl Desk (v2) for this user on Linux, beside the WetOwl app (v1), which it
# leaves alone: the binary in ~/.local/opt/wetowl-desk, the launcher io.wetowl.desk, the
# icon io.wetowl.desk. Run again to update; a running Desk keeps its old binary until
# it is restarted. Logs: ~/.local/state/wetowl-desk.log.
#
#   install-local.sh            the Desk
#   install-local.sh --stage    and its stage: the WetOwl app built from this checkout
#                               (app/), in ~/.local/opt/wetowl-desk/stage — the window the
#                               Desk opens for the show (desk_show_source.dart). Without
#                               it the Desk opens the installed WetOwl app, whose stage
#                               draws the Desk's show once its build has that file.
set -euo pipefail
desk=$(cd "$(dirname "$0")/.." && pwd)
cd "$desk"
cargo build --release -p wetowl-desk -p wetowl-stage

dest="$HOME/.local/opt/wetowl-desk"
mkdir -p "$dest" "$HOME/.local/state" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
# a new file renamed into place: replacing a running binary in place fails (text busy)
install -m 755 target/release/wetowl-desk "$dest/wetowl-desk.new"
mv -f "$dest/wetowl-desk.new" "$dest/wetowl-desk"
# the Rust stage (the Desk directing; chosen on the Show page)
install -m 755 target/release/wetowl-stage "$dest/wetowl-stage.new"
mv -f "$dest/wetowl-stage.new" "$dest/wetowl-stage"
# the dancers the Rust stage draws (their scans, skeletons, moves)
mkdir -p "$dest/dance"
rsync -a --delete --include='*/' --include='dancer.json' --include='dancer.bin' --include='moves.bin' --include='skin.webp' --include='*.md' --exclude='*' \
  ../app/assets/show/dance/ "$dest/dance/"
printf '%s %s\n' "$(git rev-parse --short HEAD)" "$(date -u +%Y%m%d%H%M)" > "$dest/build.txt"
if [ "${1:-}" = "--stage" ]; then
  (cd ../app && flutter build linux --release --dart-define=MUSE_SERVER="${MUSE_SERVER:-https://89-58-49-140.nip.io}" \
    --dart-define=MUSE_BUILD="desk-stage-$(date -u +%Y%m%d%H%M)")
  mkdir -p "$dest/stage"
  rsync -a --delete ../app/build/linux/x64/release/bundle/ "$dest/stage/"
fi
install -m 644 deploy/icon-256.png "$HOME/.local/share/icons/hicolor/256x256/apps/io.wetowl.desk.png"

cat > "$HOME/.local/share/applications/io.wetowl.desk.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=WetOwl Desk
GenericName=DJ booth
Comment=The WetOwl booth, native (v2 preview)
Exec=sh -c "exec $dest/wetowl-desk >> $HOME/.local/state/wetowl-desk.log 2>&1"
Icon=io.wetowl.desk
Terminal=false
Categories=AudioVideo;Audio;Music;
Keywords=dj;booth;mix;wetowl;music;listen;player;
StartupNotify=true
StartupWMClass=wetowl-desk
Actions=listen;

[Desktop Action listen]
Name=Listen
Exec=sh -c "exec $dest/wetowl-desk --page listen >> $HOME/.local/state/wetowl-desk.log 2>&1"
DESKTOP

update-desktop-database -q "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "WetOwl Desk $(cat "$dest/build.txt") installed in $dest"
