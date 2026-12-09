# CP-TRUTH - documentation truth pass

Date: 2026-12-09. Roadmap item 0.5.6, audit debt #7
(`docs/research/AUDIT.md` section 4 item 7, plus the related findings in
sections 2.7-2.9).
Scope was `docs/**` plus the comment in `Cargo.toml`. The infrastructure worker
owns `infra/` and `crates/server`, and `docker/` was outside this brief, so
those files are reported under follow-ups rather than edited.

## Contradictions fixed

| # | Finding | Change | Evidence used |
|---|---|---|---|
| 1 | `docs/limitations.md` said the reranker's scifact gain was +0.0166 and transfer "not measured"; memory was 122-188 MB at 9k and full-registry TBD; p50/p95 under load were TBD; the accessibility audit was TBD; the full registry was blocked by the storage ledger; parser v1 was current | Rewrote the page against the measured record | `docs/logs/CP19-v2.md`, `docs/logs/CP23-registry-scale.md`, `docs/benchmarks/loadtest.md`, `docs/logs/CP25-a11y.md`, `docs/checkpoints.md` (2026-12-09 storage decision), `docs/logs/CP14-16-parser-v2.md` |
| 2 | `docs/about.md` next steps asked to unblock the snapshot (wrong blocker), measure cross-collection transfer (done, negative) and publish the accessibility audit (done); the table still said 39.8% unstructured and gave no TREC status | Rewrote the table from `docs/benchmarks/summary.md` and the next steps from `docs/ROADMAP.md`; safety, independence and attribution text unchanged | `docs/benchmarks/summary.md`, `docs/logs/CP19-v2.md`, `docs/logs/CP23-registry-scale.md`, `docs/logs/CP14-16-parser-v2.md`, `data/judged/trec/README.md`, `docs/ROADMAP.md` |
| 3 | ADR 015 Decision said "repoint, restart" while Consequences and the code use `POST /admin/reload` and `RwLock<Arc<AppState>>`; the hot-swap alternative still said "not implemented" | Aligned Decision, Alternatives and Consequences on the hot swap, with repoint-and-restart kept as the explicit-`--index` fallback | `docs/logs/CP13.md`, `crates/server/src/swap.rs` |
| 4 | ADR 017 said the workflow "has not run on GitHub"; the storage consequence quoted 17.07GB against a 15GB cap | Status and Evidence now state the workflow runs, link the Actions page and the harmful-change run; the gate table is annotated as superseded by 40GB/38GB and the local ledger is stated as 19.48GB | `README.md` (run 47625558081), `docs/CI.md`, `docs/checkpoints.md`, `scripts/disk_check.sh` output |
| 5 | `Cargo.toml:23` claimed SIMD lives in an isolated module with SAFETY comments | Comment now states there is no SIMD module, that BitPacked uses the SIMD-BP128 layout in scalar code, and that the only `unsafe` is the indexer's mmap/madvise and a test-only allocator | `grep` over `crates/`: no `std::arch`, no `target_feature`; `crates/indexer/src/segment_reader.rs`, `crates/server/src/state.rs`, `crates/indexer/src/codec.rs` |
| 6 | `docs/benchmarks/summary.md` labelled the plain-BM25 run "BM25F" | Verified already corrected: the table says "plain BM25, Porter" and the reranker section cites the same run | `docs/benchmarks/summary.md` lines 15-21; `docs/benchmarks/ours-vs-lucene.md` |
| 7 | `docs/runbooks/deploy.md` built the frontend without `VITE_API_BASE`, so a redeploy would call `http://localhost:8080`; it did not show the artifact sync and reload/restart path | Added `VITE_API_BASE= npm run build`, the `browspriv-sync` sequence used by CP12, and the pointer plus `POST /admin/reload` sequence used by the CP13 drill and `refresh_and_swap.sh` | `docs/research/AUDIT.md` section 2.9, `docs/logs/CP18-web.md`, `scripts/deploy_instance_setup.sh`, `docs/logs/CP13.md` |

## What the rewritten pages now say

### limitations.md

- Corpus: 9,000-study sequential API sample (10,000 requested, stopped at an
  API 502) and the 614,857-study registry total; the 40GB cap removed the disk
  block, while the measured memory floor (~2 GB) still blocks serving the full
  registry (`data/raw/sample-10000.manifest.json`, `docs/logs/CP3.md`,
  `docs/logs/CP23-registry-scale.md`, `docs/checkpoints.md`).
- TREC: `trec-ct-2021` is on disk with documents and 35,832 judgments; the
  README catalogues four more collections whose directories are absent, and
  none is evaluated yet; the exact measuring command is named
  (`data/judged/trec/README.md`).
- Retrieval: Lucene gap -3.9%/-1.3% with Porter and -8.1%/-5.3% without it; the
  headline run is plain BM25, not the served BM25F, and the offline scorer is
  not the server's segment scorer (`docs/benchmarks/ours-vs-lucene.md`,
  `docs/logs/CP8b.md`).
