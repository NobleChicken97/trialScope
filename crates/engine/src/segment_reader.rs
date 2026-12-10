//! Read-only access to one immutable segment directory.
//!
//! [`SegmentReader::open`] validates the whole data file before serving any
//! query: magic, format version, flags, section offsets, and the CRC-32 of
//! every byte before the footer. Any mismatch is a hard error; malformed
//! input never panics.
//!
//! The data file is mapped read-only with `memmap2` instead of being read
//! into a `Vec<u8>`: segment bytes stay file-backed page cache that the
//! kernel can reclaim under memory pressure, and opening does not duplicate
//! the file on the heap. The mapping is the only `unsafe` operation in the
//! crate; [`SegmentReader::open_file`] documents why it is sound.

use std::fs;
use std::ops::Range;
use std::path::Path;

use memmap2::Mmap;
#[cfg(unix)]
use memmap2::{Advice, UncheckedAdvice};

use crate::postings::{
    BlockIndex, BlockMeta, POSTINGS_PER_BLOCK, decode_postings, decode_postings_with_positions,
};
use crate::segment::{
    BLOCK_META_SIZE, FLAG_POSITIONS, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_SIZE,
    OLDEST_READ_VERSION, SEGMENT_FILE, SEGMENT_MAGIC, SegmentError, TERM_FLAG_POSITIONS, crc32,
};

/// Size in bytes of a version 2 block metadata entry.
///
/// Version 2 stored `first doc id u32, byte offset u64, max score f32`; the
/// max score was reserved and never filled in, so the reader reports the
/// statistics as unknown.
const V2_BLOCK_META_SIZE: usize = 16;

/// One entry of the term dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermEntry {
    /// The term, decoded from UTF-8.
    pub term: String,
    /// Byte offset of the term's posting list from the postings section start.
    pub posting_offset: u64,
    /// Length in bytes of the term's posting list.
    pub posting_len: u64,
    /// Number of postings (documents) for the term.
    pub doc_freq: u32,
    /// Whether the posting list carries token positions.
    pub has_positions: bool,
}

/// Bounded cursor over one section of the segment file.
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    /// Starts a cursor at the beginning of `bytes`.
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    /// Takes the next `len` bytes, or reports truncation.
    fn take(&mut self, len: usize) -> Result<&'a [u8], SegmentError> {
        let end = self
            .position
            .checked_add(len)
            .ok_or(SegmentError::Truncated)?;
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or(SegmentError::Truncated)?;
        self.position = end;
        Ok(slice)
    }

    /// Reads one little-endian `u32`.
    fn u32(&mut self) -> Result<u32, SegmentError> {
        let bytes = self.take(4)?;
        let array: [u8; 4] = bytes.try_into().map_err(|_| SegmentError::Truncated)?;
        Ok(u32::from_le_bytes(array))
    }

    /// Reads one little-endian `u64`.
    fn u64(&mut self) -> Result<u64, SegmentError> {
        let bytes = self.take(8)?;
        let array: [u8; 8] = bytes.try_into().map_err(|_| SegmentError::Truncated)?;
        Ok(u64::from_le_bytes(array))
    }

    /// Returns `true` when every byte was consumed.
    fn is_empty(&self) -> bool {
        self.position == self.bytes.len()
    }
}

/// Parsed footer fields.
struct Footer {
    /// Byte offset of the dictionary section.
    dictionary_offset: usize,
    /// Length of the dictionary section.
    dictionary_len: usize,
    /// Byte offset of the postings section.
    postings_offset: usize,
    /// Length of the postings section.
    postings_len: usize,
    /// Byte offset of the block metadata section.
    block_meta_offset: usize,
    /// Length of the block metadata section.
    block_meta_len: usize,
    /// Number of dictionary entries.
    term_count: u32,
    /// Stored CRC-32 of the content.
    checksum: u32,
}

/// Converts a stored 64-bit section offset to `usize`.
fn to_usize(value: u64) -> Result<usize, SegmentError> {
    usize::try_from(value).map_err(|_| SegmentError::Corrupt("section offset does not fit usize"))
}

