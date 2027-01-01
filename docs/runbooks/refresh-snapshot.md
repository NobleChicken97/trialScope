# Runbook: refresh the registry snapshot

Owner checkpoint: CP3 (ingestion) for the parse; publishing is CP12. The first
snapshot was pinned at CP1 with its date and checksum.

A snapshot is immutable once pinned: download into a new file, keep the old
one, and record date plus SHA-256 in the manifest.

## 1. Fetch

Bulk snapshot (the authoritative source):

```sh
scripts/fetch_registry.sh 2026-12-06   # writes data/raw/ctg-studies-<date>.json.zip + .sha256
```

Bounded sample (used until the bulk zip fits the storage ledger):

```sh
python3 scripts/fetch_registry_sample.py --limit 10000 --out data/raw/sample-10000.jsonl \
  --expected-count 9000 \
  --expected-sha256 79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173
```

The expected flags fail closed if a fetch drifts from the pin; then place
the maintainer-archived `sample-10000.jsonl` instead (see
[../REPRODUCIBILITY.md](../REPRODUCIBILITY.md)).

The bulk download is a zip of JSON study files; converting it into the JSONL
the parser reads is part of the CP3 ingestion work. Until that converter
exists, use the sample fetcher.

## 2. Parse into a new store version

```sh
PYTHONPATH=python .venv/bin/python -m ingest.cli \
  --input data/raw/sample-10000.jsonl \
  --out data/parsed/v2 \
  --snapshot 2026-12-06
```

## 3. Eligibility rules

```sh
PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli \
  --input data/parsed/v2 --out data/eligibility/v2
```

## 4. Rebuild and publish

Follow `docs/runbooks/rebuild-index.md` with the new store and rules
directories, then update the server environment
(`BROWS_PRIV_INDEX_DIR`, `BROWS_PRIV_STORE_DIR`, `BROWS_PRIV_RULES_DIR`) and
restart it.

## 5. Storage hygiene

```sh
bash scripts/disk_check.sh
```

The 16GB ledger is a hard cap (PRD 4.2): archive or delete the raw download
after parsing, and keep only the active index version.
