# ADR 007: Index layout (blocks, skip data, attribute columns)

- Status: Accepted (CP5-CP8b); on-disk format frozen at CP6, currently segment format v3
- Related: PRD v1.1 sections 7.3, 7.4 and 11, `docs/formats.md` sections 3-5,
  `docs/logs/CP5.md`, `docs/logs/CP7.md`, `docs/logs/CP8b.md`, `docs/logs/CP13.md`,
  `crates/indexer/src/{segment,postings,attributes,builder,fields}.rs`

## Context

The index must serve BM25F over eight trial fields, exact phrase queries where
positions were measured to matter, attribute filters for the search UI, and
Block-Max WAND, all from immutable files that can be rebuilt deterministically on a
16GB laptop with a build-RAM target under 4GB. PRD 7.3 fixes the ingredients: posting
lists with doc-id deltas, tf and positions per field; separate columnar attribute
arrays indexed by doc ID (not inverted lists); per-field lengths and averages; block
layout with skip data and per-block maxima; external-memory sort-based construction;
and a format freeze at checkpoint 6.

## Decision

- **Unit of storage is an immutable segment directory** (`segment.bpvs` +
  `manifest.txt`) inside a versioned index directory. The external-memory builder
  accumulates postings in `BTreeMap`s and flushes a segment whenever the pending count
  exceeds `memory_postings` (default 2,000,000), so peak memory is bounded by the
  budget, not the corpus.
- **Dictionary**: entries sorted by term bytes, namespaced `"{field_id}:{term}"`, so
  byte order equals `(field, term)` order and one segment can hold every field. Each
  entry stores term bytes, posting offset/length, document frequency and a term flags
  byte (bit 0 = this list carries positions).
- **Posting lists**: 128-posting blocks, doc-id deltas (first delta is `doc_id + 1`),
  tf, and optional position deltas (first absolute, later strictly increasing). A
  block index per term stores first doc id, byte offset (the skip data a BMW iterator
  needs), max tf and min doc length. Positions are written only for brief title,
  official title, summary and eligibility text (PRD D7), selected per field.
- **Block metadata stores raw statistics, not a max score**: a max score depends on
  query-time k1/b/IDF/avgdl. The reader evaluates the same BM25 formula at the block's
  max tf and *min* doc length to get a bound that dominates every posting in the block.
- **Attribute columns are a separate fixed-width file**, `attributes.bpat`: header
  (magic, version, doc count), one 20-byte row per doc ID (age min/max days u32, sex u8,
  status u8, phase u16 bitmask, start date days i32, enrollment u32), CRC-32 footer and
  a `key=value` manifest. They are never inverted lists, so a filter is a tight loop
  over an array.
- **Footer and integrity**: section offsets/lengths, term count and CRC-32 over every
  byte before the footer. Readers refuse unknown versions and unknown flag bits; v2 is
  readable, v1 is refused (`UnsupportedVersion`).
- **Per-document field lengths are not persisted** in v3. The server recomputes them
  from the stored text with the same field extraction and tokenizer at startup.

## Measured

9,000-study sample, 8 indexable fields, 2 segments, 209,908 dictionary entries,
2,902,157 postings:

| Metric | No positions (CP5/CP7) | Positions (CP7) | Delta |
|---|---:|---:|---:|
| Segment data | 17,260,952 B | 20,980,079 B | +3,719,127 B (+21.5%) |
| Attribute columns | 180,016 B | 180,016 B | 0 |
| Total index | 17,440,968 B (16.6 MiB) | 21,160,095 B (20.1 MiB) | +21.3% |
| Build time | 5.69 s | 6.74 s | +1.05 s |
| Peak RSS (`VmHWM`) | 128.5 MiB | 173.3 MiB | +44.8 MiB |

The CP5 build (v1, no positions) was 17,231,060 B in 4.04 s at 77.4 MiB RSS; the
attribute file is 20 B/row. The server loads the store, two segments and attributes at
121.6 MiB RSS (CP13). Every output file is byte-identical across two builds.

## Alternatives

- **One segment for the whole corpus**: simplest reader, but build memory would scale
  with the corpus; rejected because the memory bound is the demonstrated technique.
- **One segment per field**: more files and a cross-field merge per query; rejected.
- **Inverted lists for attributes**: flexible ranges but slow per-document filters;
  rejected by the PRD's columnar requirement and the filter measurements (ADR 010).
- **Precomputed block max scores**: would bake query parameters into the index and
  drift from the scorer; rejected for raw (max tf, min doc len) statistics.
- **Tantivy/Lucene**: excluded by the project's from-scratch rule.
- **Persisting field lengths in the segment**: planned at CP5 but not in v3; the
  startup recompute is the current cost.

## Consequences

- The format is frozen: any layout change needs a version bump (v2 -> v3 added block
  statistics and grew block entries from 16 to 20 bytes). Old versions stay readable
  one step back.
- Multiple segments mean every query merges per-term posting lists across segments.
- Positions cost ~21% index size; trimming the field list would cut that proportionally.
- Attribute sentinels are lossy (`start_date_days` 0 = absent collides with 1970-01-01,
  enrollment 0 = absent); accepted in v1 and documented.
