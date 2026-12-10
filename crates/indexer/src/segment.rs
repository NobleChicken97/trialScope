//! Streaming writer for the immutable segment format v3.
//!
//! The format definition, validation types and manifest parser live in
//! [`browspriv_engine::segment`]; this module keeps the construction side (the
//! [`SegmentWriter`]) and re-exports the moved items so existing
//! `browspriv_indexer` paths keep working. See the engine module documentation
//! for the byte layout, the checksum rules and the version history.

use std::fs;
use std::path::{Path, PathBuf};

use browspriv_engine::postings::{
    BlockIndex, BlockMeta, encode_blocks_with_lengths, encode_blocks_with_positions_and_lengths,
};

pub use browspriv_engine::segment::{
    BLOCK_META_SIZE, FLAG_POSITIONS, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_SIZE,
    MANIFEST_FILE, OLDEST_READ_VERSION, SEGMENT_FILE, SEGMENT_MAGIC, SegmentError, SegmentManifest,
    SegmentMeta, SegmentSummary, TERM_FLAG_POSITIONS, crc32,
};

struct WriterTerm {
    term: String,
    posting_offset: u64,
    posting_len: u64,
    doc_freq: u32,
    has_positions: bool,
}

/// Streaming writer for one immutable segment directory.
///
/// Terms must be added in strictly increasing byte order and all posting
/// lists are buffered in memory; [`SegmentWriter::finish`] writes the data
/// file and the manifest in one pass.
#[allow(clippy::module_name_repetitions)]
pub struct SegmentWriter {
    /// Directory that receives the segment files.
    dir: PathBuf,
    /// Creation parameters.
    meta: SegmentMeta,
    /// Dictionary entries in insertion order (already sorted by term).
    entries: Vec<WriterTerm>,
    /// Concatenated encoded posting lists.
    postings: Vec<u8>,
    /// Block metadata for every term, in dictionary order.
    blocks: Vec<BlockMeta>,
    /// Whether any added term carries positions.
    has_positions: bool,
    /// Last term added, to enforce strict ordering.
    last_term: Option<String>,
}

