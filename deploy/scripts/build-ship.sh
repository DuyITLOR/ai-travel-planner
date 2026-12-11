#!/usr/bin/env bash
# Build the travel images for linux/amd64 on this machine and load them on the VPS, so the shared VPS
# never runs cargo or next build (it is shared with another project's production stack).
#
#   deploy/scripts/build-ship.sh <web-env-file> [api|web|all]
#
# <web-env-file> holds the public NEXT_PUBLIC_* values (e.g. apps/web/.env.local). Its NEXT_PUBLIC_API_URL
# and NEXT_PUBLIC_SITE_URL are overridden by API_URL / SITE_URL, which must be set (with VPS) in the environment.
set -euo pipefail

ENV_FILE="${1:?usage: $0 <web-env-file> [api|web|all]}"
COMPONENT="${2:-all}"
VPS="${VPS:?set VPS=<user>@<host>}"
API_URL="${API_URL:?set API_URL, e.g. https://ai-travel-api.<a-b-c-d>.sslip.io}"
SITE_URL="${SITE_URL:?set SITE_URL, e.g. https://ai-travel-planner.<a-b-c-d>.sslip.io}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SHA="$(git -C "$ROOT" rev-parse --short HEAD)"

[[ -f "$ENV_FILE" ]] || { echo "no such file: $ENV_FILE" >&2; exit 1; }
case "$COMPONENT" in all) parts=(api web) ;; api | web) parts=("$COMPONENT") ;; *) echo "api|web|all" >&2; exit 1 ;; esac

cd "$ROOT"
for p in "${parts[@]}"; do
  echo "[build-ship] building travel-$p:$SHA (linux/amd64)"
  if [[ "$p" == web ]]; then
    (
      set -a
      # shellcheck disable=SC1090
      . "$ENV_FILE"
      set +a
      export NEXT_PUBLIC_API_URL="$API_URL" NEXT_PUBLIC_SITE_URL="$SITE_URL"
      : "${NEXT_PUBLIC_SUPABASE_URL:?missing in $ENV_FILE}" "${NEXT_PUBLIC_SUPABASE_ANON_KEY:?missing in $ENV_FILE}"
      docker build --platform linux/amd64 -f deploy/docker/web.Dockerfile \
        -t travel-web:local -t "travel-web:$SHA" \
        --build-arg NEXT_PUBLIC_API_URL --build-arg NEXT_PUBLIC_SUPABASE_URL \
        --build-arg NEXT_PUBLIC_SUPABASE_ANON_KEY --build-arg NEXT_PUBLIC_SITE_URL \
        --build-arg NEXT_PUBLIC_MAP_STYLE_URL .
    )
  else
    docker build --platform linux/amd64 -f deploy/docker/api.Dockerfile \
      -t travel-api:local -t "travel-api:$SHA" --build-arg CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" .
  fi
  echo "[build-ship] shipping travel-$p:$SHA to $VPS"
  docker save "travel-$p:local" "travel-$p:$SHA" | gzip | ssh -o BatchMode=yes "$VPS" 'gunzip | sudo docker load'
done
echo "[build-ship] done. On the VPS: cd ~/travel/deploy && sudo docker compose up -d --no-build && sudo scripts/health-check.sh"
