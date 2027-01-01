# CI

The one workflow is [`.github/workflows/ci.yml`](../.github/workflows/ci.yml).
It runs on every push and pull request, and nightly at 03:17 UTC. It never
deploys, needs no secrets, and every job only reads the repository
(`permissions: contents: read`).

Two workflow-level settings shape the behaviour:

- **Concurrency** - one run per ref. A new push cancels the previous run on the
  same pull-request branch, but never on `main`, where a push and the nightly
  run may overlap.
- **Skip-if-absent** - every job (and most steps) detects its inputs first and
  prints a skip line when they are missing. A fresh checkout stays green, and
  the same workflow grows teeth as code and data land
  (see [checkpoints.md](checkpoints.md), CP1).

`ci-status` is the single job to require in branch protection: it aggregates
every other job and fails if any of them failed or was cancelled. A skipped job
(e.g. nightly outside the schedule) does not fail it.

## Jobs

| Job | What it proves | Failure it is designed to catch |
| --- | --- | --- |
| `rust` (matrix: `stable`, `msrv`) | The workspace formats, lints, builds, tests (debug and release), documents and compiles on the MSRV. | A warning-level lint or rustdoc warning, a broken intra-doc link, a release-only bug (the release run caught an abort the debug run hides), or a dependency that silently raises the MSRV. MSRV comes from `rust-version` in `Cargo.toml`, not a second copy in CI. |
| `rust-audit` | `Cargo.lock` has no known-vulnerable crate, and every dependency license is permissive (`deny.toml`), with no wildcard version requirements. | A withdrawn crate with a RustSec advisory, a copyleft or unknown license entering the dependency tree, a wildcard dependency. |
| `python` | Python code is lint-clean and format-clean, the test suite passes, and `requirements.txt` has no known-vulnerable pin. | A lint or style drift, a failing parser/ranker test, a vulnerable pinned dependency. |
| `web` | The frontend installs from the lockfile, lints, tests, builds, and ships no high-severity vulnerable runtime dependency. | A broken component test, a TypeScript/Vite build error, a vulnerable production dependency. Dev-only advisories are reported but not blocking. |
| `docs` | Markdown uses LF, has no trailing whitespace, and every relative link resolves. | CRLF creeping in, whitespace noise, a link to a renamed or deleted document. |
| `security` | No obvious secret is committed (`scripts/ci_secret_scan.sh`, documented pattern list). | A private key, cloud key, token or JWT pasted into the tree. |
| `storage` | The storage ledger is measured and reported against the 15 GB CI threshold. | Storage creep is visible early; this job never blocks (the gate is in `gates`). |
| `gates` | The CP20 release gates: relevance nDCG@10 vs the committed baseline, eligibility F1, latency and index size against the pre-registered thresholds; the blocking 15 GB storage check; a short randomized differential slice; and a server smoke test (`/healthz`, `/api/v1/stats` as valid JSON). | A relevance, latency or size regression, a storage overrun, a pruning correctness bug, a server that starts but serves broken JSON. |
| `nightly` | On a runner that has `data/`: the judged fixture rebuilds byte-identically from the BEIR zips, and the 100k-query differential passes in release. | Non-deterministic fixture generation, a pruning-exactness regression at scale. Skips cleanly where `data/` is absent (it is not committed). |
| `fuzz` | On the nightly schedule or a manual `workflow_dispatch` only: cargo-fuzz runs `query_parse` and `postings_decode` for five minutes each against the committed seed corpus in `fuzz/corpus/`, and uploads the corpus plus any crash inputs as a workflow artifact. | A panic (or a failed decode/encode round-trip) in a pure parser or decoder on malformed bytes. |
| `mutation` | On the nightly schedule or a manual `workflow_dispatch` only: cargo-mutants runs four shards (0/4-3/4) over `crates/eligibility/src/matcher.rs` (scope in `.cargo/mutants.toml`), each shard uploading its `mutants.out/` as an artifact. Strict: a missed or timed-out mutant fails the shard. | A test gap in the safety-critical eligibility matcher: a mutated comparison/return that no test notices, i.e. a wrong satisfied/violated/unknown verdict waiting to ship. |
| `ci-status` | Aggregates the jobs above into one required check. | Any failed or cancelled job being merged while a single green check is required. |