impl SegmentWriter {
    /// Creates a writer for the segment directory `dir`.
    ///
    /// The directory is created if it does not exist. Existing segment files
    /// are overwritten by [`SegmentWriter::finish`].
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::UnsupportedVersion`] when
    /// `meta.format_version` is not [`FORMAT_VERSION`], and
    /// [`SegmentError::Io`] when the directory cannot be created.
    pub fn create(dir: impl AsRef<Path>, meta: SegmentMeta) -> Result<Self, SegmentError> {
        if meta.format_version != FORMAT_VERSION {
            return Err(SegmentError::UnsupportedVersion {
                found: meta.format_version,
                supported: FORMAT_VERSION,
            });
        }
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            meta,
            entries: Vec::new(),
            postings: Vec::new(),
            blocks: Vec::new(),
            has_positions: false,
            last_term: None,
        })
    }

    /// Adds one term and its posting list without positions.
    ///
    /// `postings` must be strictly increasing by doc id, every doc id must be
    /// below [`SegmentMeta::doc_count`], and terms must be added in strictly
    /// increasing byte order.
    ///
    /// # Panics
    ///
    /// Panics when a term is not in strictly increasing byte order, when the
    /// posting doc ids are not strictly increasing, or when a doc id is not
    /// below the segment's document count.
    #[track_caller]
    pub fn add_term(&mut self, term: &str, postings: &[(u32, u32)]) {
        self.add_term_with_lengths(term, postings, &[]);
    }

    /// Adds one term and its posting list, recording document lengths.
    ///
    /// `doc_lengths` is indexed by doc id (the posting document's length in
    /// this field) and lets the block index carry the statistics Block-Max
    /// WAND needs (see [`BlockMeta`]); a missing or zero entry is recorded as
    /// unknown. The encoded bytes are identical to [`add_term`](Self::add_term).
    ///
    /// # Panics
    ///
    /// Same as [`add_term`](Self::add_term): when a term is not in strictly
    /// increasing byte order, when the posting doc ids are not strictly
    /// increasing, or when a doc id is not below the segment's document count.
    #[track_caller]
    pub fn add_term_with_lengths(
        &mut self,
        term: &str,
        postings: &[(u32, u32)],
        doc_lengths: &[u32],
    ) {
        self.check_term_order(term);
        self.check_doc_ids(postings.iter().map(|&(doc_id, _tf)| doc_id));
        let (encoded, index) = encode_blocks_with_lengths(postings, doc_lengths);
        self.push_term(term, &encoded, &index, postings.len(), false);
    }

    /// Adds one term and its position-aware posting list.
    ///
    /// Each `(doc_id, positions)` pair must have strictly increasing positions;
    /// doc ids follow the same rules as [`SegmentWriter::add_term`].
    ///
    /// # Panics
    ///
    /// Panics when a term is not in strictly increasing byte order, when the
    /// posting doc ids are not strictly increasing, when a position list is not
    /// strictly increasing, or when a doc id is not below the segment's
    /// document count.
    #[track_caller]
    pub fn add_term_with_positions(&mut self, term: &str, postings: &[(u32, Vec<u32>)]) {
        self.add_term_with_positions_and_lengths(term, postings, &[]);
    }

    /// Adds one term and its position-aware posting list, recording document
    /// lengths.
    ///
    /// See [`add_term_with_lengths`](Self::add_term_with_lengths) for
    /// `doc_lengths`; the encoded bytes are identical to
    /// [`add_term_with_positions`](Self::add_term_with_positions).
    ///
    /// # Panics
    ///
    /// Same as [`add_term_with_positions`](Self::add_term_with_positions).
    #[track_caller]
    pub fn add_term_with_positions_and_lengths(
        &mut self,
        term: &str,
        postings: &[(u32, Vec<u32>)],
        doc_lengths: &[u32],
    ) {
        self.check_term_order(term);
        self.check_doc_ids(postings.iter().map(|(doc_id, _)| *doc_id));
        for (doc_id, positions) in postings {
            assert!(
                positions.windows(2).all(|window| window[0] < window[1]),
                "positions of doc {doc_id} must strictly increase"
            );
        }
        let (encoded, index) = encode_blocks_with_positions_and_lengths(postings, doc_lengths);
        self.push_term(term, &encoded, &index, postings.len(), true);
    }

    /// Enforces strictly increasing term order.
    #[track_caller]
    fn check_term_order(&self, term: &str) {
        if let Some(previous) = &self.last_term {
            assert!(
                previous.as_str() < term,
                "terms must be added in strictly increasing byte order, got {previous:?} then {term:?}"
            );
        }
    }

    /// Enforces strictly increasing doc ids below the document count.
    #[track_caller]
    fn check_doc_ids(&self, doc_ids: impl IntoIterator<Item = u32>) {
        let mut previous_doc = None;
        for doc_id in doc_ids {
            assert!(
                doc_id < self.meta.doc_count,
                "doc id {doc_id} is not below doc_count {}",
                self.meta.doc_count
            );
            if let Some(previous) = previous_doc {
                assert!(
                    doc_id > previous,
                    "posting doc ids must strictly increase, got {previous} then {doc_id}"
                );
            }
            previous_doc = Some(doc_id);
        }
    }

    /// Records one encoded term and its block metadata.
    fn push_term(
        &mut self,
        term: &str,
        encoded: &[u8],
        index: &BlockIndex,
        posting_count: usize,
        has_positions: bool,
    ) {
        let posting_offset = u64::try_from(self.postings.len()).expect("postings size fits u64");
        let posting_len = u64::try_from(encoded.len()).expect("posting list size fits u64");
        let doc_freq = u32::try_from(posting_count).expect("posting list length fits u32");
        self.postings.extend_from_slice(encoded);
        self.blocks.extend_from_slice(index.blocks());
        self.has_positions |= has_positions;
        self.entries.push(WriterTerm {
            term: term.to_owned(),
            posting_offset,
            posting_len,
            doc_freq,
            has_positions,
        });
        self.last_term = Some(term.to_owned());
    }

    /// Writes the data file and the manifest, returning a summary.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Io`] when a file cannot be written and
    /// [`SegmentError::Corrupt`] if the accumulated sections overflow the
    /// footer's 64-bit offsets.
    ///
    /// # Panics
    ///
    /// Panics only if one term, the posting list length, or the term count
    /// exceeds `u32::MAX`, which cannot happen for a segment that fits in
    /// memory.
    pub fn finish(self) -> Result<SegmentSummary, SegmentError> {
        let mut dictionary = Vec::new();
        for entry in &self.entries {
            let term_len = u32::try_from(entry.term.len()).expect("term length fits u32");
            dictionary.extend_from_slice(&term_len.to_le_bytes());
            dictionary.extend_from_slice(entry.term.as_bytes());
            dictionary.extend_from_slice(&entry.posting_offset.to_le_bytes());
            dictionary.extend_from_slice(&entry.posting_len.to_le_bytes());
            dictionary.extend_from_slice(&entry.doc_freq.to_le_bytes());
            dictionary.push(if entry.has_positions {
                TERM_FLAG_POSITIONS
            } else {
                0
            });
        }

        let mut block_meta = Vec::with_capacity(self.blocks.len() * BLOCK_META_SIZE);
        for block in &self.blocks {
            block_meta.extend_from_slice(&block.first_doc_id.to_le_bytes());
            block_meta.extend_from_slice(
                &u64::try_from(block.byte_offset)
                    .expect("block offset fits u64")
                    .to_le_bytes(),
            );
            block_meta.extend_from_slice(&block.max_tf.to_le_bytes());
            block_meta.extend_from_slice(&block.min_doc_len.to_le_bytes());
        }

        let dictionary_offset = u64::try_from(HEADER_SIZE).expect("header size fits u64");
        let dictionary_len = u64::try_from(dictionary.len()).expect("dictionary size fits u64");
        let postings_offset = dictionary_offset + dictionary_len;
        let postings_len = u64::try_from(self.postings.len()).expect("postings size fits u64");
        let block_meta_offset = postings_offset + postings_len;
        let block_meta_len = u64::try_from(block_meta.len()).expect("block meta size fits u64");
        let footer_offset = block_meta_offset
            .checked_add(block_meta_len)
            .ok_or(SegmentError::Corrupt("segment exceeds 64-bit offsets"))?;
        let term_count = u32::try_from(self.entries.len()).expect("term count fits u32");

        let capacity = usize::try_from(footer_offset)
            .expect("segment offsets fit usize")
            .checked_add(FOOTER_SIZE)
            .ok_or(SegmentError::Corrupt("segment exceeds usize"))?;
        let mut file = Vec::with_capacity(capacity);
        let flags = if self.has_positions {
            FLAG_POSITIONS
        } else {
            0
        };
        file.extend_from_slice(&SEGMENT_MAGIC);
        file.extend_from_slice(&self.meta.format_version.to_le_bytes());
        file.extend_from_slice(&flags.to_le_bytes());
        file.extend_from_slice(&self.meta.doc_count.to_le_bytes());
        file.extend_from_slice(&dictionary);
        file.extend_from_slice(&self.postings);
        file.extend_from_slice(&block_meta);
        debug_assert_eq!(
            u64::try_from(file.len()).expect("file length fits u64"),
            footer_offset
        );

        let checksum = crc32(&file);
        file.extend_from_slice(&FOOTER_MAGIC);
        file.extend_from_slice(&dictionary_offset.to_le_bytes());
        file.extend_from_slice(&dictionary_len.to_le_bytes());
        file.extend_from_slice(&postings_offset.to_le_bytes());
        file.extend_from_slice(&postings_len.to_le_bytes());
        file.extend_from_slice(&block_meta_offset.to_le_bytes());
        file.extend_from_slice(&block_meta_len.to_le_bytes());
        file.extend_from_slice(&term_count.to_le_bytes());
        file.extend_from_slice(&checksum.to_le_bytes());

        let data_size = u64::try_from(file.len()).expect("file length fits u64");
        let block_count = u64::try_from(self.blocks.len()).expect("block count fits u64");
        let manifest = SegmentManifest {
            format_version: self.meta.format_version,
            flags,
            positions: self.has_positions,
            doc_count: self.meta.doc_count,
            term_count,
            block_count,
            data_size,
            data_crc32: checksum,
            dictionary_size: dictionary_len,
            postings_size: postings_len,
            block_meta_size: block_meta_len,
        };

        fs::write(self.dir.join(SEGMENT_FILE), &file)?;
        fs::write(self.dir.join(MANIFEST_FILE), manifest.render())?;

        Ok(SegmentSummary {
            format_version: self.meta.format_version,
            doc_count: self.meta.doc_count,
            term_count,
            block_count,
            data_size,
            data_crc32: checksum,
        })
    }
}
