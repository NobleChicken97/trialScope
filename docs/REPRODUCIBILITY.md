# Reproducibility: one-command demo rebuild

Rebuild the demo data artifacts (parsed store, eligibility rules, search index) from the pinned
raw sample and verify every output byte-for-byte:

```sh
make reproduce
cd data/repro && sha256sum -c SHA256SUMS
```

`make reproduce` runs `bash scripts/reproduce.sh` (options `--raw`, `--out`, `--snapshot`,
`--skip-verify`; pass-through via `make reproduce ARGS="..."`). It refuses a non-empty `--out`,
verifies the raw checksum first, and writes only under `data/repro/` (gitignored) — never over
the published versioned directories. [reproduction.md](reproduction.md) keeps the manual
stage-by-stage and benchmark flows.

## Environment pins

| Component | Pin |
|---|---|
| Platform | WSL2 Ubuntu, repository in the Linux filesystem |
| Rust | 1.100.1 pinned by `rust-toolchain.toml`; build uses `--locked` against committed `Cargo.lock` |
| Python | 3.12 (`pyproject.toml` requires >= 3.12; recorded runs used 3.12.3) in `.venv` |
| zstandard (Python) | `zstandard==0.26.0` pinned in `python/requirements.txt`; both zstd writers use level 10 |
| Node | Not needed for the data pipeline (web/QA only; CI uses Node 22, see [runbooks/local-testing.md](runbooks/local-testing.md)) |
| Java | Not needed (Lucene baseline only, reproduction.md section 7) |

pytest/ruff are test/lint-only and installed unpinned by CI; the pipeline needs only Python + zstandard.

## Pinned input

- Source: ClinicalTrials.gov API v2 (`https://clinicaltrials.gov/api/v2/studies`) via
  `scripts/fetch_registry_sample.py`; snapshot date in the ingest manifest: `2026-12-06`.
- File: `data/raw/sample-10000.jsonl` — 9,000 studies, 158,641,667 bytes. SHA-256:
  `79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173` (also in [logs/CP3.md](logs/CP3.md)).

The raw file is not committed (`data/` is gitignored) and CT.gov terms are still "to review"
before redistribution — see [../ATTRIBUTION](../ATTRIBUTION). Fetch it fail-closed, or place the
maintainer-archived copy at that path (the live API may have drifted from the pin):

```sh
python3 scripts/fetch_registry_sample.py --limit 10000 --out data/raw/sample-10000.jsonl \
  --expected-count 9000 \
  --expected-sha256 79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173
```

## What the command does

1. Ingest: `PYTHONPATH=python .venv/bin/python -m ingest.cli --input data/raw/sample-10000.jsonl --out data/repro/parsed --snapshot 2026-12-06`
2. Eligibility: `PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli --input data/repro/parsed --out data/repro/eligibility` (parser 2.1.0; no `--snapshot`/`--version` flag — the version lands in the manifest)
3. Index: `cargo run --release --locked -p browspriv-indexer --bin build_index -- --store data/repro/parsed --out data/repro/index --memory-postings 8000000`
4. Writes `data/repro/SHA256SUMS` over every output file (paths relative to `data/repro/`),
   self-verifies it, and prints counts from the three manifests.

Output: `parsed/` + `eligibility/` + `index/` (11 files, ~40 MB) plus `SHA256SUMS`.

## Expected results (commit f853f73, v1.17.0, measured 2027-01-01)

Wall time ~200 s on the recording machine (two runs: 200 s, 203 s, including the raw checksum;
eligibility parsing dominates). The script prints git HEAD/dirty flag and toolchain versions per run.

| Artifact | Counts | SHA-256 |
|---|---|---|
| `parsed/docs.jsonl.zst` | 9,000 records | `a2751d17146a59d9ae8e6f96da5fe7831d0343a0133b67014012372c9a8932ee` |
| `parsed/manifest.json` | ingest parser/schema 1.2.0, zstd level 10 | `32d970825e074c3cbcab2f7ec138df31df9c8702ff91150c8281b8d66f863fa6` |
| `eligibility/rules.jsonl.zst` | 8,984 rule sets, 133,879 criteria | `8c77cea8553ecb928508c12cf11626a6a97a362eacdef36d3cddcf35f74b62df` |
| `eligibility/manifest.json` | parser 2.1.0; 8,984 with text / 16 without | `2faa3c2a550c9665390d4c660145438a1bc1e7061c845c3bf428f61db3f3d9b1` |
| `index/segments/seg-000000/segment.bpvs` | `index_version=v3`, 1 segment, positions on | `623e4751c2b7ee87329095a15f3f58d2e3640f9e967f67447dd1f9878635d993` |
| `index/index.manifest.txt` | doc_count=9000, term_count=190357, posting_count=2844851, memory_postings=8000000 | `4feaa9a1ae24f7d4902a243dc004d97014f057af8fe6c9783c60a0f5b54d4b92` |
| `index/attributes.bpat` | 9,000 documents | `17daf6145fb51d338ac060136d5fa622465aed48260fe8422b58b74287176a5f` |

Remaining files (nct index, stats, segment/attributes manifests) are covered by `SHA256SUMS` only.
The reproduce parsed manifest/store, rules, segment and attributes are byte-identical to the
published `data/parsed/v1`, `data/eligibility/v3` and `data/indexes/v2` on disk.

## Determinism notes

- Re-running into a fresh `data/repro` at the same commit is byte-identical: verified 2027-01-01
  with two builds and an empty `diff -r` between them (`sha256sum -c` OK on both).
- Path-sensitive fields: eligibility manifest `input.file = "data/repro/parsed/docs.jsonl.zst"`
  and index manifest `store=data/repro/parsed` — expected hashes belong to the default relative
  layout (no `./`, no absolute `--out`). The ingest manifest stores only the raw basename, so the
  parsed stage is path-independent and identical to published `data/parsed/v1`.
- Compression depends on the pinned `zstandard` 0.26.0 (level 10 writers): the on-disk
  `data/eligibility/v3` manifest records an older compressed `docs.jsonl.zst` (13,511,589 bytes
  vs today's 14,558,649) yet the resulting `rules.jsonl.zst` is byte-identical — decompressed
  records match, compressed framing differs.
- The index builder is deterministic by test (`two_builds_are_byte_identical`,
  `crates/indexer/tests/index_build.rs`).

## Fresh-clone walkthrough

```sh
git clone <repo> trialscope && cd trialscope   # WSL2, Linux filesystem; Rust 1.100.1 per rust-toolchain.toml
python3 -m venv .venv
.venv/bin/pip install -r python/requirements.txt   # pipeline needs zstandard==0.26.0
mkdir -p data/raw   # place sample-10000.jsonl here (fetch above, or maintainer archive)
make reproduce
cd data/repro && sha256sum -c SHA256SUMS
```

## Not covered

- Second architecture/OS (e.g. ARM, macOS): unverified — only WSL2 x86_64 Linux is recorded above.
- CI does not run `make reproduce` (needs the uncommitted 152 MB raw file); it gates on the
  committed 2,059-document `fixtures/` store instead.
- Release-binary provenance (SBOMs, attestations) is separate: [RELEASING.md](RELEASING.md).
  For publishing new versioned data instead of reproducing the demo, see
  [runbooks/refresh-snapshot.md](runbooks/refresh-snapshot.md) and
  [runbooks/rebuild-index.md](runbooks/rebuild-index.md).
