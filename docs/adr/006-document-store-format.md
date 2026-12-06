# ADR 006: Document store format

- Status: Accepted (CP3)
- Related: PRD v1.1 sections 7.1 and 11, `docs/logs/CP3.md`, `docs/formats.md`
  section 2, `python/ingest/store.py`, `python/ingest/schema.py`

## Context

Ingestion turns a pinned registry snapshot into the artifact every later stage reads.
PRD 7.1 requires a compressed document store keyed by sequential doc ID with an NCT-ID
lookup table, a manifest with snapshot date, counts, checksums and parser version, a
stats report, byte-identical reruns on the same snapshot, and no silent drops. The
store is read at server startup and on every trial-detail request, so decompression
cost and random lookup both matter, and the whole thing must fit the 2GB parsed-store
ledger line.

## Decision

One directory per store version, `data/parsed/<version>/`, with exactly four files:

| File | Content |
|---|---|
| `docs.jsonl.zst` | zstd-compressed canonical JSONL of the normalized record, one per line, in doc-id order (doc id = 0-based line number), zstd level 10. |
| `nct_index.json.zst` | zstd JSON object mapping NCT id to doc id, sorted keys. |
| `stats.json` | Counts: statuses, phases, top conditions, missing-field rates, malformed/duplicate counts, text-length maxima. |
| `manifest.json` | Format/schema/parser versions, snapshot date, input file name+bytes+sha256+lines, record counts, per-file bytes/sha256/uncompressed bytes, zstd level. |

Rules: canonical JSON (sorted keys, unescaped unicode), LF line endings, no timestamps
anywhere, and a temp file plus atomic rename per output file. The record is a plain
TypedDict of JSON types (`SCHEMA_VERSION = "1.0.0"`) - exactly the stored shape, with no
serialization layer. Text fields are capped at 1,000,000 chars and truncations are
counted, never dropped silently.

## Measured

9,000 studies, zstd level 10, 7.13 s wall (~1,262 studies/s), Python 3.12.3,
zstandard 0.26.0:

| File | Bytes | Uncompressed |
|---|---:|---:|
| `docs.jsonl.zst` | 13,511,589 (12.9 MiB) | 63,875,634 |
| `nct_index.json.zst` | 50,118 | 169,891 |
| `stats.json` | 2,702 | 2,702 |
| `manifest.json` | 851 | 851 |

Compression ratio 4.73x. A second CLI run produced identical sha256 for all four
files. 9,000 parsed, 0 malformed, 0 invalid UTF-8, 0 duplicates, 0 truncated fields.

## Alternatives

- **Raw JSONL passthrough**: 64MB per sample and no checksum trail; rejected.
- **SQLite or another embedded DB**: mutable, adds a dependency, and deterministic
  byte-identical outputs are harder to guarantee; rejected for an append-only artifact.
- **One file per record**: inode overhead and no streaming order; rejected.
- **CBOR/MessagePack**: smaller/faster, but couples the format to a schema library and
  loses human debuggability; JSONL plus zstd was enough.
- **zstd level 3**: faster ingest, larger store; level 10 is the chosen size/speed point
  and is recorded in the manifest so a store is reproducible.

## Consequences

- The server streams the whole store into memory at startup (121.6 MiB RSS at CP13),
  which is acceptable at Tier 1 but grows with the corpus.
- Doc ids are line positions: appending a record is safe, reordering is not.
- Trial detail re-parses the stored JSON line; there is no per-record offset index.
- Determinism depends on the same `zstandard` library version producing the same
  compressed bytes; the manifest pins the level but not the library version.
