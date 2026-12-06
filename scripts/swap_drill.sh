#!/usr/bin/env bash
# Hot-swap drill for the browsPriv server (PRD F8, ADR 015).
#
# Starts the server on index version A through a pointer file, runs the
# open-loop load generator at a fixed arrival rate, attempts a reload with a
# broken pointer (must keep A serving), swaps to version B, holds under load,
# swaps back to A (rollback), and asserts:
#   - zero failed requests across the whole load run (loadgen `errors` == 0);
#   - /api/v1/stats reports A before the swap, B between the swaps and A after
#     the rollback;
#   - the broken-pointer reload answers 500 and leaves A serving.
#
# Version B is a copy of data/indexes/v2 with only its manifest index_version
# changed, so the swap exercises a full reopen (segments, attributes, store,
# rules) without rebuilding the index.
#
# Usage: bash scripts/swap_drill.sh
#
# Environment overrides:
#   ADDR=127.0.0.1:8080  listen/connect address
#   RATE=50             arrival rate (requests per second) during the drill
#   DURATION=30         loadgen run length in seconds
#   CONCURRENCY=16      bound on in-flight requests
#   K=10                results requested per search
#   ADMIN_TOKEN=...     token for POST /admin/reload
#   SKIP_BUILD=0        set to 1 to reuse existing release binaries
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

ADDR=${ADDR:-127.0.0.1:8080}
RATE=${RATE:-50}
DURATION=${DURATION:-30}
CONCURRENCY=${CONCURRENCY:-16}
K=${K:-10}
ADMIN_TOKEN=${ADMIN_TOKEN:-drill-admin-token}
SKIP_BUILD=${SKIP_BUILD:-0}

for dir in data/indexes/v2 data/parsed/v1 data/eligibility/v1; do
  if [ ! -d "$dir" ]; then
    echo "missing $dir - build the Tier 1 fixture data first" >&2
    exit 1
  fi
done
if curl -fsS -m 1 "http://$ADDR/healthz" >/dev/null 2>&1; then
  echo "something is already serving on $ADDR" >&2
  exit 1
fi

TMP=$(mktemp -d)
SERVER_PID=
LOADGEN_PID=
cleanup() {
  if [ -n "$LOADGEN_PID" ] && kill -0 "$LOADGEN_PID" 2>/dev/null; then
    kill "$LOADGEN_PID" 2>/dev/null || true
    wait "$LOADGEN_PID" 2>/dev/null || true
  fi
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

fail() {
  echo "DRILL FAILED: $*" >&2
  exit 1
}

echo "building release binaries..."
if [ "$SKIP_BUILD" -eq 1 ]; then
  echo "SKIP_BUILD=1: reusing existing release binaries"
  for bin in target/release/browspriv-server target/release/loadgen; do
    if [ ! -x "$bin" ]; then
      echo "missing $bin - build it first or unset SKIP_BUILD" >&2
      exit 1
    fi
  done
else
  cargo build --release -p browspriv-server --bin browspriv-server
  cargo build --release -p browspriv-tools --bin loadgen
fi

# Two index versions and the serving pointer. A is the real v2; B is a copy
# with a distinct manifest version so the served label proves the swap.
echo "preparing drill index versions..."
mkdir -p "$TMP/indexes"
cp -a data/indexes/v2 "$TMP/indexes/vA"
cp -a data/indexes/v2 "$TMP/indexes/vB"
sed -i 's/^index_version=.*/index_version=v2-drill-b/' "$TMP/indexes/vB/index.manifest.txt"
printf 'vA\n' > "$TMP/indexes/CURRENT"

# Deterministic query mix: evenly spaced brief titles from the parsed store.
cat > "$TMP/sample_titles.py" <<'PY'
"""Print evenly spaced, unique brief titles from a JSONL document stream."""
import json
import sys

wanted = int(sys.argv[1])
titles = []
seen = set()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        doc = json.loads(line)
    except json.JSONDecodeError:
        continue
    title = " ".join(str(doc.get("brief_title") or "").split())
    if len(title) < 8 or title in seen:
        continue
    seen.add(title)
    titles.append(title)
if not titles:
    sys.exit("no usable titles in the document store")
step = max(1, len(titles) // wanted)
for title in [titles[i] for i in range(0, len(titles), step)][:wanted]:
    print(title)
PY
zstdcat data/parsed/v1/docs.jsonl.zst |
  python3 "$TMP/sample_titles.py" 10 > "$TMP/mix.txt"
MIX_SIZE=$(wc -l < "$TMP/mix.txt")
echo "query mix: $MIX_SIZE queries"

echo "starting server on $ADDR..."
BROWS_PRIV_RATE_LIMIT_RPS=100000 \
BROWS_PRIV_RATE_LIMIT_BURST=100000 \
BROWS_PRIV_ADMIN_TOKEN="$ADMIN_TOKEN" \
  target/release/browspriv-server \
    --pointer "$TMP/indexes/CURRENT" \
    --store data/parsed/v1 \
    --rules data/eligibility/v1 \
    --addr "$ADDR" > "$TMP/server.log" 2>&1 &
SERVER_PID=$!
READY=0
for _ in $(seq 1 600); do
  if curl -fsS -m 1 "http://$ADDR/healthz" >/dev/null 2>&1; then
    READY=1
    break
  fi
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
if [ "$READY" -ne 1 ]; then
  echo "server did not become healthy:" >&2
  cat "$TMP/server.log" >&2
  exit 1
fi

stats_version() {
  curl -fsS "http://$ADDR/api/v1/stats" |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["index_version"])'
}
reload() {
  curl -sS -o "$TMP/reload.json" -w '%{http_code}' -X POST \
    -H "Authorization: Bearer $ADMIN_TOKEN" "http://$ADDR/admin/reload"
}
reload_took_ms() {
  python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["took_ms"])' \
    "$TMP/reload.json" 2>/dev/null || echo "?"
}

