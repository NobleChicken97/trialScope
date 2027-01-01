# Runbook: rebuild the index

Owner checkpoint: CP12 (manual pipeline, PRD 15.4). The on-disk format was
frozen at CP6, so a format change needs a version bump, not a rebuild.

Run from the repository root in WSL. Each stage writes a versioned directory
and a manifest; never overwrite a published version.

## 1. Inputs

- Parsed store: `data/parsed/vN` (refresh it first with
  `docs/runbooks/refresh-snapshot.md` if the snapshot changed).
- Eligibility rules: `data/eligibility/vN` (same refresh).

## 2. Build

```sh
cargo run --release -p browspriv-indexer --bin build_index -- \
  --store data/parsed/v1 --out data/indexes/v2
```

Tune `--memory-postings N` only when the builder flushes too many segments;
record the value in the manifest review.

> Reproducing the pinned demo build (into `data/repro/`, publishing nothing)
> is one command: `make reproduce` — see
> [../REPRODUCIBILITY.md](../REPRODUCIBILITY.md). This runbook remains the
> flow for publishing a new versioned index.

## 3. Validate before publishing

```sh
# Manifest counts, per-file CRC-32 and field statistics:
cat data/indexes/v2/index.manifest.txt
# CI relevance gate (fixture nDCG must not drop more than 2% relative):
cargo test
```

Compare the document count with `data/parsed/v1/manifest.json` and the term
count with the previous index manifest. A mismatch means stop.

## 4. Publish to the artifacts bucket

```sh
aws s3 sync data/indexes/v2 \
  s3://browspriv-<ACCOUNT_ID>-staging-artifacts/indexes/v2 --region ap-south-1
```

## 5. Flip and smoke test

On staging, point the server at the new version and restart (see
`docs/runbooks/rollback.md` for the pointer layout), then:

```sh
curl -fsS http://127.0.0.1:8080/api/v1/stats
curl -fsS "http://127.0.0.1:8080/api/v1/search?q=diabetes&k=3"
```

## 6. Promote

Repeat the upload for the prod artifacts bucket, flip the pointer, smoke test,
and keep the previous version on disk until the next release.
