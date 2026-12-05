# CP3 log - ingestion pipeline v1

Started: 2026-12-06. Ingested the 10k-study API sample (9000 studies).

## Done and verified

- `python/ingest/schema.py` - normalized trial record (TypedDict) per PRD section 11:
  NCT ID, titles, summary, description, conditions, keywords, interventions (type+name),
  arms, outcomes, structured eligibility (min/max age in days, sex, healthy volunteers),
  eligibility text, phase, status, study type, countries, start/completion/last-update
  dates, enrollment, MeSH conditions and interventions, snapshot date, content hash.
  Schema version 1.0.0, parser version 1.0.0, documented text-field cap 1,000,000 chars.
- `python/ingest/parse.py` - streaming parser over API v2 study JSONL. Tolerates every
  missing module/field, keeps partial dates at their precision (`YYYY`, `YYYY-MM`,
  `YYYY-MM-DD`), rejects impossible dates, converts age strings (years/months/weeks/
  days/hours/minutes) to days, handles unicode losslessly, caps only absurdly long
  fields (counted), and counts every skip: malformed JSON, invalid UTF-8, non-object
  records, missing NCT ID, duplicate NCT ID. No record is ever dropped silently.
- `python/ingest/store.py` - deterministic store: `docs.jsonl.zst` (canonical JSONL,
  sequential doc IDs in input order), `nct_index.json.zst` (NCT ID -> doc ID, sorted
  keys), `stats.json` (status/phase/top-20 conditions/missing-field rates/max text
  lengths/parse counters), `manifest.json` (format/schema/parser versions, snapshot
  date, input file name+bytes+sha256+lines, record counts, per-file bytes/sha256/
  uncompressed bytes, zstd level). No timestamps anywhere; all JSON canonical
  (sorted keys, unescaped unicode); LF line endings; temp file + atomic rename per file.
- `python/ingest/cli.py` - `python -m ingest.cli --input ... --out ... --snapshot ...`
  with optional `--zstd-level` (default 10) and `--max-field-chars`.
- `python/tests/test_ingest.py` - 24 tests with hand-built tricky records: missing
  modules, partial and impossible dates, age units, unicode (Greek, Chinese),
  100k-char eligibility text kept and cap-truncation counted, empty conditions,
  malformed JSON line, invalid UTF-8 line, blank line, non-object record, missing
  and duplicate NCT IDs, content-hash stability, store layout/manifest/lookup,
  stats report, unicode round-trip through zstd, byte-identical rerun, CLI end to end
  and argument validation.

## Measured numbers

Input: `data/raw/sample-10000.jsonl`, 158,641,667 bytes, 9000 lines,
sha256 `79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173`.

CLI run: `.venv/bin/python` 3.12.3, zstandard 0.26.0, zstd level 10,
`--snapshot 2026-12-06`, 7.13 s wall (includes input sha256 + compression),
about 1262 studies/s.

Records: 9000 parsed, 0 malformed JSON, 0 invalid UTF-8, 0 non-object,
0 missing NCT ID, 0 duplicate NCT ID, 0 blank lines, 0 truncated fields,
0 invalid dates, 0 invalid ages.

Store sizes:

| File | Bytes | Uncompressed | sha256 |
|---|---|---|---|
| docs.jsonl.zst | 13,511,589 (12.9 MiB) | 63,875,634 | 079683bb566b8efdfdeb51cfb178083b274039390dbc35f3d1e02d501d98bec7 |
| nct_index.json.zst | 50,118 (48.9 KiB) | 169,891 | 20e579c253bf7e2cb3cca31893965cf5a2601823249bfcca5c9f4bff9e8a76ab |
| stats.json | 2,702 | 2,702 | d7eaeefb7e3e15f0bd454d6f5cc8f5e7cf26fa765d244a4decdba92960f2f3a2 |
| manifest.json | 851 | 851 | cdd335d09a9d99e01f2b683a2afe9fa1f73c60a001f916e43fc9e8fe229da5a7 |

docs compression ratio: 63,875,634 / 13,511,589 = 4.73x.

Byte-identical rerun: a second CLI run into `/tmp/trialscope-rerun` produced the
same sha256 for all four files (listed above) - the CP3 reproducibility bar passes.