/// Whole pages of `0..file_len` that lie strictly outside `postings`.
///
/// `madvise` works on pages, so a range that shares a page with `postings`
/// would drop live bytes when the kernel rounds it outward. Both ranges are
/// therefore rounded inward; the two boundary pages stay mapped.
#[cfg(unix)]
fn unused_page_ranges(postings: &Range<usize>, file_len: usize, page: usize) -> [Range<usize>; 2] {
    let round_up = |value: usize| value.div_ceil(page) * page;
    let round_down = |value: usize| value / page * page;
    [
        // Header and dictionary: parsed into owned values by `from_map`.
        0..round_down(postings.start),
        // Block metadata and footer: likewise owned after parsing.
        round_up(postings.end)..round_down(file_len),
    ]
}

/// Advises the kernel to drop the mapped pages that no longer hold live data.
///
/// Parsing copies the dictionary and the block metadata into owned vectors,
/// so after `from_map` only the postings section is read from the mapping.
/// Best effort: `madvise` is a hint, and a failure never affects correctness.
#[cfg(unix)]
fn drop_unused_pages(map: &Mmap, postings: &Range<usize>) {
    // Without the page size the ranges cannot be aligned inward.
    let Some(page) = page_size() else {
        return;
    };
    for range in unused_page_ranges(postings, map.len(), page) {
        if range.start < range.end {
            // SAFETY: MADV_DONTNEED is "unchecked" because on an anonymous
            // private mapping it zero-fills the pages. This mapping is a
            // read-only private mapping of an immutable file, and `range`
            // lies strictly outside the postings section: after parsing, the
            // reader holds no slice into these bytes (the dictionary and the
            // block metadata are owned vectors), so no live borrow observes
            // them. Even a repeated read would repopulate from the file.
            #[allow(unsafe_code)]
            unsafe {
                let _ =
                    map.unchecked_advise_range(UncheckedAdvice::DontNeed, range.start, range.len());
            }
        }
    }
}

/// Page size of the running kernel, or `None` when it cannot be determined.
///
/// std exposes no page-size constant; on Linux the auxiliary vector carries
/// `AT_PAGESZ` as a native-word pair.
#[cfg(target_os = "linux")]
fn page_size() -> Option<usize> {
    /// `AT_PAGESZ` from `<elf.h>`.
    const AT_PAGESZ: usize = 6;
    /// `AT_NULL` terminates the vector.
    const AT_NULL: usize = 0;
    let auxv = fs::read("/proc/self/auxv").ok()?;
    let word = std::mem::size_of::<usize>();
    for pair in auxv.chunks_exact(2 * word) {
        let key = usize::from_ne_bytes(pair[..word].try_into().ok()?);
        if key == AT_NULL {
            break;
        }
        if key == AT_PAGESZ {
            let value = usize::from_ne_bytes(pair[word..].try_into().ok()?);
            return (value != 0).then_some(value);
        }
    }
    None
}

/// Other Unix systems expose no portable page-size source here, so the
/// post-parse advice is skipped; the mapping still works without it.
#[cfg(all(unix, not(target_os = "linux")))]
fn page_size() -> Option<usize> {
    None
}

/// Read-only handle on one immutable segment.
#[derive(Debug)]
#[allow(clippy::module_name_repetitions)]
pub struct SegmentReader {
    /// Document count from the header.
    doc_count: u32,
    /// Term dictionary, sorted by term bytes.
    terms: Vec<TermEntry>,
    /// Read-only mapping of the whole segment data file. It owns its pages,
    /// so no other field borrows from it and the reader stays movable.
    map: Mmap,
    /// Byte range of the postings section inside `map`.
    postings: Range<usize>,
    /// Block metadata, grouped by term in dictionary order.
    blocks: Vec<BlockMeta>,
    /// Start index into `blocks` per term; `block_starts[len]` is the total.
    block_starts: Vec<usize>,
}

