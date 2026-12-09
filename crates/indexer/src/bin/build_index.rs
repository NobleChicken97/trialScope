//! `build_index`: builds the on-disk index from a parsed document store.
//!
//! Streams `docs.jsonl.zst` through the external-memory builder and the
//! attribute collector, writes one directory per segment plus the attribute
//! columns, and records a deterministic index manifest with the configuration,
//! counts, per-file CRC-32 and per-field statistics.

use std::env;
use std::fmt::Write as _;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use browspriv_indexer::attributes::{ATTRIBUTES_FILE, AttributesBuilder, AttributesSummary};
use browspriv_indexer::builder::{IndexBuilder, IndexConfig, IndexSummary, SEGMENTS_DIR};
use browspriv_indexer::segment::{FORMAT_VERSION, SEGMENT_FILE};

/// File name of the index-level manifest.
const INDEX_MANIFEST_FILE: &str = "index.manifest.txt";
/// Manifest format identifier.
const INDEX_MANIFEST_FORMAT: &str = "browspriv-index-manifest";
/// Default document store.
const DEFAULT_STORE: &str = "data/parsed/v1";
/// Default index output directory.
const DEFAULT_OUT: &str = "data/indexes/v1";
/// Default posting budget per segment.
///
/// Raised from 2,000,000 to 8,000,000 after the full-registry measurement
/// (docs/logs/CP-SCALE.md): with 195M postings the old budget produced 98
/// segments, and every query opened and scanned all of them. Building at 8M
/// postings gave 25 segments, which cut cold p50 latency from 746 ms to 139 ms
/// and shrank the index from 1.5 GiB to 1.15 GiB, because fewer segments means
/// less duplicated dictionary and block metadata. Build peak RSS stayed well
/// inside budget (261 MiB at 615k studies).
const DEFAULT_MEMORY_POSTINGS: usize = 8_000_000;

/// Command-line arguments of `build_index`.
struct Args {
    /// Document store directory.
    store: PathBuf,
    /// Index output directory.
    out: PathBuf,
    /// Pending-posting budget that triggers a segment flush.
    memory_postings: usize,
    /// Whether token positions are stored for position-aware fields.
    positions: bool,
}

