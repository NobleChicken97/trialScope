//! In-memory inverted index: the exhaustive reference implementation.
//!
//! This module is the correctness baseline the other retrieval strategies
//! (`MaxScore`, WAND, Block-Max WAND) are compared against. It favors clarity
//! over speed: every term maps to a posting list kept sorted by document ID,
//! and document statistics live in ordered maps so iteration is deterministic
//! regardless of insertion order.
//!
//! Documents are indexed with the crate [tokenizer](crate::tokenize), so
//! indexing and querying share exactly the same normalization.

use std::collections::BTreeMap;

use crate::tokenize;

/// One posting: a document that contains a term and its term frequency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Posting {
    /// Identifier of the document containing the term.
    pub doc_id: u32,
    /// Number of occurrences of the term in that document.
    pub tf: u32,
}

/// In-memory inverted index over tokenized documents.
///
/// Documents are identified by caller-supplied `u32` IDs, which need not be
/// contiguous or added in order. All iteration is ordered by ID, so results
/// are deterministic.
#[derive(Debug, Clone, Default)]
pub struct InMemoryIndex {
    /// Term to posting list, each list sorted by document ID.
    postings: BTreeMap<String, Vec<Posting>>,
    /// Document length in tokens, keyed by document ID.
    doc_lengths: BTreeMap<u32, u32>,
    /// Total number of indexed term occurrences.
    term_count: u64,
}

impl InMemoryIndex {
    /// Creates an empty index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Tokenizes `text` and adds it as document `doc_id`.
    ///
    /// The document length is the number of tokens produced by the
    /// tokenizer, and each term's posting records how often it occurred.
    ///
    /// # Panics
    ///
    /// Panics if `doc_id` is already present. Document IDs are assumed
    /// unique; silently merging or replacing documents would make the term
    /// statistics ambiguous.
    pub fn add_document(&mut self, doc_id: u32, text: &str) {
        assert!(
            !self.doc_lengths.contains_key(&doc_id),
            "document ID {doc_id} was added twice"
        );

        let mut frequencies: BTreeMap<String, u32> = BTreeMap::new();
        for token in tokenize(text) {
            *frequencies.entry(token.term.into_owned()).or_insert(0) += 1;
        }

        let length: u32 = frequencies.values().copied().sum();
        self.doc_lengths.insert(doc_id, length);
        self.term_count += u64::from(length);

        for (term, tf) in frequencies {
            let list = self.postings.entry(term).or_default();
            let position = list.partition_point(|posting| posting.doc_id < doc_id);
            list.insert(position, Posting { doc_id, tf });
        }
    }

    /// Returns the posting list of `term`, sorted by document ID.
    ///
    /// Unknown terms return an empty slice.
    #[must_use]
    pub fn postings(&self, term: &str) -> &[Posting] {
        self.postings.get(term).map_or(&[], Vec::as_slice)
    }

    /// Number of documents in the index.
    #[must_use]
    pub fn doc_count(&self) -> usize {
        self.doc_lengths.len()
    }

    /// Total number of indexed term occurrences (the sum of all document
    /// lengths).
    #[must_use]
    pub fn term_count(&self) -> u64 {
        self.term_count
    }

    /// Number of distinct terms in the vocabulary.
    #[must_use]
    pub fn vocabulary_len(&self) -> usize {
        self.postings.len()
    }

    /// Length of document `doc_id` in tokens, or `None` if it is unknown.
    #[must_use]
    pub fn doc_length(&self, doc_id: u32) -> Option<u32> {
        self.doc_lengths.get(&doc_id).copied()
    }

    /// Number of documents containing `term`.
    #[must_use]
    pub fn document_frequency(&self, term: &str) -> usize {
        self.postings.get(term).map_or(0, Vec::len)
    }

    /// Average document length in tokens, or `0.0` for an empty index.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Token counts stay far below 2^24; f32 is the scoring type.
    pub fn average_document_length(&self) -> f32 {
        if self.doc_lengths.is_empty() {
            return 0.0;
        }
        self.term_count as f32 / self.doc_lengths.len() as f32
    }

    /// Document IDs in ascending order.
    pub fn doc_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.doc_lengths.keys().copied()
    }

    /// Terms in ascending order.
    pub fn terms(&self) -> impl Iterator<Item = &str> {
        self.postings.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::InMemoryIndex;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn postings_stay_sorted_by_doc_id() {
        let mut index = InMemoryIndex::new();
        index.add_document(5, "apple");
        index.add_document(2, "apple apple");
        index.add_document(9, "apple");

        let postings = index.postings("apple");
        let ids: Vec<u32> = postings.iter().map(|posting| posting.doc_id).collect();
        assert_eq!(ids, vec![2, 5, 9]);
        assert_eq!(postings[0].tf, 2);
        assert_eq!(postings[1].tf, 1);
        assert_eq!(postings[2].tf, 1);
    }

    #[test]
    fn tracks_document_lengths_and_statistics() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "alpha beta beta"); // length 3
        index.add_document(1, "gamma"); // length 1

        assert_eq!(index.doc_count(), 2);
        assert_eq!(index.term_count(), 4);
        assert_eq!(index.vocabulary_len(), 3);
        assert_eq!(index.doc_length(0), Some(3));
        assert_eq!(index.doc_length(1), Some(1));
        assert_eq!(index.doc_length(7), None);
        assert_close(index.average_document_length(), 2.0);
        assert_eq!(index.document_frequency("beta"), 1);
        assert_eq!(index.document_frequency("missing"), 0);
        assert_eq!(index.doc_ids().collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(
            index.terms().collect::<Vec<_>>(),
            vec!["alpha", "beta", "gamma"]
        );
    }

    #[test]
    fn tokenizer_normalization_applies_when_indexing() {
        let mut index = InMemoryIndex::new();
        index.add_document(1, "Apple, apple! HER2-positive");

        assert_eq!(index.postings("apple")[0].tf, 2);
        assert_eq!(index.postings("her2-positive")[0].tf, 1);
        assert_eq!(index.doc_length(1), Some(3));
    }

    #[test]
    fn empty_document_counts_with_zero_length() {
        let mut index = InMemoryIndex::new();
        index.add_document(3, "");

        assert_eq!(index.doc_count(), 1);
        assert_eq!(index.doc_length(3), Some(0));
        assert_eq!(index.term_count(), 0);
        assert_close(index.average_document_length(), 0.0);
        assert!(index.terms().next().is_none());
    }

    #[test]
    fn empty_index_has_zero_statistics() {
        let index = InMemoryIndex::new();

        assert_eq!(index.doc_count(), 0);
        assert_eq!(index.term_count(), 0);
        assert_eq!(index.vocabulary_len(), 0);
        assert_close(index.average_document_length(), 0.0);
        assert!(index.postings("anything").is_empty());
    }

    #[test]
    #[should_panic(expected = "document ID 4 was added twice")]
    fn duplicate_document_id_panics() {
        let mut index = InMemoryIndex::new();
        index.add_document(4, "first");
        index.add_document(4, "second");
    }
}