impl SegmentReader {
    /// Opens the segment stored in directory `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError`] when the data file is missing, malformed, or
    /// fails its checksum.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, SegmentError> {
        Self::open_file(dir.as_ref().join(SEGMENT_FILE))
    }

    /// Opens the segment data file at `path`.
    ///
    /// The file is mapped read-only; all validation runs on the mapping
    /// before the reader is returned.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError`] when the file is missing, malformed, or fails
    /// its checksum.
    pub fn open_file(path: impl AsRef<Path>) -> Result<Self, SegmentError> {
        let file = fs::File::open(path)?;
        if file.metadata()?.len() == 0 {
            // `mmap` refuses a zero-length file; an empty segment is truncated.
            return Err(SegmentError::Truncated);
        }
        // SAFETY: `Mmap::map` requires the file not to be mutated for as long
        // as the mapping lives. Segment data files are immutable once written:
        // `SegmentWriter::finish` builds the whole file in memory and writes it
        // with one `fs::write`, and a new index version is a new directory
        // activated through a pointer file, never an in-place rewrite. This
        // process only reads the mapping, and the mapping keeps its own
        // reference to the pages, so it stays valid after `file` is dropped
        // (on Unix even after the path is unlinked).
        #[allow(unsafe_code)]
        let map = unsafe { Mmap::map(&file)? };
        drop(file);
        Self::from_map(map)
    }

    /// Parses and validates a complete mapped segment data file.
    ///
    /// The order is deliberate: fixed-size structure first, then layout,
    /// then the checksum, then the sections it protects.
    fn from_map(map: Mmap) -> Result<Self, SegmentError> {
        let bytes: &[u8] = &map;
        if bytes.len() < HEADER_SIZE + FOOTER_SIZE {
            return Err(SegmentError::Truncated);
        }
        let (format_version, doc_count, flags) = Self::parse_header(bytes)?;
        let footer_offset = bytes.len() - FOOTER_SIZE;
        let footer = Self::parse_footer(bytes, footer_offset)?;
        Self::validate_layout(&footer, footer_offset)?;

        let computed = crc32(&bytes[..footer_offset]);
        if computed != footer.checksum {
            return Err(SegmentError::ChecksumMismatch {
                expected: footer.checksum,
                computed,
            });
        }

        let dictionary_bytes = bytes
            .get(footer.dictionary_offset..footer.postings_offset)
            .ok_or(SegmentError::Corrupt(
                "dictionary range is outside the file",
            ))?;
        let terms = Self::parse_dictionary(
            dictionary_bytes,
            footer.term_count,
            footer.postings_len,
            flags,
        )?;
        let postings = footer.postings_offset..footer.block_meta_offset;
        let block_meta_bytes =
            bytes
                .get(footer.block_meta_offset..footer_offset)
                .ok_or(SegmentError::Corrupt(
                    "block meta range is outside the file",
                ))?;
        let blocks = Self::parse_blocks(block_meta_bytes, format_version)?;
        let block_starts = Self::block_starts(&terms, &blocks, doc_count)?;

        let reader = Self {
            doc_count,
            terms,
            map,
            postings,
            blocks,
            block_starts,
        };
        #[cfg(unix)]
        {
            // The checksum pass above read the file sequentially, so readahead
            // was useful there; queries afterwards binary-search the dictionary
            // and jump between posting lists, so tell the kernel not to
            // read ahead. Best effort: madvise is a performance hint, and a
            // failure never affects correctness.
            let _ = reader.map.advise(Advice::Random);
            // Only the postings section is still read through the mapping;
            // the dictionary and block metadata now live on the heap.
            drop_unused_pages(&reader.map, &reader.postings);
        }
        Ok(reader)
    }

    /// Validates the fixed header and returns the format version, the document
    /// count and the flags.
    fn parse_header(bytes: &[u8]) -> Result<(u32, u32, u32), SegmentError> {
        let mut header = Cursor::new(&bytes[..HEADER_SIZE]);
        let magic: [u8; 4] = header
            .take(4)?
            .try_into()
            .map_err(|_| SegmentError::Truncated)?;
        if magic != SEGMENT_MAGIC {
            return Err(SegmentError::BadMagic { found: magic });
        }
        let format_version = header.u32()?;
        if !(OLDEST_READ_VERSION..=FORMAT_VERSION).contains(&format_version) {
            return Err(SegmentError::UnsupportedVersion {
                found: format_version,
                supported: FORMAT_VERSION,
            });
        }
        let flags = header.u32()?;
        if flags & !FLAG_POSITIONS != 0 {
            return Err(SegmentError::UnsupportedFlags(flags));
        }
        let doc_count = header.u32()?;
        Ok((format_version, doc_count, flags))
    }

    /// Parses the fixed footer.
    fn parse_footer(bytes: &[u8], footer_offset: usize) -> Result<Footer, SegmentError> {
        let mut footer = Cursor::new(&bytes[footer_offset..]);
        let footer_magic: [u8; 4] = footer
            .take(4)?
            .try_into()
            .map_err(|_| SegmentError::Truncated)?;
        if footer_magic != FOOTER_MAGIC {
            return Err(SegmentError::BadFooterMagic);
        }
        Ok(Footer {
            dictionary_offset: to_usize(footer.u64()?)?,
            dictionary_len: to_usize(footer.u64()?)?,
            postings_offset: to_usize(footer.u64()?)?,
            postings_len: to_usize(footer.u64()?)?,
            block_meta_offset: to_usize(footer.u64()?)?,
            block_meta_len: to_usize(footer.u64()?)?,
            term_count: footer.u32()?,
            checksum: footer.u32()?,
        })
    }

    /// Checks that the footer's sections tile the file without gaps.
    fn validate_layout(footer: &Footer, footer_offset: usize) -> Result<(), SegmentError> {
        if footer.dictionary_offset != HEADER_SIZE {
            return Err(SegmentError::Corrupt(
                "the dictionary must start right after the header",
            ));
        }
        if footer.dictionary_offset.checked_add(footer.dictionary_len)
            != Some(footer.postings_offset)
        {
            return Err(SegmentError::Corrupt(
                "dictionary and postings sections are not contiguous",
            ));
        }
        let postings_end = footer
            .postings_offset
            .checked_add(footer.postings_len)
            .ok_or(SegmentError::Corrupt("postings section overflows usize"))?;
        if postings_end != footer.block_meta_offset {
            return Err(SegmentError::Corrupt(
                "postings and block meta sections are not contiguous",
            ));
        }
        let block_meta_end = footer
            .block_meta_offset
            .checked_add(footer.block_meta_len)
            .ok_or(SegmentError::Corrupt("block meta section overflows usize"))?;
        if block_meta_end != footer_offset {
            return Err(SegmentError::Corrupt("sections do not end at the footer"));
        }
        Ok(())
    }

    /// Builds the per-term block starts and validates the block metadata.
    fn block_starts(
        terms: &[TermEntry],
        blocks: &[BlockMeta],
        doc_count: u32,
    ) -> Result<Vec<usize>, SegmentError> {
        let block_size = u32::try_from(POSTINGS_PER_BLOCK).expect("block size fits u32");
        let mut starts: Vec<usize> = Vec::with_capacity(terms.len() + 1);
        starts.push(0);
        for entry in terms {
            let blocks_for_term = usize::try_from(entry.doc_freq.div_ceil(block_size))
                .expect("block count fits usize");
            let next = starts
                .last()
                .copied()
                .expect("the first block start is pushed above")
                .checked_add(blocks_for_term)
                .ok_or(SegmentError::Corrupt("block index overflows usize"))?;
            starts.push(next);
        }
        if starts.last().copied() != Some(blocks.len()) {
            return Err(SegmentError::Corrupt(
                "block metadata count does not match the dictionary",
            ));
        }

        for (term_index, entry) in terms.iter().enumerate() {
            let term_blocks = blocks
                .get(starts[term_index]..starts[term_index + 1])
                .ok_or(SegmentError::Corrupt("block range is outside the section"))?;
            let mut previous_offset = None;
            for block in term_blocks {
                if block.first_doc_id >= doc_count {
                    return Err(SegmentError::Corrupt(
                        "block first doc id is not below the document count",
                    ));
                }
                let offset = u64::try_from(block.byte_offset)
                    .map_err(|_| SegmentError::Corrupt("block offset does not fit u64"))?;
                if offset >= entry.posting_len {
                    return Err(SegmentError::Corrupt(
                        "block offset is outside the term's posting list",
                    ));
                }
                match previous_offset {
                    Some(previous) if offset <= previous => {
                        return Err(SegmentError::Corrupt(
                            "block offsets are not strictly increasing",
                        ));
                    }
                    None if offset != 0 => {
                        return Err(SegmentError::Corrupt(
                            "the first block of a term must start at offset zero",
                        ));
                    }
                    _ => {}
                }
                previous_offset = Some(offset);
            }
        }
        Ok(starts)
    }

    /// Parses the dictionary section.
    fn parse_dictionary(
        bytes: &[u8],
        term_count: u32,
        postings_section_len: usize,
        header_flags: u32,
    ) -> Result<Vec<TermEntry>, SegmentError> {
        // Each entry needs at least a term-length u32, the two u64 posting
        // fields, a doc-frequency u32 and the flags byte.
        const MIN_TERM_ENTRY_SIZE: usize = 4 + 8 + 8 + 4 + 1;
        let capacity = usize::try_from(term_count)
            .map_err(|_| SegmentError::Corrupt("term count fits usize"))?;
        // The footer's term count is not covered by the checksum, so bound it
        // by the section size before allocating from it: a corrupted count
        // must be a clean error, never an allocation failure.
        if capacity > bytes.len() / MIN_TERM_ENTRY_SIZE {
            return Err(SegmentError::Corrupt(
                "term count exceeds what the dictionary section can hold",
            ));
        }
        let mut cursor = Cursor::new(bytes);
        let mut terms: Vec<TermEntry> = Vec::with_capacity(capacity);
        for _ in 0..term_count {
            let term_len = to_usize(u64::from(cursor.u32()?))?;
            let term_bytes = cursor.take(term_len)?;
            let term = std::str::from_utf8(term_bytes)
                .map_err(|_| SegmentError::Corrupt("term is not valid UTF-8"))?
                .to_owned();
            let posting_offset = cursor.u64()?;
            let posting_len = cursor.u64()?;
            let doc_freq = cursor.u32()?;
            let term_flags = cursor.take(1)?[0];
            if term_flags & !TERM_FLAG_POSITIONS != 0 {
                return Err(SegmentError::Corrupt("unknown term flags"));
            }
            let has_positions = term_flags & TERM_FLAG_POSITIONS != 0;
            if has_positions && header_flags & FLAG_POSITIONS == 0 {
                return Err(SegmentError::Corrupt(
                    "term carries positions but the header does not announce them",
                ));
            }
            if let Some(previous) = terms.last()
                && previous.term >= term
            {
                return Err(SegmentError::Corrupt("terms are not strictly increasing"));
            }
            let end = posting_offset
                .checked_add(posting_len)
                .ok_or(SegmentError::Corrupt("posting range overflows u64"))?;
            if end > u64::try_from(postings_section_len).expect("postings length fits u64") {
                return Err(SegmentError::Corrupt(
                    "posting range is outside the postings section",
                ));
            }
            terms.push(TermEntry {
                term,
                posting_offset,
                posting_len,
                doc_freq,
                has_positions,
            });
        }
        if !cursor.is_empty() {
            return Err(SegmentError::Corrupt("dictionary has trailing bytes"));
        }
        Ok(terms)
    }

    /// Parses the block metadata section of a file with `format_version`.
    fn parse_blocks(bytes: &[u8], format_version: u32) -> Result<Vec<BlockMeta>, SegmentError> {
        let entry_size = if format_version >= 3 {
            BLOCK_META_SIZE
        } else {
            V2_BLOCK_META_SIZE
        };
        if !bytes.len().is_multiple_of(entry_size) {
            return Err(SegmentError::Corrupt(
                "block meta section is not a multiple of the entry size",
            ));
        }
        let count = bytes.len() / entry_size;
        let mut cursor = Cursor::new(bytes);
        let mut blocks = Vec::with_capacity(count);
        for _ in 0..count {
            let first_doc_id = cursor.u32()?;
            let byte_offset = to_usize(cursor.u64()?)?;
            if format_version >= 3 {
                let max_tf = cursor.u32()?;
                let min_doc_len = cursor.u32()?;
                blocks.push(BlockMeta {
                    first_doc_id,
                    byte_offset,
                    max_tf,
                    min_doc_len,
                });
            } else {
                // Version 2 reserved a max-score f32 that was never filled in.
                let _reserved_max_score = cursor.u32()?;
                blocks.push(BlockMeta {
                    first_doc_id,
                    byte_offset,
                    max_tf: 0,
                    min_doc_len: 0,
                });
            }
        }
        Ok(blocks)
    }

    /// Index of `term` in the dictionary.
    fn term_index(&self, term: &str) -> Option<usize> {
        self.terms
            .binary_search_by(|entry| entry.term.as_str().cmp(term))
            .ok()
    }

    /// Number of documents covered by the segment.
    #[must_use]
    pub fn doc_count(&self) -> u32 {
        self.doc_count
    }

    /// Number of terms in the dictionary.
    #[must_use]
    pub fn term_count(&self) -> usize {
        self.terms.len()
    }

    /// All dictionary entries, sorted by term bytes.
    #[must_use]
    pub fn terms(&self) -> &[TermEntry] {
        &self.terms
    }

    /// Iterates over the terms in byte order.
    pub fn iter_terms(&self) -> impl Iterator<Item = &str> {
        self.terms.iter().map(|entry| entry.term.as_str())
    }

    /// Looks up one term in the dictionary with a binary search.
    #[must_use]
    pub fn term(&self, term: &str) -> Option<&TermEntry> {
        self.term_index(term).map(|index| &self.terms[index])
    }

    /// Document frequency of `term`, or zero when it is absent.
    #[must_use]
    pub fn doc_freq(&self, term: &str) -> u32 {
        self.term(term).map_or(0, |entry| entry.doc_freq)
    }

    /// Decodes the posting list of `term` into `(doc_id, tf)` pairs.
    ///
    /// Returns an empty vector when the term is absent. Position-aware terms
    /// yield their term frequency as the number of stored positions. The result
    /// is checked against the stored document frequency and the segment's
    /// document count.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Decode`] when the posting bytes are malformed
    /// and [`SegmentError::Corrupt`] when they disagree with the dictionary or
    /// the header.
    pub fn postings(&self, term: &str) -> Result<Vec<(u32, u32)>, SegmentError> {
        let Some(entry) = self.term(term) else {
            return Ok(Vec::new());
        };
        let slice = self.posting_slice(entry)?;
        let decoded = if entry.has_positions {
            decode_postings_with_positions(slice)?
                .into_iter()
                .map(|(doc_id, positions)| {
                    let tf = u32::try_from(positions.len()).map_err(|_| {
                        SegmentError::Corrupt("position count is longer than u32::MAX")
                    })?;
                    Ok((doc_id, tf))
                })
                .collect::<Result<Vec<_>, SegmentError>>()?
        } else {
            decode_postings(slice)?
        };
        self.validate_postings(
            entry,
            decoded.iter().map(|&(doc_id, _)| doc_id),
            decoded.len(),
        )?;
        Ok(decoded)
    }

    /// Decodes the posting list of `term` including token positions.
    ///
    /// Returns an empty vector when the term is absent. Terms stored without
    /// positions yield one `(doc_id, Vec::new())` pair per document: check
    /// [`TermEntry::has_positions`] (via [`SegmentReader::term`]) before
    /// treating the result as phrases.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Decode`] when the posting bytes are malformed
    /// and [`SegmentError::Corrupt`] when they disagree with the dictionary or
    /// the header.
    pub fn postings_with_positions(
        &self,
        term: &str,
    ) -> Result<Vec<(u32, Vec<u32>)>, SegmentError> {
        let Some(entry) = self.term(term) else {
            return Ok(Vec::new());
        };
        let slice = self.posting_slice(entry)?;
        let decoded = if entry.has_positions {
            decode_postings_with_positions(slice)?
        } else {
            decode_postings(slice)?
                .into_iter()
                .map(|(doc_id, _tf)| (doc_id, Vec::new()))
                .collect()
        };
        self.validate_postings(
            entry,
            decoded.iter().map(|(doc_id, _)| *doc_id),
            decoded.len(),
        )?;
        Ok(decoded)
    }

    /// Bounds-checked byte slice of `entry`'s posting list inside the mapping.
    ///
    /// A block cursor decodes one `byte_offset` range of this slice at a time
    /// instead of the whole list.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Corrupt`] when the dictionary range is outside
    /// the posting section.
    pub fn posting_slice(&self, entry: &TermEntry) -> Result<&[u8], SegmentError> {
        let start = to_usize(entry.posting_offset)?;
        let len = to_usize(entry.posting_len)?;
        let offset = self
            .postings
            .start
            .checked_add(start)
            .ok_or(SegmentError::Corrupt("posting range overflows usize"))?;
        let end = offset
            .checked_add(len)
            .ok_or(SegmentError::Corrupt("posting range overflows usize"))?;
        if end > self.postings.end {
            return Err(SegmentError::Corrupt(
                "posting range is outside the section",
            ));
        }
        self.map
            .get(offset..end)
            .ok_or(SegmentError::Corrupt("posting range is outside the file"))
    }

    /// Checks a decoded posting list against the dictionary and the header.
    fn validate_postings(
        &self,
        entry: &TermEntry,
        doc_ids: impl Iterator<Item = u32>,
        posting_count: usize,
    ) -> Result<(), SegmentError> {
        let decoded_len = u32::try_from(posting_count)
            .map_err(|_| SegmentError::Corrupt("posting list is longer than u32::MAX"))?;
        if decoded_len != entry.doc_freq {
            return Err(SegmentError::Corrupt(
                "document frequency does not match the posting list",
            ));
        }
        for doc_id in doc_ids {
            if doc_id >= self.doc_count {
                return Err(SegmentError::Corrupt(
                    "posting doc id is not below the document count",
                ));
            }
        }
        Ok(())
    }

    /// Block index of `term`, or an empty index when it is absent.
    #[must_use]
    pub fn block_index(&self, term: &str) -> BlockIndex {
        let Some(index) = self.term_index(term) else {
            return BlockIndex::default();
        };
        let start = self.block_starts[index];
        let end = self.block_starts[index + 1];
        let Some(blocks) = self.blocks.get(start..end) else {
            return BlockIndex::default();
        };
        BlockIndex::from_blocks(blocks.to_vec())
    }

    /// Block metadata of `term` as a borrowed slice (no copy), or an empty
    /// slice when the term is absent.
    ///
    /// This is what the segment Block-Max WAND cursor reads: the raw
    /// `max_tf` / `min_doc_len` statistics become a query-time block bound
    /// without touching the postings.
    #[must_use]
    pub fn blocks_for_term(&self, term: &str) -> &[BlockMeta] {
        let Some(index) = self.term_index(term) else {
            return &[];
        };
        self.blocks
            .get(self.block_starts[index]..self.block_starts[index + 1])
            .unwrap_or(&[])
    }

    /// Decodes one [`POSTINGS_PER_BLOCK`]-posting block of `term` into
    /// `(doc_id, tf)` pairs.
    ///
    /// The block is addressed by its byte offset (stored in the block
    /// metadata), and its first document id is taken from
    /// [`BlockMeta::first_doc_id`]; the first stored delta is the gap from the
    /// previous block and is therefore ignored. That is what makes blocks
    /// independently addressable without decoding the preceding ones.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError`] when the term is absent, the block index is
    /// out of range, or the block bytes are malformed.
    pub fn decode_block(
        &self,
        entry: &TermEntry,
        block: usize,
    ) -> Result<Vec<(u32, u32)>, SegmentError> {
        let bytes = self.posting_slice(entry)?;
        let blocks = self.blocks_for_entry(entry);
        let Some(meta) = blocks.get(block) else {
            return Err(SegmentError::Corrupt("block index is out of range"));
        };
        let end = blocks
            .get(block + 1)
            .map_or(bytes.len(), |next| next.byte_offset);
        let slice = bytes
            .get(meta.byte_offset..end)
            .ok_or(SegmentError::Corrupt(
                "posting block is outside the section",
            ))?;
        crate::postings::decode_block(slice, meta.first_doc_id, entry.has_positions)
            .map_err(SegmentError::from)
    }

    /// Decodes one posting block of `term` including token positions.
    ///
    /// Terms stored without positions yield one `(doc_id, Vec::new())` pair
    /// per posting; callers checking phrase adjacency must verify
    /// [`TermEntry::has_positions`] first.
    ///
    /// # Errors
    ///
    /// Same as [`decode_block`](Self::decode_block).
    pub fn decode_block_with_positions(
        &self,
        entry: &TermEntry,
        block: usize,
    ) -> Result<Vec<(u32, Vec<u32>)>, SegmentError> {
        let bytes = self.posting_slice(entry)?;
        let blocks = self.blocks_for_entry(entry);
        let Some(meta) = blocks.get(block) else {
            return Err(SegmentError::Corrupt("block index is out of range"));
        };
        let end = blocks
            .get(block + 1)
            .map_or(bytes.len(), |next| next.byte_offset);
        let slice = bytes
            .get(meta.byte_offset..end)
            .ok_or(SegmentError::Corrupt(
                "posting block is outside the section",
            ))?;
        crate::postings::decode_block_with_positions(slice, meta.first_doc_id)
            .map_err(SegmentError::from)
    }

    /// Decodes only the document ids of `term`, skipping term frequencies and
    /// positions.
    ///
    /// Used by the document-frequency union scan, which never needs the
    /// statistics: skipping the position varints is what makes an exact global
    /// df pass cheap enough to run once per term.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Decode`] when the posting bytes are malformed
    /// and [`SegmentError::Corrupt`] when the decoded count disagrees with the
    /// dictionary.
    pub fn posting_doc_ids(&self, term: &str) -> Result<Vec<u32>, SegmentError> {
        let Some(entry) = self.term(term) else {
            return Ok(Vec::new());
        };
        let slice = self.posting_slice(entry)?;
        let doc_ids = crate::postings::decode_doc_ids(slice, entry.has_positions)
            .map_err(SegmentError::from)?;
        let count = u32::try_from(doc_ids.len())
            .map_err(|_| SegmentError::Corrupt("posting list is longer than u32::MAX"))?;
        if count != entry.doc_freq {
            return Err(SegmentError::Corrupt(
                "document frequency does not match the posting list",
            ));
        }
        Ok(doc_ids)
    }

    /// Block metadata belonging to `entry`.
    ///
    /// Looks the entry up by its term bytes; the cursor calls this once per
    /// segment and then decodes blocks by index.
    fn blocks_for_entry(&self, entry: &TermEntry) -> &[BlockMeta] {
        self.blocks_for_term(&entry.term)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::unused_page_ranges;
    use std::ops::Range;

    #[test]
    fn unused_page_ranges_never_touch_the_postings_section() {
        let postings: Range<usize> = 12_345..67_890;
        for page in [4096, 16_384, 65_536] {
            for range in unused_page_ranges(&postings, 80_000, page) {
                assert!(
                    range.end <= postings.start || range.start >= postings.end,
                    "{range:?} overlaps {postings:?} with page size {page}"
                );
                assert_eq!(range.start % page, 0, "{range:?} is not page aligned");
                assert_eq!(range.end % page, 0, "{range:?} is not page aligned");
            }
        }
    }

    #[test]
    fn unused_page_ranges_cover_the_whole_pages_outside_postings() {
        let postings: Range<usize> = 12_345..67_890;
        let ranges = unused_page_ranges(&postings, 80_000, 4096);
        assert_eq!(ranges[0], 0..12_288);
        assert_eq!(ranges[1], 69_632..77_824);
    }
}