The fixture, thresholds and baseline are documented in
[benchmarks/ci-fixture.md](benchmarks/ci-fixture.md); the pre-registered gate
numbers are in [checkpoints.md](checkpoints.md).

## Fuzzing (nightly / manual)

The `fuzz` job runs coverage-guided fuzzing (cargo-fuzz/libFuzzer) over the
pure parsers and decoders in `browspriv-engine` - the query parser and the
posting-list decoders, whose contracts are "never panics" and
"decode/encode round-trips". It does **not** run on push or pull request:
its condition is `schedule || workflow_dispatch` (like `nightly`, whose
skip passes `ci-status`), so PRs stay fast and a red fuzz run is a signal
to act on, not a merge blocker to re-run. The deterministic in-process
HTTP fuzz loop in `crates/server/tests/http_fuzz.rs` still runs on every
push as part of the normal test suite. Layout, target list, seed
provenance and the corpus policy are in [`../fuzz/README.md`](../fuzz/README.md).

Each run is bounded: nightly Rust and clang are installed in the job,
cargo-fuzz is installed with `--locked`, and each target fuzzes for at
most five minutes (`-max_total_time=300 -timeout=10`) against the
committed seed corpus in `fuzz/corpus/<target>/`; the job timeout (25
minutes) covers the installs and builds. The job always uploads
`fuzz/corpus/**` and any crash inputs from `fuzz/artifacts/**` as a
workflow artifact (`actions/upload-artifact@v7`, 30 days), so new corpus
inputs discovered overnight - and crash reproducers - are available to
commit back without a local run.

Reproduce locally (installs the nightly toolchain and clang once, outside
the pinned stable toolchain):

```bash
rustup toolchain install nightly --profile minimal
sudo apt-get update && sudo apt-get install -y clang
cargo install cargo-fuzz --locked
# run from the repository root: cargo-fuzz locates fuzz/ itself
cargo +nightly fuzz run query_parse -- -max_total_time=300 -timeout=10
cargo +nightly fuzz run postings_decode -- -max_total_time=300 -timeout=10
```

To add a seed, drop the raw input bytes into `fuzz/corpus/<target>/`
under a descriptive name and commit it with the motivating change.

Exit criterion: sustained nightly/manual runs with zero crashes, with the
committed corpus growing as runs discover inputs. A crash input is
minimized, committed under `fuzz/corpus/<target>/`, and becomes a
regression test in the engine before the fix is called done; the crash
itself is never committed under `fuzz/artifacts/` (that directory, like
`fuzz/target/` and `fuzz/coverage/`, is gitignored).

## Mutation testing (nightly / manual)

