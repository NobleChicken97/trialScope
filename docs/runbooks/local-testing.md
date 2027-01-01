# Runbook: local testing (hosting paused)

Status: **live AWS hosting was taken down on 2026-12-28** when the cloud
credits expired. `https://trialscope.noblechicken.me` is offline (its DNS CNAME
points at a deleted CloudFront distribution). Until a new deployment target is
chosen, this runbook is the supported way to run, smoke-test and audit
TrialScope. The deployment runbooks (`deploy.md`, `rollback.md`,
`refresh-snapshot.md`, `rebuild-index.md`) stay in the repository for that
future target; do not run them now.

Everything below binds `127.0.0.1` only, uses no secrets, and needs no network
access at runtime.

## Quick start

Run from the repository root in WSL2 Ubuntu (`/root/projects/trialscope`):

```sh
make local-smoke   # start server + web, run scripts/public_smoke.py, stop; non-zero on failure
make local         # keep the stack running: web http://127.0.0.1:3000, API http://127.0.0.1:8080
```

`Ctrl-C` stops both processes started by `make local`; no orphan server or
listening port is left behind.

| Piece | URL | Notes |
| --- | --- | --- |
| Web (built `web/dist` + proxy) | <http://127.0.0.1:3000> | Routes `/`, `/match`, `/about`, `/info`, `/glossary`, `/search` |
| API server | <http://127.0.0.1:8080> | `/healthz`, `/api/v1/stats`, `/api/v1/search?q=...`, `/api/v1/trial/{id}`, `POST /api/v1/match` |
| API through the web origin | `http://127.0.0.1:3000/api/*` | Proxied byte-for-byte to the API server (same-origin, as behind CloudFront) |

## Prerequisites

- WSL2 Ubuntu (or Linux). The server binary is a Linux build; default,
  `--server-only` and `--check` modes spawn it, so run them inside WSL2.
- Rust toolchain (`cargo`) to build `target/release/browspriv-server` when it
  is missing or `--rebuild` is passed.
- Node 20+ (the WSL Node v18.19.1 on this machine also builds `web/dist` and
  runs the stack script; the UI audit scripts need Node 22+).
- Python 3.10+ as `python3` for `scripts/public_smoke.py`.
- The data directories, which are gitignored and must already exist locally:

| Artifact | Directory | Required file | Expected (2027-01-01 on disk) |
| --- | --- | --- | --- |
| Serving index (demo) | `data/indexes/v2` | `index.manifest.txt` | `doc_count=9000`, `index_version=v3`, `segment_count=1`; 21 MB |
| Parsed store | `data/parsed/v1` | `docs.jsonl.zst` (+ `manifest.json`) | 9,000 records from the 2026-12-06 snapshot; 14 MB |
| Eligibility rules | `data/eligibility/v3` | `rules.jsonl.zst` (+ `manifest.json`) | 9,000 records, 8984 with parsed rules; 5.2 MB |

Check them in one line:

```sh
ls data/indexes/v2/index.manifest.txt data/parsed/v1/docs.jsonl.zst \
   data/parsed/v1/manifest.json data/eligibility/v3/rules.jsonl.zst
```

If a directory is missing, rebuild it with `docs/runbooks/refresh-snapshot.md`
and `docs/runbooks/rebuild-index.md` (build stages only; ignore the S3 publish
steps while hosting is paused). `data/indexes/full` (1.2 GB) is the
full-registry index, not the 9,000-study demo; smoke tests expect the demo
(`documents == 9000`).

## Server (native, no Docker)

```sh
BROWS_PRIV_INDEX_DIR=data/indexes/v2 \
BROWS_PRIV_STORE_DIR=data/parsed/v1 \
BROWS_PRIV_RULES_DIR=data/eligibility/v3 \
BROWS_PRIV_ADDR=127.0.0.1:8080 \
./target/release/browspriv-server
```

Build the binary when missing: `cargo build --release -p browspriv-server`
(`make local-build` does this and the web build).