echo "warming up..."
while IFS= read -r query; do
  curl -fsS -o /dev/null --get --data-urlencode "q=$query" \
    --data-urlencode "k=$K" "http://$ADDR/api/v1/search"
done < "$TMP/mix.txt"

echo "starting loadgen: ${RATE} rps for ${DURATION}s, concurrency ${CONCURRENCY}..."
target/release/loadgen \
  --addr "$ADDR" \
  --rate "$RATE" \
  --duration "$DURATION" \
  --concurrency "$CONCURRENCY" \
  --mix "$TMP/mix.txt" \
  --k "$K" > "$TMP/loadgen.json" &
LOADGEN_PID=$!

sleep 5
BEFORE=$(stats_version)
echo "  before swap:        $BEFORE"

# A broken pointer must never take the serving index down.
printf 'missing-version\n' > "$TMP/indexes/CURRENT"
FAILED_CODE=$(reload)
FAILED_VERSION=$(stats_version)
echo "  broken reload:      HTTP $FAILED_CODE, still serving $FAILED_VERSION"

printf 'vB\n' > "$TMP/indexes/CURRENT"
SWAP_CODE=$(reload)
SWAP_MS=$(reload_took_ms)
AFTER_SWAP=$(stats_version)
echo "  after swap:         $AFTER_SWAP (HTTP $SWAP_CODE, reload ${SWAP_MS} ms)"
sleep 6
HELD_SWAP=$(stats_version)
echo "  after 6s under load:$HELD_SWAP"

printf 'vA\n' > "$TMP/indexes/CURRENT"
ROLLBACK_CODE=$(reload)
ROLLBACK_MS=$(reload_took_ms)
AFTER_ROLLBACK=$(stats_version)
echo "  after rollback:     $AFTER_ROLLBACK (HTTP $ROLLBACK_CODE, reload ${ROLLBACK_MS} ms)"

wait "$LOADGEN_PID"
LOADGEN_PID=

[ "$BEFORE" = "v2" ] || fail "before swap expected v2, got $BEFORE"
[ "$FAILED_CODE" = "500" ] || fail "broken reload expected HTTP 500, got $FAILED_CODE"
[ "$FAILED_VERSION" = "v2" ] || fail "broken reload changed the serving version: $FAILED_VERSION"
[ "$SWAP_CODE" = "200" ] || fail "swap expected HTTP 200, got $SWAP_CODE"
[ "$AFTER_SWAP" = "v2-drill-b" ] || fail "after swap expected v2-drill-b, got $AFTER_SWAP"
[ "$HELD_SWAP" = "v2-drill-b" ] || fail "swap did not hold under load: $HELD_SWAP"
[ "$ROLLBACK_CODE" = "200" ] || fail "rollback expected HTTP 200, got $ROLLBACK_CODE"
[ "$AFTER_ROLLBACK" = "v2" ] || fail "after rollback expected v2, got $AFTER_ROLLBACK"

echo
echo "loadgen summary:"
python3 - "$TMP/loadgen.json" <<'PY'
import json
import sys

summary = json.load(open(sys.argv[1]))
print(json.dumps(summary, indent=2))
if summary["errors"] != 0:
    sys.exit(f"loadgen errors: {summary['errors']} of {summary['scheduled']} requests")
PY

echo
echo "DRILL PASSED: swap v2 -> v2-drill-b -> v2 under load with zero failed requests"
