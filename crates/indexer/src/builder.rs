//! External-memory index builder: documents to immutable segments.
//!
//! Postings are accumulated in ordered maps and flushed into a segment
//! whenever the pending count exceeds the configured budget, so peak memory is
//! bounded by [`IndexConfig::memory_postings`] rather than by the corpus size
//! (PRD section 7.3).
//!
//! Determinism: every map iterated during a flush is a [`BTreeMap`], posting
//! lists are sorted by document id, and segment directory names are a function
//! of the flush order. The same documents and configuration therefore produce
//! byte-for-byte identical segments.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::fields::{Field, for_each_token};
use crate::segment::{SegmentError, SegmentMeta, SegmentSummary, SegmentWriter};

/// Subdirectory of the index root that holds one directory per segment.
pub const SEGMENTS_DIR: &str = "segments";

/// Memory configuration for an [`IndexBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexConfig {
    /// Flush a segment once more than this many postings are pending.
    pub memory_postings: usize,
    /// Store token positions for fields that select them (see
    /// [`Field::stores_positions`]).
    pub positions: bool,
}

impl IndexConfig {
    /// Configuration with the given posting budget and positions enabled.
    #[must_use]
    pub const fn new(memory_postings: usize) -> Self {
        Self {
            memory_postings,
            positions: true,
        }
    }

    /// Configuration with the given posting budget and positions disabled.
    #[must_use]
    pub const fn without_positions(memory_postings: usize) -> Self {
        Self {
            memory_postings,
            positions: false,
        }
    }
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            memory_postings: 2_000_000,
            positions: true,
        }
    }
}

/// Per-field totals over a finished build.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldStats {
    /// Documents with a non-zero length in this field.
    pub docs: u64,
    /// Sum of the field lengths over all documents (average = total / docs).
    pub total_length: u64,
}

/// Totals over a finished build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildStats {
    /// Number of documents added.
    pub docs: u32,
    /// Dictionary entries written, summed over segments (one per field-term).
    pub terms: u64,
    /// Posting entries written, summed over segments (one per field-term-doc).
    pub postings: u64,
    /// Per-field length totals, in field id order.
    pub field_stats: BTreeMap<Field, FieldStats>,
}

/// Result of [`IndexBuilder::finish`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexSummary {
    /// Summaries of the segments written, in build order.
    pub segments: Vec<SegmentSummary>,
    /// Totals over the whole build.
    pub stats: BuildStats,
}

/// Errors returned while building an index.
#[derive(Debug)]
pub enum BuildError {
    /// A segment or the output directory could not be written.
    Segment(SegmentError),
    /// Document ids must be dense and increasing starting at zero.
    DocIdOrder {
        /// The next id the builder expected.
        expected: u32,
        /// The id that was passed instead.
        found: u32,
    },
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Segment(error) => write!(formatter, "segment build error: {error}"),
            Self::DocIdOrder { expected, found } => write!(
                formatter,
                "document ids must be dense and increasing: expected {expected}, got {found}"
            ),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Segment(error) => Some(error),
            Self::DocIdOrder { .. } => None,
        }
    }
}

impl From<SegmentError> for BuildError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}

impl From<std::io::Error> for BuildError {
    fn from(error: std::io::Error) -> Self {
        Self::Segment(SegmentError::Io(error))
    }
}

/// One pending posting: a document, its term frequency and, for
/// position-aware fields, the token positions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PendingPosting {
    /// Document id.
    doc_id: u32,
    /// Number of occurrences of the term in the document.
    tf: u32,
    /// Token positions of the occurrences, in increasing order (empty when the
    /// field carries no positions).
    positions: Vec<u32>,
}

/// External-memory builder for the browsPriv inverted index.
///
/// Documents must be added with dense, increasing ids (`0, 1, 2, ...`),
/// matching the document store convention where the doc id is the 0-based
/// JSONL line number.
pub struct IndexBuilder {
    /// Index root; segments are written below `out_dir/segments`.
    out_dir: PathBuf,
    /// Memory bound and flush trigger.
    config: IndexConfig,
    /// Pending postings per field and term, in `(field, term)` order.
    postings: BTreeMap<Field, BTreeMap<String, Vec<PendingPosting>>>,
    /// Number of pending `(doc, term)` entries.
    pending_postings: usize,
    /// Total `(doc, term)` entries accumulated over the build.
    total_postings: u64,
    /// Length of each document per field, indexed by doc id.
    field_lengths: BTreeMap<Field, Vec<u32>>,
    /// Number of documents added so far; also the next expected doc id.
    docs: u32,
    /// Finished segment summaries.
    segments: Vec<SegmentSummary>,
}