fn main() -> ExitCode {
    let args = match parse_args(env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => return ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("build_index: {message}");
            print_usage();
            return ExitCode::FAILURE;
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("build_index: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Parses the command line; `Ok(None)` means help was requested.
fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut store = PathBuf::from(DEFAULT_STORE);
    let mut out = PathBuf::from(DEFAULT_OUT);
    let mut memory_postings = DEFAULT_MEMORY_POSTINGS;
    let mut positions = true;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--store" => store = PathBuf::from(args.next().ok_or("--store needs a value")?),
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a value")?),
            "--memory-postings" => {
                let value = args.next().ok_or("--memory-postings needs a value")?;
                memory_postings = value
                    .parse()
                    .map_err(|_| format!("invalid --memory-postings value {value:?}"))?;
            }
            "--no-positions" => positions = false,
            "--help" | "-h" => {
                print_usage();
                return Ok(None);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Some(Args {
        store,
        out,
        memory_postings,
        positions,
    }))
}

/// Prints the command-line usage.
fn print_usage() {
    println!(
        "usage: build_index [--store DIR] [--out DIR] [--memory-postings N] [--no-positions]\n\
         \n\
         Builds the browsPriv index from a parsed document store.\n\
         \n\
         \x20 --store DIR           document store directory (default: {DEFAULT_STORE})\n\
         \x20 --out DIR             index output directory (default: {DEFAULT_OUT})\n\
         \x20 --memory-postings N   flush a segment after N pending postings\n\
         \x20                       (default: {DEFAULT_MEMORY_POSTINGS})\n\
         \x20 --no-positions        store term frequencies only (smaller index,\n\
         \x20                       no phrase queries)\n\
         \x20 -h, --help            print this help"
    );
}

/// Runs one build.
fn run(args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let docs_path = args.store.join("docs.jsonl.zst");
    let file = File::open(&docs_path)?;
    let decoder = zstd::stream::read::Decoder::new(BufReader::new(file))?;

    let mut builder = IndexBuilder::create(
        &args.out,
        IndexConfig {
            memory_postings: args.memory_postings,
            positions: args.positions,
        },
    )?;
    let mut attributes = AttributesBuilder::new();
    let mut doc_id: u32 = 0;
    for value in serde_json::Deserializer::from_reader(decoder).into_iter::<serde_json::Value>() {
        let value = value?;
        builder.add_document(doc_id, &value)?;
        attributes.push(&value);
        doc_id = doc_id
            .checked_add(1)
            .ok_or("document count overflows u32")?;
    }

    let summary = builder.finish()?;
    let attribute_summary = attributes.finish(&args.out)?;
    std::fs::write(
        args.out.join(INDEX_MANIFEST_FILE),
        render_manifest(args, &summary, &attribute_summary),
    )?;
    print_summary(
        &summary,
        &attribute_summary,
        started.elapsed().as_secs_f64(),
    );
    Ok(())
}

/// Index layout version recorded in the manifest: the segment format version
/// this build writes. Derived from [`FORMAT_VERSION`] so the label can never
/// drift from the actual on-disk format again (it was hardcoded to `v1` while
/// the segments were already v2).
fn index_version() -> String {
    format!("v{FORMAT_VERSION}")
}

/// Renders the deterministic index manifest.
fn render_manifest(args: &Args, summary: &IndexSummary, attributes: &AttributesSummary) -> String {
    let mut text = String::new();
    let mut line = |key: &str, value: &dyn std::fmt::Display| {
        writeln!(text, "{key}={value}").expect("writing to a String cannot fail");
    };
    line("format", &INDEX_MANIFEST_FORMAT);
    line("index_version", &index_version());
    line("store", &args.store.display());
    line("memory_postings", &args.memory_postings);
    line("positions", &u8::from(args.positions));
    line("doc_count", &summary.stats.docs);
    line("segment_count", &summary.segments.len());
    line("term_count", &summary.stats.terms);
    line("posting_count", &summary.stats.postings);
    for (field, stats) in &summary.stats.field_stats {
        line(&format!("field.{}.docs", field.name()), &stats.docs);
        line(
            &format!("field.{}.total_length", field.name()),
            &stats.total_length,
        );
    }
    for (index, segment) in summary.segments.iter().enumerate() {
        line(
            &format!("segment.{index}.path"),
            &format!("{SEGMENTS_DIR}/seg-{index:06}/{SEGMENT_FILE}"),
        );
        line(&format!("segment.{index}.size"), &segment.data_size);
        line(
            &format!("segment.{index}.crc32"),
            &format_args!("0x{:08x}", segment.data_crc32),
        );
    }
    line("attributes.path", &ATTRIBUTES_FILE);
    line("attributes.doc_count", &attributes.doc_count);
    line("attributes.size", &attributes.data_size);
    line(
        "attributes.crc32",
        &format_args!("0x{:08x}", attributes.data_crc32),
    );
    text
}

/// Prints the human-readable build summary.
fn print_summary(summary: &IndexSummary, attributes: &AttributesSummary, seconds: f64) {
    let stats = &summary.stats;
    let index_bytes = summary
        .segments
        .iter()
        .map(|segment| segment.data_size)
        .sum::<u64>()
        .saturating_add(attributes.data_size);
    println!("documents: {}", stats.docs);
    println!("segments: {}", summary.segments.len());
    println!("terms: {}", stats.terms);
    println!("postings: {}", stats.postings);
    println!("index size: {}", human_bytes(index_bytes));
    println!("build time: {seconds:.2} s");
    match peak_rss_kib() {
        Some(kib) => println!(
            "peak RSS: {} (VmHWM {kib} KiB)",
            human_bytes(kib.saturating_mul(1024))
        ),
        None => println!("peak RSS: unavailable (no /proc/self/status)"),
    }
}

/// Formats a byte count as MiB with one decimal, using integer arithmetic.
fn human_bytes(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    let whole = bytes / MIB;
    let tenths = (bytes % MIB) * 10 / MIB;
    format!("{whole}.{tenths} MiB ({bytes} bytes)")
}

/// Reads `VmHWM` (peak resident set size) from `/proc/self/status`.
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let value = line.strip_prefix("VmHWM:")?;
        value.split_whitespace().next()?.parse().ok()
    })
}
