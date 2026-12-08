#!/usr/bin/env bash
# Incremental registry refresh plus hot index swap with health checks and
# automatic pointer rollback.
#
# Usage (from the repository root, with the server running):
#   BROWS_PRIV_ADMIN_TOKEN=... scripts/refresh_and_swap.sh
#
# Environment:
#   STORE                  parsed store or raw JSONL to refresh (default data/parsed/v1)
#   SINCE                  update cutoff (default: the last snapshot marker in the store)
#   SNAPSHOT               snapshot date for the rebuilt store (default: today UTC)
#   POINTER                index pointer file (default data/indexes/CURRENT)
#   BASE_URL               running server (default http://localhost:8080)
#   BROWS_PRIV_ADMIN_TOKEN admin token for POST /admin/reload (required)
#   PYTHON                 interpreter (default .venv/bin/python)
#   HEALTH_RETRIES         attempts per health check (default 5)
#   HEALTH_DELAY           seconds between health attempts (default 2)
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

STORE="${STORE:-data/parsed/v1}"
SNAPSHOT="${SNAPSHOT:-$(date -u +%F)}"
POINTER="${POINTER:-data/indexes/CURRENT}"
BASE_URL="${BASE_URL:-http://localhost:8080}"
PYTHON="${PYTHON:-.venv/bin/python}"
HEALTH_RETRIES="${HEALTH_RETRIES:-5}"
HEALTH_DELAY="${HEALTH_DELAY:-2}"

if [[ -z "${BROWS_PRIV_ADMIN_TOKEN:-}" ]]; then
  echo "error: BROWS_PRIV_ADMIN_TOKEN is not set" >&2
  exit 2
fi

health() {
  local attempt
  for ((attempt = 1; attempt <= HEALTH_RETRIES; attempt++)); do
    if curl -fsS --max-time 5 "$BASE_URL/healthz" >/dev/null 2>&1; then
      return 0
    fi
    sleep "$HEALTH_DELAY"
  done
  return 1
}

reload() {
  curl -fsS --max-time 120 -X POST \
    -H "Authorization: Bearer $BROWS_PRIV_ADMIN_TOKEN" \
    "$BASE_URL/admin/reload"
}

OLD_POINTER=""
if [[ -f "$POINTER" ]]; then
  OLD_POINTER="$(cat "$POINTER")"
fi

rollback() {
  if [[ -n "$OLD_POINTER" ]]; then
    printf '%s\n' "$OLD_POINTER" >"$POINTER"
  else
    rm -f "$POINTER"
  fi
  echo "rollback: pointer restored to '${OLD_POINTER:-<none>}'" >&2
  if reload >/dev/null 2>&1; then
    echo "rollback: server reloaded the previous index" >&2
  else
    echo "rollback: admin reload failed; restart the server to pick up the pointer" >&2
  fi
}

echo "== health before =="
if ! health; then
  echo "error: $BASE_URL/healthz is not healthy; aborting" >&2
  exit 1
fi

echo "== refresh =="
REFRESH_ARGS=(--store "$STORE" --snapshot "$SNAPSHOT" --pointer "$POINTER")
if [[ -n "${SINCE:-}" ]]; then
  REFRESH_ARGS+=(--since "$SINCE")
fi
"$PYTHON" scripts/refresh_registry.py "${REFRESH_ARGS[@]}"

echo "== swap =="
if ! RELOAD_RESPONSE="$(reload)"; then
  echo "error: POST /admin/reload failed; rolling back" >&2
  rollback
  exit 1
fi
printf '%s\n' "$RELOAD_RESPONSE"

NEW_VERSION="$(cat "$POINTER")"
if ! printf '%s' "$RELOAD_RESPONSE" \
  | grep -Eq "\"index_version\"[[:space:]]*:[[:space:]]*\"$NEW_VERSION\""; then
  echo "error: reload did not report $NEW_VERSION; rolling back" >&2
  rollback
  exit 1
fi

echo "== health after =="
if ! health; then
  echo "error: health check failed after the swap" >&2
  rollback
  exit 1
fi

echo "swap ok: $NEW_VERSION is serving on $BASE_URL"