Environment variables and flags (`crates/server/src/main.rs`):

| Variable | Flag | Local value | Why |
| --- | --- | --- | --- |
| `BROWS_PRIV_INDEX_DIR` | `--index` | `data/indexes/v2` | Serving index (code default is also `data/indexes/v2`) |
| `BROWS_PRIV_STORE_DIR` | `--store` | `data/parsed/v1` | Document store (code default is also `data/parsed/v1`) |
| `BROWS_PRIV_RULES_DIR` | `--rules` | `data/eligibility/v3` | The code default is also `data/eligibility/v3` (parser 2.1.0); `docker/compose.yaml` and the verified local stack pin `v3` |
| `BROWS_PRIV_ADDR` | `--addr` | `127.0.0.1:8080` | Code default is `0.0.0.0:8080`; keep it loopback-only |
| `BROWS_PRIV_RECORD_MODE` | - | unset (`indexed`) | `indexed` decompresses `docs.jsonl.zst` (~64 MB for the demo) once into a sidecar under the OS temp dir (`BROWS_PRIV_RECORD_DIR` overrides) and removes it on exit; `stream` avoids the sidecar but re-decodes per request |
| `BROWS_PRIV_RATE_LIMIT_RPS` / `_BURST` | - | defaults 20/s, burst 40 | Useful if a script loops over many requests |
| `BROWS_PRIV_TRUSTED_PROXY` | - | unset (off) | Only for a deployment reachable solely through CloudFront: keys the rate limiter on `CloudFront-Viewer-Address` instead of the peer (edge) address; never enable on a directly reachable server |
| `BROWS_PRIV_EXPAND` | `--expand on\|off` | unset (off) | Concept expansion on `/api/v1/search` |
| `BROWS_PRIV_ADMIN_TOKEN` | - | leave unset | Enables `POST /admin/reload`; not needed locally |
| `BROWS_PRIV_INDEX_POINTER` | `--pointer` | unset | Hot-swap pointer file; not needed locally |

Healthy startup prints (observed 2026-12-28):

```
concept expansion: off
df prewarm: 4433 terms, 1697672 postings, 200 ms, 4433 entries cached
reranker: 96 trees from data/models/reranker-v2.txt (rescores the top 100 candidates)
loaded 9000 documents, 8984 rule sets, 2 segments, index version v3, snapshot 2026-12-06
listening on http://127.0.0.1:8080
```

Manual checks against the server:

```sh
curl -fsS http://127.0.0.1:8080/healthz                                    # ok
curl -fsS http://127.0.0.1:8080/api/v1/stats | head -c 300                 # "documents":9000, ...
curl -fsS "http://127.0.0.1:8080/api/v1/search?q=diabetes&k=1" | head -c 300
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/api/v1/trial/NCT02362607  # 200
curl -sS  -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/api/v1/trial/NCT99999999  # 404
```

The server shuts down gracefully on Ctrl-C (SIGINT).

## Web build and same-origin proxy

Build with an **empty** `VITE_API_BASE` so the bundle calls same-origin
`/api/...` URLs:

```sh
cd web && VITE_API_BASE= npm run build && cd ..
```

That runs `tsc -b`, the Vite client build, the SSR build and
`scripts/prerender.mjs` (about 16 s on this machine), writing `web/dist` with
prerendered shells for `/`, `/about`, `/glossary`, `/info`, `/match` and
`/404/index.html`. A plain `npm run build` leaves the API base at
`http://localhost:8080` (`web/src/api.ts`); `scripts/local_stack.mjs`
detects and rejects such a `web/dist` — rebuild with
`node scripts/local_stack.mjs --build-only --rebuild`.

`scripts/local_stack.mjs` then serves `web/dist` on `127.0.0.1:3000` and
mirrors the CloudFront viewer-request function `browspriv-spa-rewrite`
(`infra/modules/cdn/main.tf`):

