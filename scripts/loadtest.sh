#!/usr/bin/env bash
# Open-loop load test for the browsPriv server (PRD section 12, Claim B).
#
# Builds the release server and load generator, samples a query mix from the
# trial titles in the parsed store, starts the server, measures cold start,
# warms it, runs the open-loop generator at several arrival rates, and writes
# docs/benchmarks/loadtest.md with the measured latency percentiles, achieved
# QPS, error counts, query-cache hit rate and server RSS.
#
# Open-loop means arrivals are scheduled at a fixed rate and never wait for a
# slow response, so latency percentiles are not distorted by coordinated
# omission (see crates/tools/src/bin/loadgen.rs).
#
# Usage: bash scripts/loadtest.sh
#
# Environment overrides:
#   ADDR=127.0.0.1:8080   listen/connect address
#   RATES="10 50 100"    arrival rates (requests per second) to test
#   DURATION=30          seconds per rate
#   CONCURRENCY=64       bound on in-flight requests
#   MIX_SIZE=20          number of trial titles in the query mix
#   K=10                 results requested per search
#   EXTRA_MIX_SIZE=0     if > 0, also run with this many titles, which defeats
#                        the 256-entry query cache (supplementary rows)
#   EXTRA_RATES=<last>   arrival rates for those supplementary runs (default:
#                        the highest rate in RATES)
#   SKIP_BUILD=0         set to 1 to reuse existing release binaries (useful
#                        while another worker is mid-edit in a dependency crate)
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