Status distribution (9000): COMPLETED 5039, UNKNOWN 1459, RECRUITING 894,
TERMINATED 476, NOT_YET_RECRUITING 443, ACTIVE_NOT_RECRUITING 345, WITHDRAWN 221,
ENROLLING_BY_INVITATION 69, SUSPENDED 28, WITHHELD 16, NO_LONGER_AVAILABLE 5,
APPROVED_FOR_MARKETING 3, TEMPORARILY_NOT_AVAILABLE 1, AVAILABLE 1.

Phase distribution: NA 3561, MISSING 2131, PHASE2 1003, PHASE1 693, PHASE3 603,
PHASE4 533, PHASE1,PHASE2 247, PHASE2,PHASE3 123, EARLY_PHASE1 106.

Top conditions (first 10 of the 20 in stats.json): Healthy 166, Breast Cancer 140,
Obesity 91, Pain 73, Depression 69, Stroke 69, Hypertension 66, Anxiety 63,
Heart Failure 62, Cancer 58.

Max text lengths: detailed description 32,015; eligibility text 14,667; brief summary 5,008.

Missing-field rates (missing count / rate over 9000):

| Field | Missing | Rate |
|---|---|---|
| mesh_interventions | 4851 | 0.5390 |
| max_age | 4220 | 0.4689 |
| keywords | 3352 | 0.3724 |
| description | 2971 | 0.3301 |
| phase | 2131 | 0.2368 |
| mesh_conditions | 1960 | 0.2178 |
| arms | 1086 | 0.1207 |
| countries | 925 | 0.1028 |
| interventions | 890 | 0.0989 |
| min_age | 587 | 0.0652 |
| healthy_volunteers | 217 | 0.0241 |
| outcomes | 231 | 0.0257 |
| completion_date | 235 | 0.0261 |
| official_title | 144 | 0.0160 |
| enrollment | 101 | 0.0112 |
| start_date | 72 | 0.0080 |
| sex | 25 | 0.0028 |
| conditions | 17 | 0.0019 |
| eligibility_text | 16 | 0.0018 |
| summary | 16 | 0.0018 |
| study_type | 16 | 0.0018 |
| brief_title | 0 | 0.0 |
| status | 0 | 0.0 |
| last_update_date | 0 | 0.0 |

(The table is sorted by rate; stats.json keeps the canonical field order.)

## Tests

`PYTHONPATH=python .venv/bin/python -m pytest python/tests` ->
`24 passed in 0.14s`. `ruff check python/ingest python/tests/test_ingest.py` ->
`All checks passed!`.

## How to run

From the repository root:

```sh
PYTHONPATH=python .venv/bin/python -m ingest.cli \
    --input data/raw/sample-10000.jsonl \
    --out data/parsed/v1 \
    --snapshot 2026-12-06
```

Tests and lint:

```sh
PYTHONPATH=python .venv/bin/python -m pytest python/tests
.venv/bin/ruff check python/ingest python/tests/test_ingest.py
```

## Decisions

- Record is a TypedDict of plain JSON types: it is exactly the stored JSONL shape and
  needs no (de)serialization layer.
- Ages are stored in whole days (PRD attribute columns are in days); factor table
  365.25 d/year, 30.4375 d/month, 7 d/week, 1 d/day, 1/24 d/hour, 1/1440 d/minute,
  half-up rounding. Raw age strings are not kept in the record.
- Dates keep registry precision as strings (`YYYY[-MM[-DD]]`); downstream code parses
  them for attribute columns and recency features.
- `content_hash` is sha256 over canonical JSON excluding `content_hash` and
  `snapshot_date`, so it identifies study content, not the snapshot.
- `phase` is the comma-joined registry phase list in registry order (`"PHASE1,PHASE2"`),
  `None` when absent; status and study type are uppercased.
- Countries are sorted unique registry country names (PRD: country and city only;
  city is not in the v1 record).
- Text cap is 1,000,000 chars per field - far above the observed maxima (32k), it only
  guards pathological input, and truncations are counted.
- zstd level 10 is the default size/speed point and is recorded in the manifest so a
  store is reproducible; determinism relies on the same zstandard version.

## Known limits / next

- The full registry snapshot is still blocked by the 16GB storage ledger (see CP1);
  this pipeline has only been run on the 9000-study sample.
- `docs/formats.md` (PRD section 11 deliverable) is not written yet; the record schema
  is documented in `python/ingest/schema.py` for now.
- Deduplication is exact NCT-ID only (per PRD); near-duplicate protocol families are
  a later optional grouping feature, not deletion.
- Recruiting/recency features are derived downstream from `status`, `start_date` and
  `last_update_date`; nothing is dropped by status.