- known routes (`/`, `/search`, `/match`, `/about`, `/info`, `/glossary`) get
  their prerendered shell;
- any other extensionless path gets `/404/index.html` (HTTP 200, as at the
  edge);
- files under `web/dist` (`assets/*`, `robots.txt`, `sitemap.xml`,
  `site.webmanifest`, icons, `og-image.png`) are served directly; `.webmanifest`
  is `application/manifest+json`;
- `/api/*` is proxied byte-for-byte (method, content-type, POST body) to
  `http://127.0.0.1:8080`;
- `/healthz` is **not** proxied — same as production, where only `/api/*`
  reaches the server. Check health on port 8080.

To run the web server alone against an already running API:

```sh
node scripts/local_stack.mjs --web-only
```

Do not use `npm run dev` for smoke tests: the Vite dev server does not serve
the prerendered shells or the canonical/OG metadata the smoke test checks.

## One entry point: `scripts/local_stack.mjs`

| Command | What it does |
| --- | --- |
| `node scripts/local_stack.mjs` | Build if missing, start API + web, wait healthy, print URLs, stay until Ctrl-C |
| `node scripts/local_stack.mjs --check` | Same, then run `scripts/public_smoke.py` against the local stack, stop everything, exit 0/1 |
| `node scripts/local_stack.mjs --server-only` | API server only on `127.0.0.1:8080` |
| `node scripts/local_stack.mjs --web-only` | Static web + `/api` proxy only (warns if the API is unreachable) |
| `node scripts/local_stack.mjs --build-only` | Ensure `target/release/browspriv-server` and `web/dist` exist, then exit |
| `--rebuild` | Rebuild the server binary and `web/dist` before starting |
| `--server-port N` / `--web-port N` | Ports (default 8080 / 3000; env `LOCAL_SERVER_PORT` / `LOCAL_WEB_PORT`) |
| `--index-dir`, `--store-dir`, `--rules-dir` | Override data directories (defaults as in the table above) |
| `--smoke-origin URL` | Expected canonical/OG origin for `--check` (default: the origin embedded in `web/dist/info/index.html`) |

Behaviour:

- builds only what is missing (`cargo build --release -p browspriv-server`;
  `npm ci` if `web/node_modules` is absent; `VITE_API_BASE= npm run build`);
- fails fast, with the reason, when a data directory/file is missing or a
  port is already bound;
- waits for `/healthz` **before** opening the web port, so the first browser
  request never reaches a proxy whose upstream is still loading;
- on SIGINT/SIGTERM closes the web listener, sends SIGTERM to the server
  child (SIGKILL after 3 s), and exits. Verified 2026-12-28: after stopping,
  ports 8080/3000 are free and no `browspriv-server` or `local_stack.mjs`
  process remains;
- `--check` exit codes: 0 smoke passed; 1 any failure (data/build/port/startup
  or smoke, 120 s smoke timeout); 130/143 when interrupted.

Make targets wrap it: `make local`, `make local-smoke`,
`make local-server`, `make local-web`, `make local-build`.

## Smoke test

`scripts/public_smoke.py` is the single smoke script for production and
local. Its default base is production (`https://trialscope.noblechicken.me`),
which is intentionally kept for the next deployment — **do not run it without
`--base` while hosting is paused**.

`make local-smoke` runs:

```sh
python3 scripts/public_smoke.py --base http://127.0.0.1:3000 \
  --origin https://trialscope.noblechicken.me
```

`--origin` names the origin the **built HTML** encodes in `<link
rel="canonical">` and `og:url` (`https://trialscope.noblechicken.me/...`, baked
into `web/dist` regardless of where it is served). It defaults to `--base`, so
production runs behave exactly as before; pass it (or use `make local-smoke`,
which reads the canonical from `web/dist/info/index.html`) whenever `--base`
is a local or mirror origin.

