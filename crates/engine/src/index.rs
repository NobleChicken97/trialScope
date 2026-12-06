//! In-memory inverted index: the exhaustive reference implementation.
//!
//! This module is the correctness baseline the other retrieval strategies
//! (`MaxScore`, WAND, Block-Max WAND) are compared against. It favors clarity
//! over speed: every term maps to a posting list kept sorted by document ID,
//! and document statistics live in ordered maps so iteration is deterministic
//! regardless of insertion order.
//!
//! Documents are indexed with the crate [tokenizer](crate::tokenize), so
//! indexing and querying share exactly the same normalization. Every posting
//! keeps the token positions of its occurrences, which is what
//! [`InMemoryIndex::phrase_matches`] uses to verify that phrase terms are
//! consecutive (`pos + 1`, `pos + 2`, ...).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::tokenize;

/// One posting: a document that contains a term, its term frequency and the
/// token positions of its occurrences (in increasing order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posting {
    /// Identifier of the document containing the term.
    pub doc_id: u32,
    /// Number of occurrences of the term in that document.
    pub tf: u32,
    /// Token positions of the occurrences, in increasing order.
    pub positions: Vec<u32>,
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
    /// Per-field term postings for BM25F, keyed by `(field id, term)`.
    ///
    /// Only documents added with [`InMemoryIndex::add_document_fields`]
    /// populate this map; single-field documents leave it empty.
    field_postings: BTreeMap<(u8, String), Vec<Posting>>,
    /// Per-field token length of each document, keyed by `(field id, doc ID)`.
    field_lengths: BTreeMap<(u8, u32), u32>,
    /// Total number of tokens per field.
    field_term_counts: BTreeMap<u8, u64>,
    /// Number of documents carrying each field.
    field_doc_counts: BTreeMap<u8, u32>,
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
    /// tokenizer, and each term's posting records how often it occurred and at
    /// which token positions.
    ///
    /// # Panics
    ///
    /// Panics if `doc_id` is already present. Document IDs are assumed
    /// unique; silently merging or replacing documents would make the term
    /// statistics ambiguous.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_engine::index::InMemoryIndex;
    ///
    /// let mut index = InMemoryIndex::new();
    /// index.add_document(7, "HER2-positive breast cancer");
    /// assert_eq!(index.doc_count(), 1);
    /// assert_eq!(index.document_frequency("her2-positive"), 1);
    /// assert!(index.postings("missing").is_empty());
    /// ```
    pub fn add_document(&mut self, doc_id: u32, text: &str) {
        assert!(
            !self.doc_lengths.contains_key(&doc_id),
            "document ID {doc_id} was added twice"
        );

        let mut occurrences: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        let mut length = 0u32;
        for token in tokenize(text) {
            occurrences
                .entry(token.term.into_owned())
                .or_default()
                .push(length);
            length += 1;
        }

        self.doc_lengths.insert(doc_id, length);
        self.term_count += u64::from(length);

        for (term, positions) in occurrences {
            let tf = u32::try_from(positions.len()).expect("token count fits u32");
            let list = self.postings.entry(term).or_default();
            let index = list.partition_point(|posting| posting.doc_id < doc_id);
            list.insert(
                index,
                Posting {
                    doc_id,
                    tf,
                    positions,
                },
            );
        }
    }

    /// Returns the posting list of `term`, sorted by document ID.
    ///
    /// Unknown terms return an empty slice.
    #[must_use]
    pub fn postings(&self, term: &str) -> &[Posting] {
        self.postings.get(term).map_or(&[], Vec::as_slice)
    }

    /// Tokenizes each `(field id, text)` pair of document `doc_id` and adds it
    /// as a field-aware document, for BM25F scoring.
    ///
    /// The combined term statistics ([`postings`](Self::postings),
    /// [`doc_length`](Self::doc_length),
    /// [`average_document_length`](Self::average_document_length)) are also
    /// updated, as if the field texts were concatenated in the given order, so
    /// plain BM25 keeps working over the same index. Field-local postings keep
    /// field-local token positions; the combined postings keep positions in
    /// the concatenation.
    ///
    /// Field ids must be unique within one call and every field must be
    /// provided at most once per document.
    ///
    /// # Panics
    ///
    /// Panics if `doc_id` is already present or a field id repeats.
    pub fn add_document_fields(&mut self, doc_id: u32, fields: &[(u8, &str)]) {
        assert!(
            !self.doc_lengths.contains_key(&doc_id),
            "document ID {doc_id} was added twice"
        );
        let mut seen_fields: BTreeSet<u8> = BTreeSet::new();
        for &(field, _) in fields {
            assert!(
                seen_fields.insert(field),
                "field {field} was added twice for document {doc_id}"
            );
        }

        let mut combined: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        let mut total_length = 0u32;
        for &(field, text) in fields {
            let mut occurrences: BTreeMap<String, Vec<u32>> = BTreeMap::new();
            let mut length = 0u32;
            for token in tokenize(text) {
                occurrences
                    .entry(token.term.into_owned())
                    .or_default()
                    .push(length);
                length += 1;
            }

            match self.field_lengths.entry((field, doc_id)) {
                Entry::Vacant(entry) => {
                    entry.insert(length);
                    *self.field_doc_counts.entry(field).or_insert(0) += 1;
                }
                Entry::Occupied(mut entry) => *entry.get_mut() += length,
            }
            *self.field_term_counts.entry(field).or_insert(0) += u64::from(length);

            for (term, positions) in occurrences {
                let tf = u32::try_from(positions.len()).expect("token count fits u32");
                let list = self
                    .field_postings
                    .entry((field, term.clone()))
                    .or_default();
                let index = list.partition_point(|posting| posting.doc_id < doc_id);
                list.insert(
                    index,
                    Posting {
                        doc_id,
                        tf,
                        positions: positions.clone(),
                    },
                );
                let combined_positions = combined.entry(term).or_default();
                combined_positions.extend(
                    positions
                        .into_iter()
                        .map(|position| total_length + position),
                );
            }
            total_length += length;
        }

        self.doc_lengths.insert(doc_id, total_length);
        self.term_count += u64::from(total_length);
        for (term, positions) in combined {
            let tf = u32::try_from(positions.len()).expect("token count fits u32");
            let list = self.postings.entry(term).or_default();
            let index = list.partition_point(|posting| posting.doc_id < doc_id);
            list.insert(
                index,
                Posting {
                    doc_id,
                    tf,
                    positions,
                },
            );
        }
    }

    /// Posting list of `term` inside `field`, sorted by document ID.
    ///
    /// Empty when the field or term is unknown or the index was built from
    /// single-field documents only.
    #[must_use]
    pub fn field_postings(&self, field: u8, term: &str) -> &[Posting] {
        self.field_postings
            .get(&(field, term.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// Token length of `doc_id` inside `field`, or `None` when the document
    /// does not carry that field.
    #[must_use]
    pub fn field_length(&self, field: u8, doc_id: u32) -> Option<u32> {
        self.field_lengths.get(&(field, doc_id)).copied()
    }

    /// Average token length of `field` over the documents that carry it, or
    /// `0.0` when no document does.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Token counts stay far below 2^24; f32 is the scoring type.
    pub fn average_field_length(&self, field: u8) -> f32 {
        let docs = self.field_doc_counts.get(&field).copied().unwrap_or(0);
        if docs == 0 {
            return 0.0;
        }
        let total = self.field_term_counts.get(&field).copied().unwrap_or(0);
        total as f32 / docs as f32
    }

    /// Number of documents carrying `field`.
    #[must_use]
    pub fn field_doc_count(&self, field: u8) -> u32 {
        self.field_doc_counts.get(&field).copied().unwrap_or(0)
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

    /// Documents where `terms` occur consecutively, in order, with the number
    /// of phrase occurrences per document.
    ///
    /// An occurrence starts at a position `p` where `terms[0]` is at `p`,
    /// `terms[1]` at `p + 1`, and so on. Occurrences may overlap: the phrase
    /// `["a", "a"]` matches `a a a` twice. Results are ordered by document ID
    /// and only include documents containing every term.
    #[must_use]
    pub fn phrase_matches(&self, terms: &[String]) -> Vec<(u32, u32)> {
        let Some(first_term) = terms.first() else {
            return Vec::new();
        };
        let lists: Vec<&[Posting]> = terms.iter().map(|term| self.postings(term)).collect();
        if lists.iter().any(|list| list.is_empty()) {
            return Vec::new();
        }

        let mut matches = Vec::new();
        'docs: for posting in self.postings(first_term) {
            let doc_id = posting.doc_id;
            let mut position_lists: Vec<&[u32]> = Vec::with_capacity(lists.len());
            position_lists.push(&posting.positions);
            for list in &lists[1..] {
                let Ok(index) = list.binary_search_by_key(&doc_id, |candidate| candidate.doc_id)
                else {
                    continue 'docs;
                };
                position_lists.push(&list[index].positions);
            }
            let count = count_phrase_occurrences(&position_lists);
            if count > 0 {
                matches.push((doc_id, count));
            }
        }
        matches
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

/// Counts starts in the first position list where every following list
/// contains `start + offset`.
fn count_phrase_occurrences(position_lists: &[&[u32]]) -> u32 {
    let Some((first, rest)) = position_lists.split_first() else {
        return 0;
    };
    let mut count = 0u32;
    for &start in *first {
        let mut matches = true;
        for (offset, positions) in rest.iter().enumerate() {
            let offset = u32::try_from(offset + 1).expect("phrase length fits u32");
            let Some(target) = start.checked_add(offset) else {
                matches = false;
                break;
            };
            if positions.binary_search(&target).is_err() {
                matches = false;
                break;
            }
        }
        if matches {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::InMemoryIndex;
    use crate::test_support::Rng;
    use crate::tokenize;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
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
    fn postings_carry_token_positions() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "alpha beta alpha");

        let alpha = &index.postings("alpha")[0];
        assert_eq!(alpha.tf, 2);
        assert_eq!(alpha.positions, vec![0, 2]);
        assert_eq!(index.postings("beta")[0].positions, vec![1]);
    }

    #[test]
    fn field_documents_track_field_statistics_and_combined_index() {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(0, &[(0, "alpha beta"), (1, "beta gamma gamma")]);

        assert_eq!(index.doc_count(), 1);
        assert_eq!(index.doc_length(0), Some(5));
        assert_eq!(index.term_count(), 5);
        assert_eq!(index.field_length(0, 0), Some(2));
        assert_eq!(index.field_length(1, 0), Some(3));
        assert_eq!(index.field_length(2, 0), None);
        assert_close(index.average_field_length(0), 2.0);
        assert_close(index.average_field_length(1), 3.0);
        assert_close(index.average_field_length(2), 0.0);
        assert_eq!(index.field_doc_count(0), 1);
        assert_eq!(index.field_doc_count(2), 0);

        // Field postings keep field-local positions...
        assert_eq!(index.field_postings(0, "beta")[0].positions, vec![1]);
        assert_eq!(index.field_postings(1, "beta")[0].positions, vec![0]);
        assert_eq!(index.field_postings(1, "gamma")[0].tf, 2);
        assert!(index.field_postings(2, "beta").is_empty());

        // ... while the combined index concatenates them.
        assert_eq!(index.postings("beta")[0].tf, 2);
        assert_eq!(index.postings("beta")[0].positions, vec![1, 2]);
        assert_eq!(index.postings("gamma")[0].positions, vec![3, 4]);
        assert_eq!(index.document_frequency("beta"), 1);
    }

    #[test]
    fn field_documents_match_concatenated_single_field_documents() {
        let mut fields = InMemoryIndex::new();
        fields.add_document_fields(0, &[(0, "alpha beta"), (1, "beta gamma")]);
        let mut plain = InMemoryIndex::new();
        plain.add_document(0, "alpha beta beta gamma");

        assert_eq!(fields.doc_length(0), plain.doc_length(0));
        assert_eq!(fields.term_count(), plain.term_count());
        for term in ["alpha", "beta", "gamma"] {
            assert_eq!(fields.postings(term), plain.postings(term), "term {term}");
        }
    }

    #[test]
    #[should_panic(expected = "field 1 was added twice for document 3")]
    fn duplicate_field_id_panics() {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(3, &[(1, "alpha"), (1, "beta")]);
    }

    #[test]
    fn phrase_matches_only_consecutive_positions() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast cancer screening");
        index.add_document(1, "breast tissue cancer");
        index.add_document(2, "cancer breast");
        index.add_document(3, "breast cancer breast cancer");

        assert_eq!(
            index.phrase_matches(&terms(&["breast", "cancer"])),
            vec![(0, 1), (3, 2)]
        );
    }

    #[test]
    fn multi_term_phrase_requires_every_term_in_order() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "her2 positive breast cancer");
        index.add_document(1, "her2 positive and breast cancer");
        index.add_document(2, "positive her2 breast cancer");

        assert_eq!(
            index.phrase_matches(&terms(&["her2", "positive", "breast", "cancer"])),
            vec![(0, 1)]
        );
    }

    #[test]
    fn phrase_with_missing_term_matches_nothing() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast cancer");

        assert!(
            index
                .phrase_matches(&terms(&["breast", "diabetes"]))
                .is_empty()
        );
        assert!(index.phrase_matches(&[]).is_empty());
    }

    #[test]
    fn phrase_occurrences_may_overlap() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "a a a");
        assert_eq!(index.phrase_matches(&terms(&["a", "a"])), vec![(0, 2)]);
    }

    #[test]
    fn phrase_matches_agree_with_brute_force_on_random_documents() {
        let vocab = ["breast", "cancer", "trial", "her2", "positive", "therapy"];
        let mut rng = Rng::new(0xBEEF_5EED);
        let mut texts = Vec::new();
        let mut index = InMemoryIndex::new();
        for doc_id in 0..100u32 {
            let len = rng.below(30);
            let words: Vec<&str> = (0..len).map(|_| vocab[rng.below(vocab.len())]).collect();
            let text = words.join(" ");
            index.add_document(doc_id, &text);
            texts.push(text);
        }

        for phrase in [
            vec!["breast", "cancer"],
            vec!["cancer", "breast"],
            vec!["her2", "positive"],
            vec!["positive", "breast", "cancer"],
            vec!["trial", "therapy"],
        ] {
            let phrase: Vec<String> = phrase.into_iter().map(str::to_owned).collect();
            let mut brute = Vec::new();
            for (doc_id, text) in texts.iter().enumerate() {
                let tokens: Vec<String> = tokenize(text)
                    .into_iter()
                    .map(|token| token.term.into_owned())
                    .collect();
                let mut count = 0u32;
                for start in 0..=tokens.len().saturating_sub(phrase.len()) {
                    if phrase.len() <= tokens.len() && tokens[start..start + phrase.len()] == phrase
                    {
                        count += 1;
                    }
                }
                if count > 0 {
                    brute.push((u32::try_from(doc_id).expect("100 docs fit u32"), count));
                }
            }
            assert_eq!(index.phrase_matches(&phrase), brute, "phrase {phrase:?}");
        }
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
