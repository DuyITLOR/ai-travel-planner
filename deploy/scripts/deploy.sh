#!/usr/bin/env bash
# Build and (re)start the "travel" compose project on the shared VPS. CD (.github/workflows/cd.yml) runs it.
# Run from anywhere: deploy/scripts/deploy.sh [api|web|all]   (default all)
# Touches only containers travel-api / travel-web; never another project's on the same host.
set -euo pipefail

DEPLOY_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DEPLOY_DIR"
COMPONENT="${1:-all}"
KEEP="${IMAGE_KEEP:-2}"

log() { printf '[deploy] %s\n' "$*"; }
fail() { printf '[deploy] FAIL: %s\n' "$*" >&2; exit 1; }

[[ -f .env ]] || fail "missing $DEPLOY_DIR/.env (copy .env.example, fill it, chmod 600)"
if [[ "$(stat -c %a .env 2>/dev/null || stat -f %Lp .env)" != "600" ]]; then
  log "warning: .env is not mode 600 (chmod 600 $DEPLOY_DIR/.env)"
fi

set -a
# shellcheck disable=SC1091
. ./.env
set +a

required=(EDGE_NETWORK WEB_ORIGIN DATABASE_URL SUPABASE_URL
  NEXT_PUBLIC_API_URL NEXT_PUBLIC_SUPABASE_URL NEXT_PUBLIC_SUPABASE_ANON_KEY NEXT_PUBLIC_SITE_URL)
missing=()
for key in "${required[@]}"; do [[ -n "${!key:-}" ]] || missing+=("$key"); done
((${#missing[@]} == 0)) || fail "empty in .env: ${missing[*]}"
for key in LLM_GATEWAY_BASE_URL LLM_GATEWAY_API_KEY LLM_GATEWAY_MODEL; do
  [[ -n "${!key:-}" ]] || log "warning: $key is empty, /agent/* will answer 503"
done

docker network inspect "$EDGE_NETWORK" >/dev/null 2>&1 \
  || fail "network $EDGE_NETWORK not found (docker network ls; it must be the Caddy network)"

case "$COMPONENT" in
  all) services=(travel-api travel-web) ;;
  api | web) services=("travel-$COMPONENT") ;;
  *) fail "usage: $0 [api|web|all]" ;;
esac

SHA="$(git -C "$DEPLOY_DIR" rev-parse --short HEAD 2>/dev/null || echo manual)"
export GIT_SHA="$SHA" # GET /health reports it as "commit"
log "building ${services[*]} at $SHA"
docker compose build "${services[@]}"
for s in "${services[@]}"; do docker tag "$s:local" "$s:$SHA"; done

log "starting ${services[*]}"
docker compose up -d --no-deps "${services[@]}"

"$DEPLOY_DIR/scripts/health-check.sh"

# Keep the running build and the one before it, to roll back with
#   docker tag travel-<api|web>:<old sha> travel-<api|web>:local && docker compose up -d --no-deps travel-<api|web>
for s in "${services[@]}"; do
  docker images "$s" --format '{{.Tag}} {{.CreatedAt}}' \
    | grep -v '^local ' | sort -k2 -r | awk -v keep="$KEEP" 'NR > keep {print $1}' \
    | while read -r tag; do docker rmi "$s:$tag" >/dev/null 2>&1 || true; done
done
docker image prune -f >/dev/null 2>&1 || true

log "done: travel-api / travel-web at $SHA"
