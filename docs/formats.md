# Data formats

Version: 0.3 (draft). Trial schema, document store, attribute columns and the
segment format (v3, with optional token positions and block statistics) are
implemented.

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

## 4. Posting list encoding (v2, implemented)

See `crates/indexer/src/postings.rs`: VByte (LEB128) integers; strictly
increasing doc ids as deltas; the first delta is `doc_id + 1` (delta from the
virtual doc id -1), so doc id 0 is representable and a zero delta is always
invalid; 128-posting blocks with a block index (first doc id, byte offset,
max tf, min doc length).

The block index stores raw statistics rather than a finished max score,
because a max score depends on query-time parameters (`k1`, `b`, IDF, average
length). A reader computes the block's impact bound with the same BM25 formula
the engine scores with, evaluated at the block's max tf and min doc length.
That dominates every posting in the block: the contribution grows with tf and
shrinks as the length normalization grows, and the normalization grows with
the document length, so the *minimum* length gives the upper bound (a maximum
length would under-estimate). A zero statistic means unknown and has no
bound.

Two posting modes share that frame:

| Mode | Payload per posting |
|---|---|
| frequencies | `doc delta, tf` |
| positions | `doc delta, tf, position delta...` (`tf` position deltas) |

In position mode the positions are token ordinals inside one field (0-based).
The first position is stored absolutely, so position 0 is representable; every
later position is a delta from the previous one and must be at least 1.
Positions are strictly increasing within a document, and phrase matching
requires `pos + 1`, `pos + 2`, ... for the terms in order. The mode is chosen
per term by the dictionary's term flags (section 5), so one segment can carry
positions for title/summary/eligibility terms and frequencies only for the
other fields (PRD decision D7).

Decoders must reject truncated, non-monotonic or zero-delta input (doc ids and
positions) with an error, never panic.

## 5. Segment layout (v3, implemented; v2 readable)

One immutable directory per index version contains `segment.bpvs` and
`manifest.txt`:

```
[header]      16 bytes
  0  magic "BPVS"
  4  format version u32 = 3
  8  flags u32 (bit 0: at least one term carries positions)
 12  document count u32
[dictionary]  per term, sorted by term bytes:
  term length u32, term bytes (UTF-8),
  posting offset u64, posting length u64, doc frequency u32,
  term flags u8 (bit 0: this posting list carries positions)
[postings]    encoded posting lists (section 4), in dictionary order
[block meta]  per 128-posting block: first doc id u32, byte offset u64
              (relative to the term's posting list), max tf u32,
              min doc length u32
[footer]      60 bytes
  0  magic "BPVF"
  4  dictionary offset u64        12  dictionary length u64
 20  postings offset u64          28  postings length u64
 36  block meta offset u64        44  block meta length u64
 52  term count u32               56  CRC-32 of every byte before the footer u32
```

Version 3 replaced the reserved max-score `f32` of each block entry with the
raw `max tf` and `min doc length` (20-byte entries instead of 16). Attribute
columns (section 3) live in a separate file beside the segment, not inside it.
The manifest records `format_version=3`, `flags`, `positions=1|0`, counts,
section sizes and the data CRC-32.

Rules: readers mmap segments read-only; a corrupted checksum is a hard error;
a reader accepts format versions 2 and 3 (v2 entries carry no block
statistics) and refuses v1 and any other version with `UnsupportedVersion`,
and refuses unknown header or term flag bits. The active version is a pointer
file.
