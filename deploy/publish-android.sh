#!/usr/bin/env bash
# Publishes the native Android app (android/, this branch) to the box, where the app
# finds it and updates itself: deploy/publish-android.sh [notes]
#
# Builds the release APK, puts it in the box's downloads as wetowl-android.apk, and writes
# wetowl-android.json beside it: the version the app compares with its own, and the size
# it checks the download against. The two Caddy routes that serve them are in
# deploy/Caddyfile on this branch; the first publish also copies that file to the box and
# reloads Caddy (a reload, not a restart: nothing being served is dropped).
#
# Needs JAVA_HOME (JDK 21) and android/local.properties with sdk.dir, as for any build.
set -euo pipefail
cd "$(dirname "$0")/.."

HOST=${MUSE_HOST:-wetowl}            # `ssh wetowl`, from ~/.ssh/config
DL=/opt/muse/deploy/downloads
SERVER_URL=${MUSE_SERVER_URL:-https://89-58-49-140.nip.io}
NOTES=${1:-}

echo "== build"
stamp=$(date -u +%Y%m%d%H%M)
(cd android && WO_BUILD_STAMP="$stamp" ./gradlew${GRADLEW_SUFFIX:-} assembleRelease -q)
apk=android/app/build/outputs/apk/release/app-release.apk
# What the build calls itself, read back out of the APK rather than guessed.
aapt2=$(ls "${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"/build-tools/*/aapt2* 2>/dev/null | tail -1)
badging=$("$aapt2" dump badging "$apk" 2>/dev/null | head -1)
code=$(printf '%s' "$badging" | sed -n "s/.*versionCode='\([0-9]*\)'.*/\1/p")
name=$(printf '%s' "$badging" | sed -n "s/.*versionName='\([^']*\)'.*/\1/p")
[ -n "$code" ] || { echo "could not read the version from $apk (set ANDROID_HOME)" >&2; exit 1; }
bytes=$(stat -c%s "$apk" 2>/dev/null || stat -f%z "$apk")

echo "== routes"
if ! ssh "$HOST" "grep -q wetowl-android.json /opt/muse/deploy/Caddyfile"; then
  scp -q deploy/Caddyfile "$HOST":/opt/muse/deploy/Caddyfile
  ssh "$HOST" "cd /opt/muse/deploy && docker compose exec -T caddy caddy validate --config /etc/caddy/Caddyfile \
    && docker compose exec -T caddy caddy reload --config /etc/caddy/Caddyfile"
fi

echo "== upload"
scp -q "$apk" "$HOST":$DL/wetowl-android.apk.part
ssh "$HOST" "mv $DL/wetowl-android.apk.part $DL/wetowl-android.apk"
printf '{"version_code":%s,"version_name":"%s","url":"/wetowl-android.apk","bytes":%s,"notes":%s,"built":"%s"}\n' \
  "$code" "$name" "$bytes" "$( [ -n "$NOTES" ] && printf '"%s"' "$NOTES" || echo null )" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  | ssh "$HOST" "cat > $DL/wetowl-android.json"

echo "== check"
curl -fsS "$SERVER_URL/wetowl-android.json"
echo "   $SERVER_URL/wetowl-android.apk  ($name, $((bytes / 1024)) KB)"