- Reranker: scifact +0.0339 ± 0.0266 (t = 2.85), nfcorpus no gain, transfer
  negative in both directions (`docs/logs/CP19-v2.md`).
- Eligibility: LLM-proxy labels, not hand labels; 11.8% unstructured at parser
  v2 (39.8% at v1); slot recall and in-sample ECE stated exactly
  (`docs/logs/CP14-16-parser-v2.md`, `docs/logs/CP14-16.md`).
- Serving: positions on four fields only, latency and memory tables,
  100k-study latency, single node, unauthenticated public read API
  (`docs/logs/CP7.md`, `docs/logs/CP8.md`,
  `docs/benchmarks/loadtest.md`, `docs/logs/CP23-registry-scale.md`,
  `docs/logs/CP12.md`, `docs/logs/CP13.md`).
- Benchmarks: WSL2 laptop caveat, loopback load tests, monthly cost TBD with
  the measuring source named (`docs/benchmarks/summary.md`,
  `docs/benchmarks/loadtest.md`).
- Product: not a medical device; accessibility is 0 axe violations plus manual
  review, not a full WCAG audit; no demo video (`docs/logs/CP25-a11y.md`,
  `docs/checkpoints.md`).

### about.md

The measured table now matches `docs/benchmarks/summary.md`: 9,000-study
sample, TREC status, plain-BM25 label, reranker CV and negative transfer,
latency, 102/469 MB memory with both full-registry fits, index size, and
11.8% unstructured with LLM-proxy labels. The next steps now track
`docs/ROADMAP.md`: full-registry build and memory work (0.2, 4.1), TREC
evaluation (0.3), hand-labelled eligibility (1.3/1.4 and 3.x), one scorer
(0.5.2), field-weight tuning with confidence intervals (Waves 1-2), and the
remaining credibility-sprint infra items (0.5.3-0.5.5). The completed items
(TREC access, transfer, accessibility audit) are gone.

## Verification

```text
$ .venv/bin/python scripts/claims_check.py --verbose
headline numbers checked: 30
traceable to docs/logs or docs/benchmarks: 30
untraceable: 0
Every headline number appears in a measured document.
exit=0

$ sh scripts/ci_md_links.sh
ci_md_links: OK - 75 Markdown file(s) scanned, every relative link resolves
exit=0

$ grep -rlI --include='*.md' --exclude-dir=.git $'\r' docs README.md
(no output)

$ grep -rnE '[[:space:]]+$' <changed files>
(no output)
```

I also re-ran the numeric-token check over `docs/limitations.md` and
`docs/about.md` against every file under `docs/logs/` and `docs/benchmarks/`.
The only tokens not found verbatim were structural (dates, roadmap ids) and
percentages derived from a logged rate (`0.118` -> 11.8%), plus the TREC
counts, which come from `data/judged/trec/README.md` and are cited there.

## TBD left in the pages, with the measuring command

- **TREC retrieval and matching numbers**:
  `.venv/bin/python scripts/fetch_trec.py --docs --only <collection>`, then
  `scripts/bench_trec.sh <collection> --significance`.
- **Full-registry RSS, latency and index size**: Roadmap 0.2's full build
  (`scripts/fetch_registry.sh`, then the ingest and `build_index` steps) and a
  rerun of `scripts/loadtest.sh` against that index.
- **Matching false-exclusion**: requires the hand-labelled eligibility fixture
  (Roadmap 1.3/1.4) and then `scripts/eval_gate.py` on it.
- **Monthly cost**: AWS Cost Explorer after a full billing month on the
  deployed stack.

## Follow-ups outside this brief

- `data/judged/trec/README.md` says "What is here" and lists five collections,
  but only `trec-ct-2021/` exists on disk; the other four need
  `scripts/fetch_trec.py --docs --only <name>` before Roadmap 0.1's exit
  criterion ("collections on disk") is met. `data/` is outside the
  `docs/**` scope.
- `docker/prometheus.yml` still says the server does not expose `/metrics` and
  leaves the scrape job commented out; the endpoint exists (`docs/logs/CP21.md`).
- `docker/compose.yaml` and `docker/server.Dockerfile` still default to
  `data/indexes/v1`; the current index is v2 (`data/indexes/CURRENT`).
- `scripts/disk_check.sh` still enforces the old 15GB threshold (measured
  19.48GB) while `docs/checkpoints.md` records a 40GB cap / 38GB CI threshold.
  ADR 017 now states this mismatch; the script needs the new numbers.
- `scripts/claims_check.py` still checks token presence, not a measurement
  result (`docs/research/AUDIT.md` section 2.9 item 10).
- `docs/checkpoints.md` keeps the dated 2026-12-06 storage exception as history;
  its decisions log already records the 40GB cap.

## Unverified

- The latest green CI run id could not be read from this sandbox: the
  unauthenticated GitHub API returns 404 for `NobleChicken97/trialScope` (the
  repository is not visible to the API here). The Actions page named in the
  brief is linked from ADR 017, and the red harmful-change run 47625558081 is
  the one linked from `README.md`; no specific green run id is asserted.
