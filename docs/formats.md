# Data formats

Version: 0.2 (draft). Trial schema + document store are implemented; the segment
layout is a draft to be frozen at checkpoint 6 (PRD section 7.3).

Conventions: little-endian everywhere; text is UTF-8; versions are strings
`MAJOR.MINOR.PATCH`; any reader must refuse unknown versions rather than guess.

## 1. Normalized trial record (v1, implemented)

Source of truth: `python/ingest/schema.py` (`SCHEMA_VERSION = "1.0.0"`).
One JSON object per study, one per line.

| Field | Type | Notes |
|---|---|---|
| nct_id | string | Registry key (NCT...). |
| brief_title, official_title | string \| null | |
| summary, description | string \| null | Registry brief summary and detailed description. |
| conditions | string[] | Never null. |
| keywords | string[] | |
| interventions | {type: string\|null, name: string}[] | |
| arms | {label, type, description, intervention_names}[] | |
| outcomes | {kind: "primary"\|"secondary", measure, description, time_frame}[] | |
| min_age, max_age | int \| null | Whole days (365.25 d/year, half-up). |
| sex | string \| null | Registry values (ALL/FEMALE/MALE/...). |
| healthy_volunteers | bool \| null | |
| eligibility_text | string \| null | Free-text inclusion/exclusion criteria. |
| phase | string \| null | Comma-joined registry phase codes, e.g. `PHASE1,PHASE2`. |
| status | string \| null | Registry overall status. |
| study_type | string \| null | |
| countries | string[] | Country-level locations. |
| start_date, completion_date, last_update_date | string \| null | Partial ISO 8601: YYYY, YYYY-MM or YYYY-MM-DD. |
| enrollment | int \| null | |
| mesh_conditions, mesh_interventions | {id: string\|null, term: string}[] | From derivedSection. |
| snapshot_date | string | YYYY-MM-DD of the registry snapshot. |
| content_hash | string | sha256 of the canonical record minus content_hash/snapshot_date. |

Caps and counting: any single text field is capped at `MAX_FIELD_CHARS`
(1,000,000); truncations and malformed lines are counted in the stats report,
never dropped silently.

## 2. Document store (v1, implemented)

Directory `data/parsed/<version>/`:

| File | Content |
|---|---|
| docs.jsonl.zst | zstd-compressed JSONL of TrialRecord, one per line, in doc-id order (doc id = 0-based line number). |
| nct_index.json.zst | zstd JSON object mapping NCT id -> doc id (sorted keys). |
| stats.json | Counts: statuses, phases, top conditions, missing-field rates, malformed/duplicate counts. |
| manifest.json | Snapshot date, record counts, per-file sha256, parser version, zstd level (10). |

Properties: no timestamps anywhere, so reruns on the same input are byte-identical
(verified at CP3: 4/4 files identical). Measured on the 9,000-study sample:
12.9 MiB compressed from 63.9 MiB raw (4.73x).

## 3. Attribute columns (planned, checkpoint 5)

Fixed-width arrays indexed by doc id, stored beside the inverted index (not as
posting lists) so filters evaluate in a tight loop:
age_min_days u32, age_max_days u32 (0xFFFFFFFF = absent), sex u8, status u8,
phase u16, start_date_days i32 (days since epoch, 0 = absent), enrollment u32.

## 4. Posting list encoding (v1, in progress)

See `crates/indexer/src/postings.rs`: VByte (LEB128) integers; strictly
increasing doc ids as deltas interleaved with term frequency; the first delta is
`doc_id + 1` (delta from the virtual doc id -1), so doc id 0 is representable and
a zero delta is always invalid; 128-posting blocks with a block index (first doc
id, byte offset, max-score slot reserved for Block-Max WAND). Decoders must
reject truncated, non-monotonic or zero-delta input with an error, never panic.
The exact byte layout is frozen together with the segment format at checkpoint 6.

## 5. Segment layout (draft, freeze at checkpoint 6)

```
[header]   magic "BPVS", format version, flags, doc count, checksum
[dictionary]  term -> (posting offset, posting length, doc frequency) sorted by term bytes
[postings]    blocks of encoded posting lists (section 4)
[block meta]  per-block first doc id + max score (Block-Max WAND)
[field lens]  per doc, per field length tables + per-field averages (BM25F)
[attributes]  columnar arrays (section 3)
[positions]   optional, per-field token positions (phrase queries)
[footer]      offsets of each section, total checksum
```

Rules: one immutable directory per index version; the active version is a
pointer file; readers mmap segments read-only; a corrupted checksum is a hard
error.