The `mutation` job runs [cargo-mutants](https://mutants.rs/) over the
safety-critical eligibility matcher only:
`crates/eligibility/src/matcher.rs` in `browspriv-eligibility`, selected by
`examine_globs` in `.cargo/mutants.toml` (the tool's default config
location). Scope rationale, outcome vocabulary and the survivor-triage
policy are in [MUTATION.md](MUTATION.md). Like `fuzz` and `nightly` it never
runs on push or pull request - its condition is
`schedule || workflow_dispatch` - so PRs stay fast, and a red nightly
mutation run is a test gap to close, not a merge blocker to re-run.

Each run is sharded and bounded: four parallel matrix shards (`0` to `3`,
0-based `k/n` per https://mutants.rs/shards.html) each run
`cargo mutants --no-shuffle --shard <k>/4 --baseline=skip --timeout 20`.
`--no-shuffle` keeps mutant discovery order identical across runners so the
slices agree and survivors are stable to triage; `--timeout 20` is the
explicit 20-second per-mutant test bound (timeout multipliers do not apply
when the baseline is skipped, https://mutants.rs/baseline.html). Because
`--baseline=skip` skips cargo-mutants' own unmutated check, every shard
first proves the baseline green with `cargo test -p browspriv-eligibility`.
The per-shard job timeout is 30 minutes; survivor counts and runtimes from
the first dispatch are recorded in [MUTATION.md](MUTATION.md).

The gate is strict in v1: cargo-mutants exits `2` when mutants are missed,
`3` on timeouts and `70` on internal errors (full table:
https://mutants.rs/exit-codes.html), and the job does not swallow that -
a surviving mutant fails its shard and therefore the nightly `ci-status`,
until it is killed by a test or excluded with a documented rationale per
[MUTATION.md](MUTATION.md). Every shard always uploads its `mutants.out/`
as artifact `mutants-eligibility-shard-<k>` (30 days): `caught.txt`,
`missed.txt`, `timeout.txt`, `unviable.txt`, per-mutant `logs/` and
`diff/`, and `outcomes.json` with the summary counts (the per-run score)
and the commands run.

Reproduce locally (installs cargo-mutants once; no nightly toolchain
needed):

```bash
cargo install --locked cargo-mutants
cargo mutants --list # sanity: only crates/eligibility/src/matcher.rs mutants
cargo test -p browspriv-eligibility # the baseline ci-status shard step proves
cargo mutants --no-shuffle --shard 0/4 --baseline=skip --timeout 20
# repeat with 1/4, 2/4, 3/4; read mutants.out/missed.txt and mutants.out/timeout.txt
```

Exit criterion: every shard exits `0` (every viable mutant caught) on
sustained nightly/manual runs, with any remaining survivor carrying a
documented-equivalent exclusion in `.cargo/mutants.toml` per
[MUTATION.md](MUTATION.md).

## Reproduce locally

Run from the repository root (`/root/projects/trialscope` in WSL2). Each block
is one command chain that mirrors the job; install the tooling once if needed.

```bash
# rust - stable leg (fmt, clippy, debug tests, release tests, docs)
cargo fmt --all -- --check \
  && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo test --workspace \
  && cargo test --workspace --release \
  && RUSTDOCFLAGS="-D warnings -A rustdoc::private_intra_doc_links -A rustdoc::redundant_explicit_links" cargo doc --workspace --no-deps

# rust - MSRV leg (the version is rust-version in Cargo.toml)
rustup toolchain install 1.100 --profile minimal && cargo +1.100 test --workspace

# rust-audit (installs the scanners once)
cargo install cargo-audit cargo-deny --locked && cargo audit && cargo deny check licenses bans

# python (pip-audit is not in .venv by default: .venv/bin/pip install pip-audit)
.venv/bin/ruff check python \
  && .venv/bin/ruff format --check python \
  && .venv/bin/python -m pytest python -q \
  && .venv/bin/pip-audit -r python/requirements.txt

# web
cd web && npm ci && npm run lint && npm run test && npm run build && npm audit --omit=dev --audit-level=high

# docs
grep -rlI --include='*.md' --exclude-dir=.git $'\r' . ; grep -rnE '[[:space:]]+$' docs --include='*.md' ; bash scripts/ci_md_links.sh

# security
bash scripts/ci_secret_scan.sh

# storage
bash scripts/disk_check.sh

# gates - relevance/latency (full recipe: docs/benchmarks/ci-fixture.md), then the storage gate
mkdir -p target/gates/runs target/gates/metrics && cargo build --release -p browspriv-tools --bin beir_eval \
  && for name in nfcorpus scifact; do ./target/release/beir_eval --corpus "fixtures/judged/$name/corpus.jsonl" --queries "fixtures/judged/$name/queries.jsonl" --out "target/gates/runs/$name.run" --k1 0.9 --b 0.4 --hits 1000 --analysis porter; PYTHONPATH=python .venv/bin/python -m eval.cli --run "target/gates/runs/$name.run" --qrels "fixtures/judged/$name/qrels.tsv" --qrels-format beir --metrics ndcg@10; done \
  && bash scripts/disk_check.sh

# gates - property slice
cargo test --release -p browspriv-engine random_cases_match_the_exhaustive_scorer

# gates - server smoke test (needs data/indexes/v2 and data/parsed/v1)
cargo build --release -p browspriv-server && ./target/release/browspriv-server --addr 127.0.0.1:18080 & sleep 2; curl -fsS http://127.0.0.1:18080/healthz; curl -fsS http://127.0.0.1:18080/api/v1/stats; kill %1

# nightly (needs data/judged/beir/*.zip and data/parsed/v1)
PYTHON=python3 bash scripts/make_fixture.sh && git diff --exit-code -- fixtures/judged \
  && cargo test --release -p browspriv-engine hundred_thousand_queries_match_the_exhaustive_scorer -- --ignored
```

## Decisions and known gaps

- **Action pins** are kept at major tags (`actions/checkout@v7`,
  `actions/setup-python@v7`, `actions/upload-artifact@v7`, ...). Commit
  SHA pins would be stricter but can only be resolved with network access; pin
  the SHA when the workflow next changes.
- **MSRV** is read from `Cargo.toml` at run time (`rust-version = "1.100"`), and
  the matrix leg selects it with `cargo +<version>` - rustup's highest-
  precedence override, above `rust-toolchain.toml`.
- **mypy is not enforced yet**: a trial run reports 78 errors in the existing
  Python code, far above the "add it only if it is quiet" bar. Revisit when the
  count is near zero; the workflow prints this reminder instead of running it.
- **rustdoc** runs with `-D warnings`, but two pre-existing warning classes are
  allowed: `rustdoc::private_intra_doc_links` and
  `rustdoc::redundant_explicit_links`. Remove each `-A` once its warnings are
  fixed.
- **cargo-audit and cargo-deny** are installed from crates.io with `--locked`
  rather than pulled from a third-party action or a downloaded binary: slower,
  but there is nothing that can drift or be compromised between runs.
- **cargo-mutants is the one exception**: the `mutation` job installs it via
  `taiki-e/install-action@v2` (a prebuilt binary from the cargo-mutants GitHub
  release), which is upstream's recommended CI install
  (https://mutants.rs/ci.html) and avoids compiling from source on each of
  the four shard runners. Revisit if first runs show the download is the
  slow or flaky part; the fallback is `cargo install --locked cargo-mutants`.
- **npm audit** blocks on production dependencies only; the full-tree audit is
  a warning while the remaining advisories are dev-only build/test tooling.
- **nightly** needs a runner with `data/` (it is gitignored). On GitHub-hosted
  runners both steps skip; reproduce it locally with the command above.
- **pip-audit exception (time-boxed, 2026-12-28)**: `lightgbm 4.7.0` is
  flagged by CVE-2026-92786 (out-of-bounds write when parsing a crafted text
  model during SHAP prediction). No fixed release exists yet: 4.7.0 is the
  latest on PyPI and OSV lists every version through 4.7.0 as affected. The
  workflow passes `--ignore-vuln CVE-2026-92786` to keep the job green; remove
  it and bump `python/ranker/requirements.txt` once a fixed lightgbm ships.
- **relevance scoring needs no numpy (2026-12-29)**: the gates job installs
  only zstandard; `python -m eval.cli --metrics ndcg@10` is stdlib-only (the
  `--significance` path imports numpy lazily). The eval step runs with
  `pipefail`, and `eval_gate.py` fails closed if a baseline collection lacks
  `ndcg@10` instead of skipping the relevance gate.
- **Release workflow**: `.github/workflows/release.yml` is separate from CI.
  A `v*` tag push builds the server, generates CycloneDX SBOMs (Rust, Node,
  Python), attests the assets, and opens a draft GitHub Release; a manual
  `workflow_dispatch` is a dry run that only uploads artifacts. See
  [RELEASING.md](RELEASING.md).