What it asserts (39 `ok` lines): `/`, `/about`, `/glossary`, `/info`, `/match`
return 200 HTML with the expected titles; `/info` canonical + prerendered
shell; `/glossary` canonical, `og:title`, `og:url`; `/robots.txt`,
`/sitemap.xml`, `/site.webmanifest`, `/favicon.svg`, `/og-image.png` return
200 with the right content types; `/api/v1/stats` (`documents == 9000`,
safety statement, `query_shapes` totals, `events`); search returns results
with a `brief`; `/api/v1/trial/NCT04164030` 200 and `NCT99999999` 404 JSON;
`POST /api/v1/match` 200 with the three groups and 400 on an invalid profile.

Verified 2026-12-28: `make local-smoke` printed all 39 `ok` lines followed by
`public smoke: OK` and `local_stack: smoke passed`, exit 0. A deliberate
`--check --smoke-origin https://wrong.example` exited 1 and left no process
behind.

## UI audits against the local stack

`scripts/browser_qa.mjs`, `scripts/ui_audit.mjs`, `scripts/a11y_audit.mjs` and
`scripts/seo_perf_audit.mjs` need Node 22+ (global WebSocket) and Chrome/Chromium
on the machine running them (set `CHROME_PATH` or `--chrome` if Chrome is not
in a standard location). On this Windows host, Windows Node v26.13.0 and
`C:\Program Files\Google\Chrome\Application\chrome.exe` are present; WSL Node
is v18, so run the audits with Windows Node from the repository (or install
Node 22+ in WSL).

While `make local` is running in WSL2, the stack is reachable at
`http://127.0.0.1:3000` from Windows (WSL2 localhost forwarding):

```sh
# Windows Node 22+, repository root (\\wsl.localhost\Ubuntu\root\projects\trialscope)
node scripts/browser_qa.mjs --base http://127.0.0.1:3000
node scripts/ui_audit.mjs --base http://127.0.0.1:3000
node scripts/seo_perf_audit.mjs --dist web/dist --base http://127.0.0.1:3000
node scripts/a11y_audit.mjs --dist web/dist
```

Or let a script serve the build itself with `--dist web/dist` (on Windows pass
the Windows-visible path, e.g. `--dist
"\\wsl.localhost\Ubuntu\root\projects\trialscope\web\dist"`). Be aware that
`browser_qa.mjs`, `ui_audit.mjs` and `seo_perf_audit.mjs` default their `/api`
proxy to the **production** origin; pass `--api http://127.0.0.1:8080` (with
the local API running) instead of relying on that default:

```sh
node scripts/browser_qa.mjs --dist web/dist --api http://127.0.0.1:8080
```

