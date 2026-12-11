#!/usr/bin/env bash
# Wait until travel-api answers /health and travel-web answers /, from inside the web container
# (the slim api image has no curl; the web image has node). Exit 1 after ~90 s.
set -euo pipefail

TRIES="${HEALTH_TRIES:-30}"
probe() {
  docker exec travel-web node -e "
    fetch('$1').then(r => process.exit(r.ok ? 0 : 1)).catch(() => process.exit(1))
  " >/dev/null 2>&1
}

for url in http://travel-api:4000/health http://localhost:3000/; do
  for ((i = 1; i <= TRIES; i++)); do
    if probe "$url"; then
      echo "[health] ok $url"
      continue 2
    fi
    sleep 3
  done
  echo "[health] FAIL $url" >&2
  docker compose -p travel ps -a >&2 || true
  docker logs --tail 80 travel-api >&2 || true
  docker logs --tail 80 travel-web >&2 || true
  exit 1
done

docker exec travel-web node -e "
  fetch('http://travel-api:4000/health').then(r => r.text()).then(t => console.log('[health] api', t))
" || true
