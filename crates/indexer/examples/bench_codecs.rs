//! Benchmarks the posting-list codecs on the real v2 index.
//!
//! Usage (from the workspace root):
//!
//! ```text
//! cargo run --release --example bench_codecs -p browspriv-indexer [-- INDEX_DIR]
//! ```
//!
//! `INDEX_DIR` defaults to `data/indexes/v2`. For every codec the example
//! encodes and decodes every posting list of every segment, checks the
//! round-trip (the maximum relative error must be at most 1e-6; the codecs are
//! lossless, so it is exactly 0), and reports the median of 7 runs.
//!
//! Throughput is measured over the logical posting data (8 bytes per posting:
//! a `u32` doc id and a `u32` term frequency), so codecs are comparable
//! regardless of how well they compress.

use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use browspriv_indexer::SegmentReader;
use browspriv_indexer::codec::{Codec, decode, encode};

/// Timed runs per codec; the report uses the median.
const RUNS: usize = 7;

/// One decoded posting list.
type PostingList = Vec<(u32, u32)>;

/// Every posting list of every segment.
type Lists = Vec<PostingList>;

/// Loads every posting list of every segment under `root/segments`.
fn load_lists(root: &Path) -> Result<Lists, Box<dyn Error>> {
    let mut segments: Vec<PathBuf> = fs::read_dir(root.join("segments"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    segments.retain(|path| path.join("segment.bpvs").is_file());
    segments.sort();
    let mut lists = Vec::new();
    for segment in segments {
        let reader = SegmentReader::open(&segment)?;
        for term in reader.terms() {
            lists.push(reader.postings(&term.term)?);
        }
    }
    Ok(lists)
}

/// Median of one run's timings.
fn median(times: &mut [Duration]) -> Duration {
    times.sort();
    times[times.len() / 2]
}

/// Logical bytes (8 per posting) per second, in MB/s (10^6 bytes).
fn megabytes_per_second(postings: usize, time: Duration) -> f64 {
    let bytes = f64::from(u32::try_from(postings).expect("the posting count fits u32")) * 8.0;
    bytes / time.as_secs_f64() / 1_000_000.0
}

/// `bytes / postings` with three decimals, without floating point.
fn bytes_per_posting(bytes: usize, postings: usize) -> String {
    let milli = bytes * 1000 / postings;
    format!("{}.{:03}", milli / 1000, milli % 1000)
}

/// Relative error of one decoded value; an exact match is zero.
fn relative_error(expected: u32, actual: u32) -> f64 {
    if expected == actual {
        0.0
    } else if expected == 0 {
        f64::from(actual)
    } else {
        f64::from(expected.abs_diff(actual)) / f64::from(expected)
    }
}

/// Maximum relative error over a posting list, doc ids and tfs separately.
fn max_relative_error(expected: &[(u32, u32)], actual: &[(u32, u32)]) -> f64 {
    if expected.len() != actual.len() {
        return f64::INFINITY;
    }
    expected
        .iter()
        .zip(actual)
        .map(|(&(doc, tf), &(decoded_doc, decoded_tf))| {
            relative_error(doc, decoded_doc).max(relative_error(tf, decoded_tf))
        })
        .fold(0.0, f64::max)
}

/// Checks the 1e-6 round-trip bound for every list of `codec`.
fn verify(codec: Codec, lists: &[PostingList]) -> Result<(), Box<dyn Error>> {
    for list in lists {
        let encoded = encode(codec, list);
        let decoded = decode(codec, &encoded)?;
        let error = max_relative_error(list, &decoded);
        assert!(
            error <= 1e-6,
            "{}: relative error {error} on a {}-posting list",
            codec.name(),
            list.len()
        );
    }
    Ok(())
}

/// One codec's size and median timings.
struct Measurement {
    /// Total encoded bytes over every posting list.
    bytes: usize,
    /// Median encode time over all lists.
    encode: Duration,
    /// Median decode time over all lists.
    decode: Duration,
}

/// Encodes and decodes every list `RUNS` times, returning medians.
fn measure(codec: Codec, lists: &[PostingList]) -> Measurement {
    let mut encode_times = Vec::with_capacity(RUNS);
    let mut decode_times = Vec::with_capacity(RUNS);
    let mut bytes = 0;
    for _ in 0..RUNS {
        let start = Instant::now();
        let encoded: Vec<Vec<u8>> = lists
            .iter()
            .map(|list| encode(codec, black_box(list)))
            .collect();
        encode_times.push(start.elapsed());
        let start = Instant::now();
        let mut decoded_postings = 0usize;
        for encoded in &encoded {
            decoded_postings = decoded_postings.wrapping_add(
                decode(codec, black_box(encoded))
                    .expect("a timed round trip decodes")
                    .len(),
            );
        }
        decode_times.push(start.elapsed());
        black_box(decoded_postings);
        bytes = encoded.iter().map(Vec::len).sum();
    }
    Measurement {
        bytes,
        encode: median(&mut encode_times),
        decode: median(&mut decode_times),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("data/indexes/v2"), PathBuf::from);
    let lists = load_lists(&root)?;
    let postings: usize = lists.iter().map(Vec::len).sum();
    println!(
        "index {}: {} terms, {} postings, {} runs, medians",
        root.display(),
        lists.len(),
        postings,
        RUNS
    );

    let mut measurements = Vec::with_capacity(Codec::ALL.len());
    for codec in Codec::ALL {
        verify(codec, &lists)?;
        measurements.push((codec, measure(codec, &lists)));
    }
    let baseline = measurements[0].1.bytes;
    println!("round-trip: every list of every codec within 1e-6 (lossless: max relative error 0)");
    println!(
        "{:<12} {:>10} {:>13} {:>8} {:>12} {:>12}",
        "codec", "bytes", "bytes/posting", "ratio", "encode MB/s", "decode MB/s"
    );
    for (codec, measurement) in &measurements {
        let ratio = measurement.bytes * 100 / baseline;
        println!(
            "{:<12} {:>10} {:>13} {:>6}.{:02}x {:>12.1} {:>12.1}",
            codec.name(),
            measurement.bytes,
            bytes_per_posting(measurement.bytes, postings),
            ratio / 100,
            ratio % 100,
            megabytes_per_second(postings, measurement.encode),
            megabytes_per_second(postings, measurement.decode),
        );
    }
    Ok(())
}
