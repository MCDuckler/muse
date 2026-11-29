#!/usr/bin/env bash
# Once, from a computer that can `ssh wetowl`: lets GitHub's Android build (the Android
# workflow, .github/workflows/android.yml) publish to the box, and only that.
#
#   bash deploy/setup-android-ci.sh
#
# - puts deploy/android-receive.sh on the box as /usr/local/bin/wetowl-android-receive;
# - adds the workflow's public key (deploy/android-ci.pub) to root's authorized_keys with
#   restrict,command= that script, so the key can hand over a build and nothing else: no
#   shell, no forwarding, no other command;
# - adds the two Caddy routes the app updates from to the box's Caddyfile, if it does not
#   serve them yet, leaving everything else in that file as it is.
# Running it again changes nothing that is already in place.
set -euo pipefail
cd "$(dirname "$0")/.."
HOST=${MUSE_HOST:-wetowl}

echo "== the receiving end"
scp -q deploy/android-receive.sh "$HOST":/usr/local/bin/wetowl-android-receive
ssh "$HOST" "chmod 755 /usr/local/bin/wetowl-android-receive"

echo "== the key"
pub=$(cat deploy/android-ci.pub)
line="restrict,command=\"/usr/local/bin/wetowl-android-receive\" $pub"
key=$(printf '%s' "$pub" | awk '{print $2}')
ssh "$HOST" "mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && \
  (grep -qF '$key' ~/.ssh/authorized_keys || echo '$line' >> ~/.ssh/authorized_keys)"

echo "== routes"
# Only the two handlers are added, into the box's own Caddyfile (which has sites of its own
# that this repo does not), after the Flutter builds, where deploy/Caddyfile has them. Written in place
# rather than moved over, since Caddy's container mounts that one file; validated before the
# reload, and put back as it was if Caddy does not accept it.
if ssh "$HOST" "grep -q wetowl-android.json /opt/muse/deploy/Caddyfile"; then
  echo "   already there"
else
  work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
  ssh "$HOST" "cat /opt/muse/deploy/Caddyfile" > "$work/box"
  tr -d '\r' < deploy/Caddyfile \
    | awk '/# The native Android app/{p=1} p{print} p&&/^\t}$/{n++} n==2{exit}' > "$work/block"
  [ "$(grep -c "^$(printf '\t')handle /wetowl-android" "$work/block")" = 2 ] \
    || { echo "   could not find the handlers in deploy/Caddyfile" >&2; exit 1; }
  awk -v blockfile="$work/block" '
    !done && /^\t# Mail Coach/ { while ((getline l < blockfile) > 0) print l; print ""; done = 1 }
    { print }
    END { if (!done) exit 3 }' "$work/box" > "$work/new" \
    || { echo "   the box's Caddyfile has no Mail Coach section to put them before; add them by hand" >&2; exit 1; }
  diff -u "$work/box" "$work/new" | sed 's/^/   /' || true
  scp -q "$work/new" "$HOST":/opt/muse/deploy/Caddyfile.android-new
  ssh "$HOST" "cd /opt/muse/deploy && cp Caddyfile Caddyfile.before-android \
    && cat Caddyfile.android-new > Caddyfile && rm Caddyfile.android-new \
    && if docker compose exec -T caddy caddy validate --config /etc/caddy/Caddyfile > /dev/null; then
         docker compose exec -T caddy caddy reload --config /etc/caddy/Caddyfile
       else
         cat Caddyfile.before-android > Caddyfile; echo 'Caddy refused it; put back as it was' >&2; exit 1
       fi"
  echo "   added, Caddy reloaded (the file as it was: /opt/muse/deploy/Caddyfile.before-android)"
fi
echo "done: the next push to android publishes by itself"