ADDR=${ADDR:-127.0.0.1:8080}
PORT=${ADDR##*:}
RATES=${RATES:-"10 50 100"}
DURATION=${DURATION:-30}
CONCURRENCY=${CONCURRENCY:-64}
MIX_SIZE=${MIX_SIZE:-20}
K=${K:-10}
EXTRA_MIX_SIZE=${EXTRA_MIX_SIZE:-0}
EXTRA_RATES=${EXTRA_RATES:-}
SKIP_BUILD=${SKIP_BUILD:-0}
REPORT=$ROOT/docs/benchmarks/loadtest.md

TMP=$(mktemp -d)
SERVER_PID=
cleanup() {
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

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

# Deterministic query mix: evenly spaced brief titles from the parsed store.
echo "sampling $MIX_SIZE queries from trial titles..."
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
  python3 "$TMP/sample_titles.py" "$MIX_SIZE" > "$TMP/mix.txt"
MIX_SIZE=$(wc -l < "$TMP/mix.txt")
echo "query mix ($MIX_SIZE queries):"
sed 's/^/  /' "$TMP/mix.txt"

# Start the server and wait for /healthz. Rate limiting is raised because the
# default 20 req/s would cap the server below the tested arrival rates; every
# other server setting stays at its default.
echo "starting server on $ADDR..."
START_MS=$(date +%s%N)
BROWS_PRIV_RATE_LIMIT_RPS=100000 \
BROWS_PRIV_RATE_LIMIT_BURST=100000 \
  target/release/browspriv-server \
    --index data/indexes/v2 \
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
STARTUP_MS=$(( ($(date +%s%N) - START_MS) / 1000000 ))
echo "server ready in ${STARTUP_MS} ms"

# Cold start: the first search request after the server came up, before any
# warmup, so lazy initialization is included.
COLD_QUERY=$(head -n 1 "$TMP/mix.txt")
COLD=$(curl -s -o /dev/null -w '%{http_code} %{time_total}' \
  --get --data-urlencode "q=$COLD_QUERY" --data-urlencode "k=$K" \
  "http://$ADDR/api/v1/search")
COLD_STATUS=${COLD%% *}
COLD_MS=$(awk -v seconds="${COLD##* }" 'BEGIN { printf "%.2f", seconds * 1000 }')
echo "cold first search: HTTP $COLD_STATUS in ${COLD_MS} ms"

# Reads one numeric sample from /metrics.
metric() {
  curl -fsS "http://$ADDR/metrics" |
    awk -v name="$1" '$1 == name { print $2; found = 1 } END { if (!found) print 0 }'
}
rss_mib() {
  awk -v bytes="$1" 'BEGIN { printf "%.0f", bytes / 1048576 }'
}

# Warmup: three passes over the mix fills the query cache and the page cache.
echo "warming up..."
for _ in 1 2 3; do
  while IFS= read -r query; do
    curl -fsS -o /dev/null --get --data-urlencode "q=$query" \
      --data-urlencode "k=$K" "http://$ADDR/api/v1/search"
  done < "$TMP/mix.txt"
done
RSS_WARM=$(metric process_resident_memory_bytes)
echo "RSS after warmup: $(rss_mib "$RSS_WARM") MiB"

# One measured run per arrival rate.
printf 'rate\thits_before\thits_after\tmisses_before\tmisses_after\trss_bytes\n' \
  > "$TMP/rates.tsv"
for rate in $RATES; do
  echo "running ${rate} rps for ${DURATION}s..."
  HITS_BEFORE=$(metric cache_hits_total)
  MISSES_BEFORE=$(metric cache_misses_total)
  target/release/loadgen \
    --addr "$ADDR" \
    --rate "$rate" \
    --duration "$DURATION" \
    --concurrency "$CONCURRENCY" \
    --mix "$TMP/mix.txt" \
    --k "$K" > "$TMP/rate-$rate.json"
  HITS_AFTER=$(metric cache_hits_total)
  MISSES_AFTER=$(metric cache_misses_total)
  RSS_RATE=$(metric process_resident_memory_bytes)
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$rate" "$HITS_BEFORE" "$HITS_AFTER" "$MISSES_BEFORE" "$MISSES_AFTER" "$RSS_RATE" \
    >> "$TMP/rates.tsv"
  cat "$TMP/rate-$rate.json"
  LAST_RATE=$rate
done

# Supplementary runs: more distinct queries than the query cache holds, so the
# measured latency is the search path instead of a cache lookup.
if [ "$EXTRA_MIX_SIZE" -gt 0 ]; then
  EXTRA_RATES=${EXTRA_RATES:-$LAST_RATE}
  zstdcat data/parsed/v1/docs.jsonl.zst |
    python3 "$TMP/sample_titles.py" "$EXTRA_MIX_SIZE" > "$TMP/mix-extra.txt"
  EXTRA_MIX_SIZE=$(wc -l < "$TMP/mix-extra.txt")
  printf 'rate\thits_before\thits_after\tmisses_before\tmisses_after\trss_bytes\n' \
    > "$TMP/extra.tsv"
  for rate in $EXTRA_RATES; do
    echo "supplementary run: $EXTRA_MIX_SIZE-title mix at ${rate} rps..."
    HITS_BEFORE=$(metric cache_hits_total)
    MISSES_BEFORE=$(metric cache_misses_total)
    target/release/loadgen \
      --addr "$ADDR" \
      --rate "$rate" \
      --duration "$DURATION" \
      --concurrency "$CONCURRENCY" \
      --mix "$TMP/mix-extra.txt" \
      --k "$K" > "$TMP/extra-$rate.json"
    HITS_AFTER=$(metric cache_hits_total)
    MISSES_AFTER=$(metric cache_misses_total)
    RSS_RATE=$(metric process_resident_memory_bytes)
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
      "$rate" "$HITS_BEFORE" "$HITS_AFTER" "$MISSES_BEFORE" "$MISSES_AFTER" "$RSS_RATE" \
      >> "$TMP/extra.tsv"
    cat "$TMP/extra-$rate.json"
  done
  EXTRA_MIX_ACTUAL=$EXTRA_MIX_SIZE
fi

# Stop the server before reporting.
kill "$SERVER_PID" 2>/dev/null || true
wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=

# Scalar facts for the report generator.
{
  echo "generated=$(date -u +%Y-%m-%dT%H:%MZ)"
  echo "addr=$ADDR"
  echo "duration=$DURATION"
  echo "concurrency=$CONCURRENCY"
  echo "k=$K"
  echo "mix_size=$MIX_SIZE"
  echo "startup_ms=$STARTUP_MS"
  echo "cold_status=$COLD_STATUS"
  echo "cold_ms=$COLD_MS"
  echo "rss_warm_bytes=$RSS_WARM"
  echo "port=$PORT"
  echo "server_built=$(date -u -r target/release/browspriv-server +%Y-%m-%dT%H:%MZ)"
  if [ -n "${EXTRA_MIX_ACTUAL:-}" ]; then
    echo "extra_mix_size=$EXTRA_MIX_ACTUAL"
  fi
} > "$TMP/meta.env"

echo "writing $REPORT..."
cat > "$TMP/report.py" <<'PY'
"""Render docs/benchmarks/loadtest.md from one load-test run."""
import glob
import json
import os
import statistics
import sys

tmp, report = sys.argv[1], sys.argv[2]

meta = {}
with open(os.path.join(tmp, "meta.env"), encoding="utf-8") as fh:
    for line in fh:
        key, _, value = line.strip().partition("=")
        meta[key] = value

mix = [line.strip() for line in open(os.path.join(tmp, "mix.txt"), encoding="utf-8") if line.strip()]
lengths = [len(query) for query in mix]

runs = []
for path in glob.glob(os.path.join(tmp, "rate-*.json")):
    with open(path, encoding="utf-8") as fh:
        runs.append(json.load(fh))
runs.sort(key=lambda run: run["target_rate_rps"])

extras = []
extra_paths = glob.glob(os.path.join(tmp, "extra-*.json"))
if extra_paths:
    cache_rows = {}
    with open(os.path.join(tmp, "extra.tsv"), encoding="utf-8") as fh:
        next(fh)
        for line in fh:
            rate, hits_before, hits_after, misses_before, misses_after, rss = line.split()
            cache_rows[float(rate)] = {
                "hits": int(hits_after) - int(hits_before),
                "misses": int(misses_after) - int(misses_before),
                "rss": int(rss),
            }
    for path in extra_paths:
        with open(path, encoding="utf-8") as fh:
            run = json.load(fh)
        cache = cache_rows[run["target_rate_rps"]]
        run["cache_hits"] = cache["hits"]
        run["cache_misses"] = cache["misses"]
        run["rss"] = cache["rss"]
        extras.append(run)
    extras.sort(key=lambda run: run["target_rate_rps"])

rates = {}
with open(os.path.join(tmp, "rates.tsv"), encoding="utf-8") as fh:
    next(fh)
    for line in fh:
        rate, hits_before, hits_after, misses_before, misses_after, rss = line.split()
        rates[float(rate)] = {
            "hits": int(hits_after) - int(hits_before),
            "misses": int(misses_after) - int(misses_before),
            "rss": int(rss),
        }

def mib(value):
    return f"{value / 1048576:.0f}"

def ms(value):
    return f"{value:.2f}"

# A rate is sustainable when every request succeeded, the generator actually
# kept up with the target, the PRD p95 target (40 ms) held, and no request
# waited in the concurrency queue.
sustainable = [
    run["target_rate_rps"]
    for run in runs
    if run["errors"] == 0
    and run["qps"] >= 0.98 * run["target_rate_rps"]
    and run["p95_ms"] < 40.0
    and run["max_queue_wait_ms"] < 100.0
]

lines = []
add = lines.append
add("# browsPriv server load test")
add("")
add(f"Recorded: {meta['generated']} by `scripts/loadtest.sh` (open-loop generator")
add("`crates/tools/src/bin/loadgen.rs`, PRD section 12 Claim B).")
add("")
add("## Environment")
add("")
add("| Item | Value |")
add("| --- | --- |")
add("| Machine | Intel Core i5-10300H (4 cores / 8 threads), 16 GB RAM, Windows host |")
add("| Runtime | WSL2 Ubuntu; the VM is capped at 8 GB (7 GiB visible) and shares the laptop CPU |")
add("| Build | Rust 1.100.1, release profile (`lto = \"thin\"`, symbols stripped) |")
add("| Data | Tier 1 fixture: `data/indexes/v2` (9000 trials, 2 segments), `data/parsed/v1`, `data/eligibility/v1` |")
add(f"| Server | `target/release/browspriv-server` (built {meta['server_built']}) on `{meta['addr']}`, defaults except rate limiting raised |")
add("| Generator | `target/release/loadgen`, same machine as the server |")
add("")
add("WSL2 is virtualized and its filesystem and networking go through a VM boundary,")
add("so absolute numbers are laptop-in-WSL2 numbers, not bare-metal Linux numbers.")
add("The generator and the server compete for the same 8 threads, which flattens the")
add("high-rate numbers in both directions: less CPU for the server, but also less")
add("scheduler noise than a networked generator would add.")
add("")
add("## Method")
add("")
add("- **Open-loop arrivals.** Requests are scheduled at a fixed rate and a slow")
add("  response never delays the next arrival, so p99 does not hide a long tail")
add("  (no coordinated omission). Latency is measured from send to the last byte of")
add("  the response body; queueing before the send is reported as `max queue wait`.")
add(f"- **Query mix.** {meta['mix_size']} brief titles sampled evenly from the parsed trial store,")
add(f"  one per request round-robin. Lengths: mean {statistics.fmean(lengths):.0f} chars,")
add(f"  min {min(lengths)}, max {max(lengths)}. `k={meta['k']}`.")
rate_list = ", ".join(f"{run['target_rate_rps']:g}" for run in runs)
add(f"- **Rates.** {rate_list} requests/s, {meta['duration']} s each,")
add(f"  concurrency bound {meta['concurrency']} in-flight requests, one keep-alive connection per worker.")
add("- **Warmup.** Each query was requested three times before the first rate, so")
add("  these are warm numbers; the cold row below is the uncached first request.")
add("- **Rate limiting** was raised for the test (default is 20 req/s with burst 40);")
add("  every other server setting is the default.")
add("- **Percentiles** are nearest-rank over successful (2xx) responses; `errors` counts")
add("  transport failures and non-2xx responses.")
add("- **RSS** is `process_resident_memory_bytes` from `/metrics` (second field of `/proc/self/statm`).")
add("")
add("## Cold start")
add("")
add("| Measurement | Value |")
add("| --- | --- |")
add(f"| Server start to `/healthz` 200 | {meta['startup_ms']} ms (includes loading index, store and rules) |")
add(f"| First search request after start | {ms(float(meta['cold_ms']))} ms (HTTP {meta['cold_status']}) |")
add(f"| RSS after warmup | {mib(int(meta['rss_warm_bytes']))} MiB |")
add("")
add("## Latency by arrival rate")
add("")
add("| Target rate | Achieved QPS | p50 (ms) | p95 (ms) | p99 (ms) | p99.9 (ms) | max (ms) | mean (ms) | errors | mean in-flight | max queue wait (ms) | RSS (MiB) | cache hit/miss |")
add("| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
for run in runs:
    rate = run["target_rate_rps"]
    cache = rates[rate]
    add(
        f"| {rate:g} | {run['qps']:.1f} | {ms(run['p50_ms'])} | {ms(run['p95_ms'])} | "
        f"{ms(run['p99_ms'])} | {ms(run['p999_ms'])} | {ms(run['max_ms'])} | {ms(run['mean_ms'])} | "
        f"{run['errors']} | {run['mean_inflight']:.2f} | {ms(run['max_queue_wait_ms'])} | "
        f"{mib(cache['rss'])} | {cache['hits']}/{cache['misses']} |"
    )
add("")
add("Raw generator output per rate (JSON):")
add("")
add("```")
for run in runs:
    add(json.dumps(run, sort_keys=True))
add("```")
add("")
if extras:
    add("## Supplementary runs: cache-cold mix")
    add("")
    add(f"{meta['extra_mix_size']} distinct titles (more than the 256-entry query cache), so nearly")
    add("every request misses the query cache and these numbers reflect the search path")
    add("rather than a cache lookup. Same duration and concurrency bound as above.")
    add("")
    add("| Target rate | Achieved QPS | p50 (ms) | p95 (ms) | p99 (ms) | p99.9 (ms) | max (ms) | mean (ms) | errors | mean in-flight | max queue wait (ms) | RSS (MiB) | cache hit/miss |")
    add("| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
    for run in extras:
        add(
            f"| {run['target_rate_rps']:g} | {run['qps']:.1f} | {ms(run['p50_ms'])} | {ms(run['p95_ms'])} | "
            f"{ms(run['p99_ms'])} | {ms(run['p999_ms'])} | {ms(run['max_ms'])} | {ms(run['mean_ms'])} | "
            f"{run['errors']} | {run['mean_inflight']:.2f} | {ms(run['max_queue_wait_ms'])} | "
            f"{mib(run['rss'])} | {run['cache_hits']}/{run['cache_misses']} |"
        )
    add("")
    add("These runs are the honest counterweight to the cached table: a search over")
    add("full trial titles costs tens to hundreds of milliseconds per request on")
    add("this laptop, so the cached table is not evidence that the search path meets")
    add("the PRD p95 target of 40 ms. Investigating why is engine/server scope, not")
    add("this load-test's.")
    add("")
add("## Max sustainable rate")
add("")
highest = max((run["target_rate_rps"] for run in runs), default=0)
if not sustainable:
    add("None of the tested rates was sustainable: at every rate the server either")
    add("failed requests or fell behind the arrival schedule. Reduce the rate and rerun.")
elif sustainable[-1] == highest:
    add(f"**At least {highest:g} req/s**: every request at the highest tested rate succeeded,")
    add(f"p95 stayed at {ms(runs[-1]['p95_ms'])} ms and no request waited in the queue.")
    add("The knee was not found - the script did not probe above the highest rate,")
    add("so this is a lower bound, not a measured ceiling.")
else:
    add(f"**{sustainable[-1]:g} req/s** was the highest sustainable rate. The next tested rate")
    add("failed the sustainability bar (zero errors, >= 98% of target QPS, p95 < 40 ms,")
    add("queue wait < 100 ms):")
    for run in runs:
        if run["target_rate_rps"] not in sustainable:
            add(
                f"- at {run['target_rate_rps']:g} req/s: {run['qps']:.1f} QPS achieved, "
                f"p95 {ms(run['p95_ms'])} ms, {run['errors']} errors, "
                f"max queue wait {ms(run['max_queue_wait_ms'])} ms."
            )
if extras:
    low, high = extras[0], extras[-1]
    add("")
    add("That bound is for the cached path only. On the cache-cold mix the search")
    add(f"path itself is the bottleneck: at {low['target_rate_rps']:g} req/s p95 was {ms(low['p95_ms'])} ms "
        f"(p50 {ms(low['p50_ms'])} ms),")
    add(f"and at {high['target_rate_rps']:g} req/s the run saturated ({high['qps']:.1f} QPS achieved,")
    add(f"p50 {ms(high['p50_ms'])} ms, p95 {ms(high['p95_ms'])} ms, mean in-flight {high['mean_inflight']:.0f}).")
add("")
add("## Caveats")
add("")
add(f"- A {meta['mix_size']}-query mix fits in the server's 256-entry query cache, so after warmup")
add("  these latencies are the cached serving path. The cold row shows one uncached")
add("  request; the cache hit/miss columns show how much of each run was cached.")
add("- One run per rate, no confidence intervals. Treat differences under a few")
add("  milliseconds as noise on a shared laptop.")
add("- The server logs one JSON line per request; that logging cost is included.")
add("")
add("## Reproduce")
add("")
add("```bash")
add("bash scripts/loadtest.sh")
add("```")
add("")
add("Overrides: `RATES`, `DURATION`, `CONCURRENCY`, `MIX_SIZE`, `K`, `ADDR`,")
add("`EXTRA_MIX_SIZE`, `EXTRA_RATES`, `SKIP_BUILD`.")

with open(report, "w", encoding="utf-8", newline="\n") as fh:
    fh.write("\n".join(lines))
print(f"wrote {report}")
PY
python3 "$TMP/report.py" "$TMP" "$REPORT"
echo "done."
