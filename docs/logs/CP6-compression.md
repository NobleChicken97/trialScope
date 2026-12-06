# CP6 log - posting compression progression

Status: four posting codecs are implemented, tested and measured on the real
v2 index. `VByte` stays the segment format's default; no format change was
made. The benchmark-only codec selector is a documented choice, not an
oversight (see "Codec selector" below).

## Delivered and verified

- `crates/indexer/src/codec.rs`: a `Codec` enum (`VByte`, `BitPacked`,
  `StreamVByte`, `EliasFano`) with `encode`/`decode` dispatchers, plus the
  three new codecs:
  - `BitPacked`: per 128-posting block, a three-byte header (count - 1,
    doc-delta width, tf width) and separate bit-packed doc deltas and term
    frequencies. A full block is exactly the SIMD-BP128 layout (128 values of
    `b` bits in `b` 128-bit words; for `b = 11` a value straddles 32-bit lane
    groups). The tail block is short, packed to `ceil(n*b/8)` bytes.
  - `StreamVByte`: a Stream VByte-style layout, one control byte per four
    integers with two bits per integer for its byte length, data bytes
    separated into lanes (all first bytes, then all second bytes, ...), and a
    `VByte` count prefix so the decoder can drop the zero padding of the final
    group.
  - `EliasFano`: Elias-Fano coding of the strictly increasing doc ids
    (`y_i = id_i - i`, `L = min(floor(log2(U/n)), 31)`, packed lows plus a
    unary high bitvector) with `VByte` term frequencies.
  - Every decoder is total: truncated input, zero deltas, `u32` overflow and
    structural corruption return a typed `DecodeError` (the enum gained a
    `Corrupt(&'static str)` variant for non-varint structural errors), never a
    panic.
- `crates/indexer/examples/bench_codecs.rs`: encodes and decodes every posting
  list of every segment of `data/indexes/v2`, checks the round trip and
  reports the median of 7 timed runs per codec.
- 14 new unit tests: round trip per codec over empty, single, block-boundary,
  `u32::MAX` and random lists; every truncation is a prefix or an error; zero
  delta and doc-id overflow per codec; bit-helper round trip at every width
  0..=32; the SIMD-BP128 full-block size; per-block widths; lane-separated
  Stream VByte bytes; Elias-Fano density and boundary ids; corrupt headers;
  and a 2,000-case fuzz (round trip plus a random bit flip that must not
  panic).

## Method

Corpus: `data/indexes/v2` (2 segments, 209,908 terms, 2,902,157 postings),
decoded through `SegmentReader` into `(doc_id, tf)` lists. For position-aware
terms the reader returns the doc id and the position count, so the benchmark
measures frequency lists; position payloads are out of scope for these
codecs.

Each codec is run 7 times in one process and the median is reported.
Throughput is measured over the logical posting data (8 bytes per posting: a
`u32` doc id and a `u32` tf), so codecs are comparable regardless of how well
they compress. The round-trip check is exact equality per list, i.e. a maximum
relative error of 0, which satisfies the 1e-6 bound.

The host is WSL2 on a shared machine (another build ran during the session),
so absolute MB/s varies by up to 2x between invocations. Byte counts are
deterministic, and the codec ordering was stable across eight invocations.
The table quotes the median invocation (by VByte decode) of the last five.
The command:

```text
cargo run --release --example bench_codecs -p browspriv-indexer
```

## Results

| codec | bytes | bytes/posting | vs VByte | encode MB/s | decode MB/s | decode M postings/s |
|---|---:|---:|---:|---:|---:|---:|
| VByte | 6,438,670 | 2.218 | 1.00x | 878.9 | 1156.8 | 144.6 |
| BitPacked | 5,023,707 | 1.731 | 0.78x | 396.1 | 581.5 | 72.7 |
| StreamVByte | 8,307,580 | 2.862 | 1.29x | 458.1 | 732.0 | 91.5 |
| EliasFano | 6,791,123 | 2.340 | 1.05x | 277.1 | 306.9 | 38.4 |

Round-trip check: every list of every codec decodes to the original
`(doc_id, tf)` pairs exactly (max relative error 0.0 <= 1e-6).

## Findings

- **BitPacked is the size winner**: 1.41 MB smaller than VByte (-22%) on the
  posting payload. Scalar decode is about 2x slower than VByte. The layout
  is already the SIMD-BP128 bit layout, so a SIMD unpacker is a drop-in
  optimization, not a redesign.
- **StreamVByte is larger than VByte here** (+29%). Its control byte costs
  two bits per integer, so four one-byte integers cost five bytes instead of
  four. Most integers in this corpus are one byte (small tf and doc gaps), so
  the control overhead outweighs the wider-range benefit. Its payoff is a
  SIMD-friendly decode, which a scalar implementation does not realize.
- **EliasFano is slightly larger overall** (+5%). The doc-id stream is
  compact (1,000 dense ids take under 150 bytes), but term frequencies are
  stored as VByte and dominate the total. It is a doc-id comparison, not a
  whole-posting-list win.
- **VByte is the fastest decoder** and the simplest, which matters more than
  22% of a 6.4 MB payload at this corpus size. Decode at 144.6 M postings/s
  is far above what a query over 9,000 documents needs.

## ADR: keep VByte as the default codec

Status: accepted.

Context: the PRD asks for the compression progression to be measured and
written up, and the segment format is frozen at this checkpoint. The
benchmark measures 6.4 MB of doc-id/tf posting payload in a 21 MB index; the
dictionary, block metadata and position bytes are outside this comparison.

Decision: keep `VByte` as the segment format's default. Do not change the
format. Record `BitPacked` as the measured alternative to adopt if index size
becomes the constraint (it is 22% smaller with a SIMD-ready layout); drop
StreamVByte and EliasFano for this corpus.

Consequences: no reader, writer, builder or manifest change; the format stays
v3. The codecs live in `codec.rs` and are available for a future format bump
or for offline experiments. If a future corpus makes the payload large enough
to matter, BitPacked (with a SIMD decoder) is the first candidate to
re-measure; the benchmark is the gate.

## Codec selector

Integrating a codec selector into the segment format would need: a codec field
(or term-flag bits) in the dictionary entry, reader dispatch, builder
configuration, a manifest field, a format version bump, and an update of
`docs/formats.md`. That is a format bump for a 1.4 MB saving with a slower
scalar decoder, and the PRD freezes the format at this checkpoint. The
selector is therefore benchmark-only, which the CP6 brief explicitly allows
when integration costs a format bump.

## Follow-ups

- Implement a SIMD BP128 unpacker and re-measure BitPacked decode; if it beats
  VByte, revisit the default.
- Measure position payloads (the position deltas are the larger part of the
  v2 postings section for four fields) with the same harness.
- PForDelta or patched frames for outlier deltas, which is where bit packing
  loses to VByte per block.
