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
# - adds the two Caddy routes the app updates from, if the box does not serve them yet. The
#   box's Caddyfile is replaced only when it is master's, unchanged; otherwise this stops and
#   shows the difference rather than overwrite something made on the box.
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
if ssh "$HOST" "grep -q wetowl-android.json /opt/muse/deploy/Caddyfile"; then
  echo "   already there"
else
  git fetch -q origin master
  if ssh "$HOST" "cat /opt/muse/deploy/Caddyfile" | diff -u - <(git show origin/master:deploy/Caddyfile) > /dev/null; then
    scp -q deploy/Caddyfile "$HOST":/opt/muse/deploy/Caddyfile
    ssh "$HOST" "cd /opt/muse/deploy && docker compose exec -T caddy caddy validate --config /etc/caddy/Caddyfile \
      && docker compose exec -T caddy caddy reload --config /etc/caddy/Caddyfile"
    echo "   added, Caddy reloaded"
  else
    echo "   the box's Caddyfile is not master's; add the two wetowl-android handlers from deploy/Caddyfile by hand:" >&2
    ssh "$HOST" "cat /opt/muse/deploy/Caddyfile" | diff -u - <(git show origin/master:deploy/Caddyfile) >&2 || true
    exit 1
  fi
fi
echo "done: the next push to android publishes by itself"