These audit commands were not re-run during the 2026-12-28 local-workflow pass
(flags and requirements are taken from each script's usage header); the HTTP,
asset and API behaviour they rely on was verified through `make local-smoke`
and direct `curl` requests.

## Docker alternative (verified 2026-12-29)

`docker/compose.yaml` defines `server` (127.0.0.1:8080), `web`
(127.0.0.1:3000), `prometheus` (127.0.0.1:9090) and `grafana`
(127.0.0.1:3001, anonymous viewer), with `./data` mounted read-only.

```sh
docker compose -f docker/compose.yaml up --build
```

Verified 2026-12-29 from the Windows Docker daemon (Server 29.10.2) against a
temp copy with the demo data (`data/indexes/v2`, `data/parsed/v1`,
`data/eligibility/v3`): all four services came up healthy; `/healthz`,
`/api/v1/stats`, search and a biomarker match via the web proxy returned 200,
and deep links (`/info`, `/match`, `/about`, `/glossary`) serve their
prerendered shells directly. Caveats:

- WSL2 Docker integration is **off** on this host (`docker` inside Ubuntu
  cannot reach the daemon), so run compose from Windows PowerShell, not from
  WSL2. Enable WSL integration in Docker Desktop settings to use it there.
- The repo lives on the WSL filesystem; build from a Windows-local copy (or
  enable WSL integration) rather than a `\\wsl.localhost\...` UNC context.
- The container data mount is read-only; the server still needs the demo data
  directories present on the host path the compose file mounts.

The compose stack wires `BROWS_PRIV_ADMIN_TOKEN` to both `server` and
`prometheus`, defaulting to a loopback-only local-dev value
(`local-dev-only`; override it in the shell to change both — never reuse
the default elsewhere). `/metrics` is guarded: without the token it
answers 401 (404 when no token is configured at all), so the
`browspriv-server` scrape target — not a bare curl — is the check.

Verify the observability stack after `up`:

```sh
curl -fsS http://127.0.0.1:9090/api/v1/targets   # browspriv-server health: up
curl -fsS http://127.0.0.1:9090/api/v1/rules     # trialscope.rules evaluated
# Grafana (anonymous viewer): http://127.0.0.1:3001/d/trialscope-overview
```

Drive a little traffic first so the panels have data, e.g. a few
`curl 'http://127.0.0.1:8080/api/v1/search?q=breast+cancer'` calls (then
wait ~30s for the recording rules). SLO definitions: `docs/SLO.md`.

Use native `make local` / `make local-smoke` unless you are specifically
testing the container stack.

## Troubleshooting

| Symptom | Cause / fix |
| --- | --- |
| `port 8080 on 127.0.0.1 is already in use` (or 3000) | Another server/stack is running. Stop it, or pass `--server-port N` / `--web-port N` (env `LOCAL_SERVER_PORT` / `LOCAL_WEB_PORT`). |
| `missing index/store/rules directory ...` | The gitignored `data/` artifacts are absent or renamed. Check with the `ls` command above; rebuild with `refresh-snapshot.md` + `rebuild-index.md`. |
| `web/dist was built without VITE_API_BASE=` | A plain `npm run build` shipped `http://localhost:8080` in the bundle. Run `node scripts/local_stack.mjs --build-only --rebuild`. |
| smoke `FAIL info canonical` / `FAIL glossary canonical` | `--origin` does not match the origin baked into `web/dist` (production origin unless changed). Use `make local-smoke`, or pass `--origin` matching the canonical in `web/dist/info/index.html`. |
| smoke `FAIL stats documents` | Wrong index directory (must be the 9,000-document demo `data/indexes/v2`), or the store does not match it. |
| `cannot start ... Exec format error` or spawn error on Windows | The binary is a Linux build: run the stack inside WSL2, not from Windows Node. |
| `/api/*` through port 3000 returns 502 | The API server is not running (or crashed). Start `make local-server`; the stack prints a warning in `--web-only` mode. |
| Browser on Windows cannot reach `127.0.0.1:3000` | WSL2 localhost forwarding is usually on by default; if disabled in `.wslconfig`, run `curl` inside WSL or enable `localhostForwarding`. |
| Disk tightness | Default record mode writes a temp sidecar of roughly the decompressed store (~64 MB for the demo) that is removed on exit; set `BROWS_PRIV_RECORD_MODE=stream` to avoid it. |
| Many quick requests | The API rate-limits at 20 req/s, burst 40 by default (`BROWS_PRIV_RATE_LIMIT_RPS` / `_BURST`). |

## Boundary: deployment is paused

- Do not run `docs/runbooks/deploy.md`, `terraform apply`,
  `scripts/deploy_instance_setup.sh`, `scripts/refresh_and_swap.sh` or the
  default production `scripts/public_smoke.py` while hosting is paused.
- `infra/`, the deploy runbooks, the production default in
  `scripts/public_smoke.py` and the production-origin canonical/OG metadata
  remain as they were, ready for whatever deployment target is chosen next.
- CI was red on 2026-12-28 because of clippy `manual-range-patterns` in
  `crates/engine/src/analysis.rs:267` and `pip-audit` CVE-2026-92786
  (lightgbm 4.7.0, no fixed release); fixed in `c5230c9` and `50f9d76` with
  the CI run for the pushed commit green. See
  `docs/logs/SESSION-2026-12-28.md`.
