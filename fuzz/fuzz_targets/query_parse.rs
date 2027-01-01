#![no_main]

//! Fuzz target for `browspriv_engine::query::parse`.
//!
//! The parser contract (crates/engine/src/query.rs) is that parsing never
//! fails and never panics: malformed input degrades to searchable clauses.
//! Arbitrary fuzzer bytes are converted with `String::from_utf8_lossy`
//! (the same lossy view a caller gets from untrusted bytes) and parsed.
//!
//! Assertions beyond "does not panic":
//! - determinism: parsing the same input twice yields equal `Query` values
//!   (`Query` derives `PartialEq`).

use browspriv_engine::query::parse;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let first = parse(&text);
    let second = parse(&text);
    assert_eq!(first, second, "query parse must be deterministic");
});
