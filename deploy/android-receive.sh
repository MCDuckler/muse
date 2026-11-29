#!/bin/sh
# On the box, as /usr/local/bin/wetowl-android-receive: the one thing GitHub's Android build
# may do here. Its key is in root's authorized_keys with restrict,command= pointing at this
# file (deploy/setup-android-ci.sh puts both there), so whatever it asks to run, this runs
# instead: it reads a tar on stdin holding wetowl-android.apk and wetowl-android.json, checks
# them, and puts them in the downloads Caddy serves, the build first and what it is after, so
# a phone never reads of a build that is not there yet.
set -eu
DL=/opt/muse/deploy/downloads
MAX=200000000

tmp=$(mktemp -d "$DL/.android-incoming.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Only the two names: tar leaves anything else in the stream where it is.
head -c "$MAX" | tar -x -C "$tmp" --no-same-owner --no-same-permissions \
  wetowl-android.apk wetowl-android.json

apk=$tmp/wetowl-android.apk
json=$tmp/wetowl-android.json
[ "$(head -c 2 "$apk")" = PK ] || { echo "not an APK" >&2; exit 1; }
[ "$(head -c 1 "$json")" = "{" ] || { echo "not a manifest" >&2; exit 1; }
bytes=$(stat -c%s "$apk")
grep -q "\"bytes\":$bytes[,}]" "$json" || { echo "the manifest's size is not the build's ($bytes)" >&2; exit 1; }

chmod 644 "$apk" "$json"
mv -f "$apk" "$DL/wetowl-android.apk"
mv -f "$json" "$DL/wetowl-android.json"
echo "published $(cat "$DL/wetowl-android.json")"
