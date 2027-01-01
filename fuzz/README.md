# Fuzzing (cargo-fuzz)

Continuous fuzzing for the pure parsers and decoders in
`browspriv-engine` (roadmap 6.2 E2). This crate is separate from the root
workspace: the root `Cargo.toml` excludes `fuzz/`, and `fuzz/Cargo.toml`
carries an empty `[workspace]` table, so `cargo --workspace` never builds
these targets (they need a nightly toolchain and libFuzzer).

The deterministic in-process HTTP loop in
`crates/server/tests/http_fuzz.rs` runs in the normal test suite on every
push. The targets here are the coverage-guided complement for the pure
byte/text inputs that loop does not reach.

## Targets

| Target | Input | Code under test | Assertions |
| --- | --- | --- | --- |
| `query_parse` | arbitrary bytes, read as lossy UTF-8 | `browspriv_engine::query::parse` (`pub fn parse(input: &str) -> Query`) | never panics; parsing twice gives equal `Query` values |
| `postings_decode` | arbitrary bytes (first 4 bytes also derive the block decoders' `first_doc_id`) | `postings::{decode_postings, decode_block, decode_block_with_positions, decode_postings_with_positions, decode_doc_ids}` | never panics (`Ok`/`Err` only); for `Ok` results, `decode(encode(x)) == x` via `encode_postings` / `encode_postings_with_positions`, plus doc-id agreement between `decode_doc_ids` and `decode_postings` |

Deferred candidates, deliberately not targets yet: `segment::Segment::parse`
(needs segment files on disk) and `rerank::Model::parse` (pure text in,
`Result` out, so it is the natural third target when one is added).

## Layout

```text
fuzz/
  Cargo.toml                  browspriv-fuzz, publish = false, own [workspace]
  fuzz_targets/
    query_parse.rs
    postings_decode.rs
  corpus/                     COMMITTED seed corpus (see policy below)
    query_parse/
    postings_decode/
  target/                     gitignored (build output)
  artifacts/                  gitignored (crash inputs; CI uploads them)
  coverage/                   gitignored (coverage reports)
```

## Running locally

cargo-fuzz needs a nightly toolchain and clang/libclang. Neither is
installed by the pinned `rust-toolchain.toml` (stable 1.100.1), so install
them once, locally, outside CI:

```bash
rustup toolchain install nightly --profile minimal
sudo apt-get update && sudo apt-get install -y clang
cargo install cargo-fuzz --locked   # or: cargo +nightly install cargo-fuzz --locked

# Run from the repository root: cargo-fuzz locates the fuzz/ directory itself
# (running from inside fuzz/ makes it look for fuzz/fuzz/Cargo.toml).
cargo +nightly fuzz run query_parse -- -max_total_time=300 -timeout=10
cargo +nightly fuzz run postings_decode -- -max_total_time=300 -timeout=10
```

`-max_total_time=300` bounds each run to five minutes of fuzzing;
`-timeout=10` flags a single input taking over 10 s. A crash writes the
offending input to `fuzz/artifacts/` and the exit code is non-zero.
Reproduce a single input with `cargo +nightly fuzz run <target> <file>`.

## Corpus policy and seed provenance

`fuzz/corpus/<target>/` is committed on purpose: the nightly job starts
from these seeds, and new interesting inputs found by a run are committed
back (see the CI artifact upload in `.github/workflows/ci.yml`) so coverage
only grows. `fuzz/target/`, `fuzz/artifacts/` and `fuzz/coverage/` stay
gitignored; a crash input is minimized, committed under
`fuzz/corpus/<target>/`, and turned into a regression test in the engine
before the fix is called done.

Seed origins:

- `query_parse/nfcorpus-plain-2`, `query_parse/nfcorpus-plain-23`: the
  `text` values of `_id` `PLAIN-2` and `PLAIN-23` in the committed judged
  fixture `fixtures/judged/nfcorpus/queries.jsonl`.
- `query_parse/syntax-diabetes-beta-cell`: the documented example in
  `crates/engine/src/query.rs` (`condition:diabetes "beta cell" -placebo`).
- `query_parse/syntax-fields-quoted`: field filters with a quoted value, a
  negation, and `title:` - the syntax forms listed in the `query` module
  docs.
- `query_parse/edge-unclosed-quote`: one file holding the degrading forms
  (unclosed quote, lone `-`, empty field `condition:`, unknown prefix
  `foo:bar`) plus `HER2-positive` / `CD4+`, which the tokenizer must keep
  intact.
- `postings_decode/*`: generated with the engine's own encoders
  (`encode_postings` / `encode_postings_with_positions`) by a throwaway
  generator crate kept outside the repo: `[(0,1),(2,4),(5,2),(129,3)]`,
  `[(0,0),(1,1)]` (doc 0 and tf 0 edges), a position list
  `[(0,[0,3,9]),(7,[2]),(300,[5,6])]`, and 130 postings `(3*i, 1+i%5)`
  crossing the 128-posting block boundary; plus two hand-written invalid
  seeds: `[0x00, 0x01]` (zero doc-id delta) and `[0x80]` (truncated
  varint). Regenerate the same inputs from those literal lists with any
  caller of the two encoder functions.

To add a seed: drop the raw input bytes into `fuzz/corpus/<target>/` under
a descriptive name and commit it with the change that motivated it.

## CI

The `fuzz` job in `.github/workflows/ci.yml` runs only on the nightly
schedule and on manual `workflow_dispatch` - never on push or pull
request, so PRs stay fast. It installs nightly, clang and cargo-fuzz,
runs each target for five minutes against the committed corpus, and
uploads `fuzz/corpus/` plus any `fuzz/artifacts/` crashes as a workflow
artifact. See the "Fuzzing (nightly / manual)" section of
`docs/CI.md`.