- The reader maps segments read-only instead of loading them into `Vec<u8>`; see
  the mmap follow-up below for the measurements and the safety argument.

## Follow-up: mmap-backed segment reads (2026-12-06)

`SegmentReader::open_file` now maps `segment.bpvs` read-only with `memmap2`
(pinned 0.9.12) and keeps a byte range into the mapping for the postings section.
Parsing and validation are unchanged and run on the mapping: header, layout,
CRC-32 and the section decoders all see the same `&[u8]`.

### Why

After the record-store redesign (CP23), the remaining RSS floor at scale is the
segment reader: 223 MiB of segment files at 100k, ~1.37 GiB extrapolated at the
full registry, resident on the heap because every segment was read whole. Heap
cannot be reclaimed without swap; clean file-backed pages can be dropped and
re-read from the file under memory pressure. std has no memory-mapping API, so
the crate takes `memmap2` (MIT/Apache-2.0).

On Unix the mapping is told `MADV_RANDOM` after validation (`Mmap::advise`,
`Advice::Random`): queries binary-search the dictionary and jump between posting
lists, so readahead is not useful. The checksum pass runs before the hint because
it reads the file sequentially and benefits from readahead.

### Measured (9,000-study index, release server, `data/indexes/v2`)

| Metric | Before (`Vec<u8>`) | After (mmap) |
|---|---:|---:|
| Idle VmRSS | 101,472 kB | 111,524 kB |
| VmRSS after 3 searches | 102,172 kB | 112,200 kB |
| Anonymous, idle | 97,064 kB | 86,692 kB |
| Private_Clean, idle | 680 kB | 21,164 kB |
| Shared_Clean, idle | 1,684 kB | 1,684 kB |

The two segment mappings (`seg-000000` 13,216 kB, `seg-000001` 7,276 kB) are
`r--s` VMAs; this kernel accounts their pages as `Private_Clean` (each page is
mapped by one process) rather than `Shared_Clean`. Either way they are clean,
file-backed and reclaimable without swap, whereas the pre-change postings copy
was anonymous heap. Idle RSS at 9k is 10,052 kB higher because the checksum pass
touches every page of the whole file (dictionary and block metadata included)
while only the postings section stayed resident before; anonymous memory fell by
10,372 kB. The trade is deliberate and pays off at scale: at 100k the postings
alone are 223 MiB, and at the full registry ~1.37 GiB of heap becomes reclaimable
page cache. A further saving would be `MADV_DONTNEED` on the dictionary and
block-meta ranges after parsing (both are copied into owned structures anyway);
left as a follow-up.

### Safety argument

`Mmap::map` is `unsafe` because the file must not be mutated while it is mapped.
Segment data files are immutable once written: `SegmentWriter::finish` builds the
whole file in memory and writes it with one `fs::write`, and a new index version
is a new directory activated through a pointer file, never an in-place rewrite.
The reader never writes through the mapping (it is `PROT_READ`), and the mapping
does not borrow the file descriptor: it stays valid after the `File` is dropped
and, on Unix, after the path is unlinked (covered by
`reader_survives_deleting_the_source_file`). Validation is unchanged: a corrupted
file is still rejected on open by the CRC-32 footer check (covered by
`corruption_in_the_mapped_postings_is_caught_on_open`).

### Reclaiming the parsed sections (2026-12-06)

Follow-up implemented: `SegmentReader::from_map` advises `MADV_DONTNEED` on the
whole pages that lie strictly outside the postings section, because the dictionary
and the block metadata are copied into owned vectors during parsing and only the
postings section is read through the mapping afterwards. `memmap2` 0.9.12 does
have `Mmap::advise_range`, but `MADV_DONTNEED` is only exposed as
`UncheckedAdvice::DontNeed` (it is a conceptual write for anonymous mappings);
the call carries a SAFETY comment: the advised ranges are outside every live
borrow and the mapping is read-only over an immutable file. The page size comes
from `/proc/self/auxv` (`AT_PAGESZ`) because std exposes no page-size constant; on
non-Linux Unix the advice is skipped. Boundary pages are kept, so no postings
byte is ever advised; a unit test pins that property.

Measured on the same 9,000-study index and release server (`data/indexes/v2`),
idle after startup (before column as recorded above):

| Metric | Before | After |
|---|---:|---:|
| Idle VmRSS | 111,524 kB | 100,896 kB |
| RssFile, idle | 24,832 kB | 14,212 kB |
| Anonymous, idle | 86,692 kB | 86,684 kB |
| VmRSS after 3 searches | 112,200 kB | 101,580 kB |

The 10,628 kB drop matches the page-rounded dictionary + block-metadata bytes
(10,825,728 B over the two segments). Anonymous memory is unchanged: the
remaining floor is the heap, which the mapping cannot reclaim. Decision: keep the
advice - it is a measured 10.4 MiB win at 9k and grows with the term dictionary;
the three searches (diabetes, breast cancer chemotherapy, alzheimer) still return
200 with identical decoding, and the full indexer suite, including
`reader_survives_deleting_the_source_file`, passes.
