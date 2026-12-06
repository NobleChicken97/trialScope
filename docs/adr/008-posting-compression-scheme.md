# ADR 008: Posting compression scheme

- Status: Accepted (CP6)
- Related: PRD v1.1 section 7.3 (compression progression), `docs/logs/CP6-compression.md`,
  `docs/formats.md` section 4, `crates/indexer/src/codec.rs`,
  `crates/indexer/examples/bench_codecs.rs`, ADR 007

## Context

PRD 7.3 asks for the compression progression to be measured and written up: raw
fixed-width, variable-byte, SIMD group varint / Stream VByte-style, SIMD bit-packing
per block (PForDelta / SIMD-BP128 style), and optionally Elias-Fano for doc IDs, with
bytes per posting, total index size, decode throughput and the effect on end-to-end
latency reported. The on-disk format is frozen at checkpoint 6, so this is the last
moment a codec decision is cheap.

## Decision

**VByte (LEB128) stays the segment format's default codec.** `BitPacked` is kept as
the measured alternative to adopt if index size becomes the constraint;
`StreamVByte` and `EliasFano` are dropped for this corpus. No codec selector is
integrated into the format (that would need a codec field or term-flag bits in the
dictionary, reader dispatch, builder configuration, a manifest field and a version
bump for a 1.4MB saving with a slower scalar decoder).

## Measured

`data/indexes/v2`, 2,902,157 postings decoded through `SegmentReader` (frequency
lists; position payloads excluded), median of 7 timed runs, throughput over logical
posting data (8 B per posting) so codecs are comparable:

| Codec | Bytes | Bytes/posting | vs VByte | Encode MB/s | Decode MB/s | Decode M postings/s |
|---|---:|---:|---:|---:|---:|---:|
| VByte | 6,438,670 | 2.218 | 1.00x | 878.9 | 1,156.8 | 144.6 |
| BitPacked | 5,023,707 | 1.731 | 0.78x | 396.1 | 581.5 | 72.7 |
| StreamVByte | 8,307,580 | 2.862 | 1.29x | 458.1 | 732.0 | 91.5 |
| EliasFano | 6,791,123 | 2.340 | 1.05x | 277.1 | 306.9 | 38.4 |

Every list of every codec round-trips exactly (max relative error 0.0 <= 1e-6).
Byte counts are deterministic; throughput varies up to 2x between invocations on the
shared WSL2 host, while the codec ordering was stable across eight invocations.
For reference, raw fixed-width u32 pairs would be 8 B/posting (23.2MB here)
arithmetically - larger than every scheme measured; it was not separately benchmarked.

## Alternatives

- **BitPacked** (rejected as default, kept): 22% smaller (1.41MB) with a SIMD-BP128
  layout that a SIMD unpacker can accelerate, but scalar decode is ~2x slower. Right
  choice if the payload ever dominates.
- **StreamVByte** (dropped): larger than VByte here (+29%) because most integers are
  one byte and the 2-bit control byte per integer costs more than it saves; its payoff
  is SIMD decode, which the scalar implementation does not realize.
- **EliasFano** (dropped): the doc-id stream is compact, but tf stays VByte and
  dominates; +5% overall with the slowest decode.
- **PForDelta / patched frames** (follow-up): where bit packing loses to VByte is
  outlier deltas; not measured.

## Consequences

- The index is ~1.4MB larger than it could be on this corpus, in exchange for the
  fastest and simplest decoder (144.6M postings/s is far above what a 9,000-document
  query needs).
- No reader, writer, builder or manifest change; the format stays v3.
- The codecs remain available in `codec.rs` for offline experiments or a future
  format bump; the benchmark is the gate for revisiting.
- A SIMD BP128 unpacker is the named follow-up: if it beats VByte decode, BitPacked
  becomes viable without a redesign.