impl IndexBuilder {
    /// Creates a builder that writes segments below `out_dir`.
    ///
    /// Segment directories named `seg-NNNNNN` left by a previous build in
    /// `out_dir/segments` are removed, so the output directory contains only
    /// this build's segments.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Segment`] when the output directory cannot be
    /// created or cleaned.
    pub fn create(out_dir: impl Into<PathBuf>, config: IndexConfig) -> Result<Self, BuildError> {
        let out_dir = out_dir.into();
        let segments_dir = out_dir.join(SEGMENTS_DIR);
        fs::create_dir_all(&segments_dir)?;
        for entry in fs::read_dir(&segments_dir)? {
            let entry = entry?;
            if is_segment_dir_name(&entry.file_name()) {
                fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(Self {
            out_dir,
            config,
            postings: BTreeMap::new(),
            pending_postings: 0,
            total_postings: 0,
            field_lengths: BTreeMap::new(),
            docs: 0,
            segments: Vec::new(),
        })
    }

    /// Adds document `doc_id` and flushes a segment if the budget is exceeded.
    ///
    /// `doc_id` must equal the number of documents added so far. Text is
    /// extracted per [`Field`], tokenized, and accumulated as term frequencies;
    /// each document's per-field length is recorded for BM25F statistics. When
    /// positions are enabled, fields that select them also record the token
    /// position of every occurrence.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::DocIdOrder`] when `doc_id` is not the next dense
    /// id, and [`BuildError::Segment`] when an automatic flush fails.
    pub fn add_document(&mut self, doc_id: u32, doc: &Value) -> Result<(), BuildError> {
        if doc_id != self.docs {
            return Err(BuildError::DocIdOrder {
                expected: self.docs,
                found: doc_id,
            });
        }

        let positions_enabled = self.config.positions;
        {
            let Self {
                postings,
                pending_postings,
                total_postings,
                field_lengths,
                ..
            } = self;
            for field in Field::ALL {
                let mut length = 0u32;
                let store_positions = positions_enabled && field.stores_positions();
                if let Some(text) = field.extract(doc) {
                    let terms = postings.entry(field).or_default();
                    let mut position = 0u32;
                    for_each_token(&text, |token| {
                        length += 1;
                        let entry = terms.entry(token.to_owned()).or_default();
                        match entry.last_mut() {
                            Some(last) if last.doc_id == doc_id => {
                                last.tf += 1;
                                if store_positions {
                                    last.positions.push(position);
                                }
                            }
                            _ => {
                                entry.push(PendingPosting {
                                    doc_id,
                                    tf: 1,
                                    positions: if store_positions {
                                        vec![position]
                                    } else {
                                        Vec::new()
                                    },
                                });
                                *pending_postings += 1;
                                *total_postings += 1;
                            }
                        }
                        position += 1;
                    });
                }
                field_lengths.entry(field).or_default().push(length);
            }
        }

        self.docs += 1;
        if self.pending_postings > self.config.memory_postings {
            self.flush()?;
        }
        Ok(())
    }

    /// Flushes the remaining postings and returns the segment summaries and
    /// totals.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Segment`] when the final flush fails.
    pub fn finish(mut self) -> Result<IndexSummary, BuildError> {
        self.flush()?;
        let field_stats = self
            .field_lengths
            .iter()
            .map(|(field, lengths)| {
                let docs = lengths.iter().filter(|&&length| length > 0).count();
                let total_length = lengths.iter().map(|&length| u64::from(length)).sum();
                (
                    *field,
                    FieldStats {
                        docs: u64::try_from(docs).unwrap_or(u64::MAX),
                        total_length,
                    },
                )
            })
            .collect();
        let terms = self
            .segments
            .iter()
            .map(|segment| u64::from(segment.term_count))
            .sum();
        Ok(IndexSummary {
            segments: self.segments,
            stats: BuildStats {
                docs: self.docs,
                terms,
                postings: self.total_postings,
                field_stats,
            },
        })
    }

    /// Writes the pending postings as one segment and resets the buffer.
    fn flush(&mut self) -> Result<(), BuildError> {
        if self.postings.is_empty() {
            return Ok(());
        }
        let dir = self
            .out_dir
            .join(SEGMENTS_DIR)
            .join(format!("seg-{:06}", self.segments.len()));
        let mut writer = SegmentWriter::create(dir, SegmentMeta::new(self.docs))?;
        let positions_enabled = self.config.positions;
        {
            // Disjoint field borrows: the pending postings are drained while
            // the per-field document lengths feed the block statistics.
            let Self {
                postings,
                field_lengths,
                ..
            } = self;
            for (field, terms) in postings.iter_mut() {
                let store_positions = positions_enabled && field.stores_positions();
                let lengths = field_lengths.get(field).map_or(&[][..], Vec::as_slice);
                for (term, postings) in terms.iter_mut() {
                    // Documents are added in increasing id order, so this is a
                    // no-op; sorting makes the invariant explicit and keeps the
                    // output deterministic even if that ever changes.
                    postings.sort_unstable_by_key(|posting| posting.doc_id);
                    let key = field.term_key(term);
                    if store_positions {
                        let list: Vec<(u32, Vec<u32>)> = std::mem::take(postings)
                            .into_iter()
                            .map(|posting| (posting.doc_id, posting.positions))
                            .collect();
                        writer.add_term_with_positions_and_lengths(&key, &list, lengths);
                    } else {
                        let list: Vec<(u32, u32)> = std::mem::take(postings)
                            .into_iter()
                            .map(|posting| (posting.doc_id, posting.tf))
                            .collect();
                        writer.add_term_with_lengths(&key, &list, lengths);
                    }
                }
            }
        }
        self.segments.push(writer.finish()?);
        self.postings.clear();
        self.pending_postings = 0;
        Ok(())
    }
}

/// Whether `name` is one of the segment directories this builder owns.
fn is_segment_dir_name(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        name.strip_prefix("seg-").is_some_and(|digits| {
            digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    })
}
