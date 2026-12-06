# CP7 log - token positions and phrase queries

Status: positions are implemented end to end (posting codec, segment format
v2, builder field selection, engine phrase matching and scoring). The segment
format is now v2; v1 files are refused cleanly.

## Delivered and verified

- `crates/indexer/src/postings.rs`: posting list v2. A posting is
  `(doc-id delta, tf)` or, in position mode, `(doc-id delta, tf, position
  deltas)` with exactly `tf` positions. The first position is absolute (0 is
  valid), later positions are deltas and must be at least 1. Decoding rejects
  zero deltas, `u32` overflow and truncation with typed errors. Block encoding
  (`128` postings per block) is shared by both modes.
- `crates/indexer/src/segment.rs`: segment format **v2**. Header flag bit 0
  means "positions present"; each dictionary entry carries a term flags byte
  (bit 0 = this list has positions); the manifest records `positions=1|0`.
  `SegmentWriter::add_term_with_positions` writes the position mode,
  `add_term` keeps the frequency mode.
- `crates/indexer/src/segment_reader.rs`: `TermEntry::has_positions` and
  `postings_with_positions(term) -> Vec<(doc, Vec<u32>)>` (terms without
  positions yield empty vectors). `postings(term)` still returns `(doc, tf)`,
  with `tf` = number of positions for position-aware terms.
- `crates/indexer/src/builder.rs` / `fields.rs`: `IndexConfig { memory_postings,
  positions }` (default on). Per PRD decision D7, positions are stored for
  brief title, official title, summary and eligibility text
  (`Field::stores_positions`); other fields keep frequencies only.
- `crates/indexer/src/bin/build_index.rs`: `--no-positions` for the A/B build;
  the index manifest records `positions=1|0`.
- `crates/engine/src/index.rs`: postings keep token positions;
  `phrase_matches(terms) -> Vec<(doc, phrase_count)>` verifies consecutive
  positions (`pos + 1`, `pos + 2`, ...) in term order.
- `crates/engine/src/bm25.rs`: phrase scoring
  `phrase_score(D, P) = pf(D, P) * sum(idf(t) for t in P)`, and
  `search_with_phrases` / `search_query` (the latter scores the positive
  term and phrase clauses of a parsed `Query`).
- `crates/engine/src/query.rs`: `Query::text_terms()` splits the positive
  free-text clauses into terms and phrases.

## Format v2 layout summary

```
[header]      16 bytes: "BPVS", version u32 = 2, flags u32 (bit 0 = positions),
              doc count u32
[dictionary]  per term, sorted by bytes: len u32, term, posting offset u64,
              posting length u64, doc frequency u32, term flags u8 (bit 0)
[postings]    (doc delta, tf) or (doc delta, tf, position deltas)
[block meta]  per 128-posting block: first doc id u32, byte offset u64,
              max score f32
[footer]      60 bytes: "BPVF", section offsets/lengths, term count u32,
              CRC-32 of everything before the footer
```

A reader refuses any version other than 2 (`UnsupportedVersion { found,
supported: 2 }`), unknown header flag bits and unknown term flag bits. Tests
cover a v1 file, a future v3 file and the writer refusing both.

## Measurements: positions on vs off

Exact commands (WSL2 Ubuntu, release build, sample store of 9,000 studies):

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo build --release -p browspriv-indexer --bin build_index
./target/release/build_index --store data/parsed/v1 --out /tmp/index-pos
./target/release/build_index --store data/parsed/v1 --out /tmp/index-nopos --no-positions
```

| Metric | positions on | positions off | delta |
|---|---|---|---|
| Segment data files (`segment.bpvs`) | 20,980,079 B | 17,260,952 B | +3,719,127 B (+21.5%) |
| Segment directories (incl. manifests) | 20,980,590 B | 17,261,463 B | +3,719,127 B |
| Attribute columns (`attributes.bpat`) | 180,016 B | 180,016 B | 0 |
| Total index (CLI "index size") | 21,160,095 B (20.1 MiB) | 17,440,968 B (16.6 MiB) | +3,719,127 B (+21.3%) |
| Build time | 6.74 s | 5.69 s | +1.05 s |
| Peak RSS (`VmHWM`) | 173.3 MiB | 128.5 MiB | +44.8 MiB |

Both builds have 9,000 documents, 2 segments, 209,908 dictionary entries and
2,902,157 postings; only the posting payload differs. Per segment the
positions build writes 13,532,677 B + 7,447,402 B versus 10,959,003 B +
6,301,949 B. The extra ~21% buys exact phrase queries for four fields; if the
PRD later trims the field list, the cost drops proportionally.

## Phrase correctness evidence

- `cargo test -p browspriv-engine -p browspriv-indexer`: 120 tests pass
  (64 engine, 56 indexer), 0 failures.
- `phrase_matches_only_consecutive_positions`: `"breast cancer"` matches
  `breast cancer screening` and `breast cancer breast cancer` (twice), and
  does **not** match `breast tissue cancer` or `cancer breast`.
- `multi_term_phrase_requires_every_term_in_order`: a 4-term phrase matches
  only the document where all four are consecutive and in order.
- `phrase_with_missing_term_matches_nothing`, `phrase_occurrences_may_overlap`
  (overlapping `a a` in `a a a` counts twice).
- `phrase_matches_agree_with_brute_force_on_random_documents`: 100 random
  documents over a 6-word vocabulary, 5 phrases (pairs and a triple); the
  index result equals a brute-force window scan over the tokenized stored
  text for every phrase.
- Indexer round-trips: `position_lists_roundtrip`,
  `position_encoding_is_delta_coded`, `positions_round_trip_through_the_segment`,
  `builder_stores_positions_for_selected_fields` (title `breast`@0/`cancer`@1,
  eligibility `breast`@3/`cancer`@4, conditions without positions),
  `builder_can_disable_positions`, plus the seeded fuzz loop that mixes both
  posting modes and checks decode round-trip.
- Error paths: `zero_position_delta_errors`, `position_overflow_errors`,
  `truncated_position_stream_errors_or_shorter_prefix`,
  `out_of_order_positions_panic`.

## Notes

- Positions are token ordinals inside one field, so a phrase can never match
  across fields.
- The 128-posting block index is unchanged: block offsets are relative to the
  term's posting list and remain valid in position mode.
- Phrase scoring is deliberately additive (`pf * sum(idf)`), no second
  saturation; see the `bm25` module docs for the formula and rationale.
