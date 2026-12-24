#!/usr/bin/env bash
# Switch travel-api and travel-web to a build deploy.sh kept (IMAGE_KEEP=2), without building anything.
#   deploy/scripts/rollback.sh          -> the newest kept build that is not the running one (the release before)
#   deploy/scripts/rollback.sh <sha>    -> that build (also the way forward again, e.g. back to the pa5 build)
# Touches only containers travel-api / travel-web. Prints the time it took and what /health reports after.
set -euo pipefail

DEPLOY_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DEPLOY_DIR"

log() { printf '[rollback] %s\n' "$*"; }
fail() { printf '[rollback] FAIL: %s\n' "$*" >&2; exit 1; }

[[ -f .env ]] || fail "missing $DEPLOY_DIR/.env"

running="$(docker inspect travel-api --format '{{range .Config.Env}}{{println .}}{{end}}' 2>/dev/null \
  | sed -n 's/^RENDER_GIT_COMMIT=//p')"
log "running: ${running:-unknown}"
log "kept builds:"
docker images travel-api --format '  {{.Tag}} {{.CreatedAt}}' | grep -v '^  local '

target="${1:-}"
if [[ -z "$target" ]]; then
  target="$(docker images travel-api --format '{{.Tag}} {{.CreatedAt}}' \
    | grep -v '^local ' | sort -k2 -r | awk '{print $1}' | grep -vx "${running:-}" | head -n 1 || true)"
  [[ -n "$target" ]] || fail "no kept build other than the running one"
fi
[[ "$target" != "$running" ]] || fail "$target is already running"
for s in travel-api travel-web; do
  docker image inspect "$s:$target" >/dev/null 2>&1 || fail "image $s:$target is not on this host"
done

start=$(date +%s)
log "switching to $target"
for s in travel-api travel-web; do docker tag "$s:$target" "$s:local"; done
GIT_SHA="$target" docker compose up -d --no-deps --no-build travel-api travel-web
"$DEPLOY_DIR/scripts/health-check.sh"

reported="$(docker exec travel-web node -e "
  fetch('http://travel-api:4000/health').then(r => r.json()).then(j => console.log(j.commit))
" 2>/dev/null || true)"
[[ "$reported" == "$target" ]] || fail "/health reports '$reported', expected '$target'"
log "done in $(($(date +%s) - start)) s: $running -> $target (/health commit $reported)"
