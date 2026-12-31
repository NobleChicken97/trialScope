//! "Did you mean" correction for queries that return no results.
//!
//! Pure and deterministic: the caller supplies the index vocabulary (sorted
//! by term, with document frequencies) and a document-frequency lookup. The
//! tokenizer is [`crate::tokenizer::tokenize`] and the query grammar is
//! [`crate::query::parse`], the same pair the search path uses.
//!
//! Only positive plain terms ([`Clause::Term`](crate::query::Clause::Term)
//! without negation) that are out of vocabulary are corrected. Negated
//! clauses (`-word`), quoted phrases, `field:value` filters, tokens carrying
//! digits or `+`/`-`/`/`/`.` joiners, tokens shorter than four characters
//! and English stopwords (which the query planner drops) are never touched.
//! The corrected query is rebuilt by replacing the byte spans of the
//! eligible raw tokens in the original string, so every other byte --
//! including `-word`, `"phrase"` and `field:value` spans -- survives
//! verbatim. If the raw scan and the parsed query disagree about the
//! positive plain terms, reconstruction is ambiguous and no correction is
//! returned.
//!
//! Candidate search is a single pass over the vocabulary restricted to the
//! length bucket +-2 around the token, scored by optimal string alignment
//! distance (adjacent transposition costs one edit). The allowed distance
//! is 1 for tokens of at most six characters and 2 for longer tokens, and
//! candidates need a document frequency of at least 2. Ranking is distance
//! ascending, then document frequency descending, then term ascending. At
//! most three distinct tokens are corrected; a token with no candidate is
//! simply omitted. This work is meant to run only on the zero-results path,
//! with a vocabulary built once per index generation by the caller.

use std::collections::HashMap;

use crate::analysis::is_stopword;
use crate::query::{Clause, parse};
use crate::tokenizer::tokenize;

/// Shortest token length eligible for correction.
pub const MIN_TOKEN_CHARS: usize = 4;

/// Minimum document frequency of a correction candidate.
pub const MIN_CANDIDATE_DOC_FREQ: u32 = 2;

/// Maximum number of distinct tokens corrected in one query.
pub const MAX_CORRECTIONS: usize = 3;

/// Half-width of the candidate length bucket around a token.
const LENGTH_BUCKET: usize = 2;

/// One vocabulary entry: a normalized term and its document frequency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabTerm {
    /// Normalized (tokenizer) term text.
    pub term: String,
    /// Number of documents carrying the term (best field per segment,
    /// summed over segments, as the server builds it).
    pub doc_freq: u32,
}

/// One corrected token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenFix {
    /// The out-of-vocabulary normalized term as parsed from the query.
    pub from: String,
    /// The in-vocabulary replacement term.
    pub to: String,
    /// Optimal string alignment distance between `from` and `to`.
    pub distance: u32,
    /// Document frequency of `to`.
    pub doc_freq: u32,
}

/// A corrected query plus the per-token fixes that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// The raw query with eligible token spans replaced by their fixes.
    pub corrected_query: String,
    /// The fixes applied, in first-appearance order, at most
    /// [`MAX_CORRECTIONS`] distinct tokens.
    pub corrections: Vec<TokenFix>,
}

/// Corrects `query` against `vocab`, using `vocab` itself for the
/// out-of-vocabulary check.
///
/// `vocab` must be sorted by term ascending (binary search is used for the
/// lookup). Returns `None` when no eligible token can be corrected.
#[must_use]
pub fn correct_query(query: &str, vocab: &[VocabTerm]) -> Option<Correction> {
    correct_query_with_df(query, vocab, &|term| {
        vocab
            .binary_search_by(|entry| entry.term.as_str().cmp(term))
            .ok()
            .map(|index| vocab[index].doc_freq)
    })
}

/// Corrects `query` against candidate `vocab`, using `df` to decide whether
/// a token is out of vocabulary (`None` or `Some(0)` means absent).
///
/// `df` and `vocab` normally describe the same index; keeping them separate
/// lets a caller pass a length-bucketed candidate slice with a global
/// lookup, so the candidate scan stays bounded. Returns `None` when no
/// eligible token can be corrected or reconstruction would be ambiguous.
#[must_use]
pub fn correct_query_with_df(
    query: &str,
    vocab: &[VocabTerm],
    df: &dyn Fn(&str) -> Option<u32>,
) -> Option<Correction> {
    let occurrences = eligible_occurrences(query)?;
    // Cross-check the raw scan against the parsed query: the positive plain
    // terms must be exactly the eligible occurrences, in order.
    let parsed = parse(query);
    let parsed_terms: Vec<&str> = parsed
        .clauses
        .iter()
        .filter_map(|clause| match clause {
            Clause::Term {
                term,
                negated: false,
            } => Some(term.as_str()),
            _ => None,
        })
        .collect();
    let scanned_terms: Vec<&str> = occurrences.iter().map(|hit| hit.term.as_str()).collect();
    if parsed_terms != scanned_terms {
        return None;
    }

    // Distinct out-of-vocabulary tokens, in first-appearance order.
    let mut seen: Vec<&str> = Vec::new();
    let mut fixes: HashMap<&str, TokenFix> = HashMap::new();
    for occurrence in &occurrences {
        let term = occurrence.term.as_str();
        if seen.contains(&term) {
            continue;
        }
        seen.push(term);
        if fixes.len() >= MAX_CORRECTIONS {
            break;
        }
        if !eligible_token(term) || df(term).is_some_and(|freq| freq > 0) {
            continue;
        }
        if let Some(fix) = best_candidate(term, vocab) {
            fixes.insert(term, fix);
        }
    }
    if fixes.is_empty() {
        return None;
    }

    // The reported fixes follow first-appearance order in the query.
    let mut corrections: Vec<TokenFix> = Vec::new();
    for occurrence in &occurrences {
        if let Some(fix) = fixes.get(occurrence.term.as_str())
            && !corrections
                .iter()
                .any(|existing: &TokenFix| existing.from == fix.from)
        {
            corrections.push(fix.clone());
        }
    }

    // Rebuild by replacing eligible spans; spans ascend and never overlap,
    // and every other byte of the raw query is copied verbatim.
    let mut corrected_query = String::with_capacity(query.len());
    let mut cursor = 0_usize;
    for occurrence in &occurrences {
        let Some(fix) = fixes.get(occurrence.term.as_str()) else {
            continue;
        };
        corrected_query.push_str(query.get(cursor..occurrence.start)?);
        corrected_query.push_str(&fix.to);
        cursor = occurrence.end;
    }
    corrected_query.push_str(query.get(cursor..)?);
    if corrected_query == query {
        return None;
    }
    Some(Correction {
        corrected_query,
        corrections,
    })
}

/// Whether `term` may be corrected at all, before the vocabulary check:
/// long enough, free of digits and joiners, and not a dropped stopword.
fn eligible_token(term: &str) -> bool {
    term.chars().count() >= MIN_TOKEN_CHARS
        && !term
            .chars()
            .any(|ch| ch.is_ascii_digit() || matches!(ch, '+' | '-' | '/' | '.'))
        && !is_stopword(term)
}

/// The best candidate for `term` in `vocab`, if one is within the allowed
/// distance and meets the minimum document frequency.
fn best_candidate(term: &str, vocab: &[VocabTerm]) -> Option<TokenFix> {
    let term_chars: Vec<char> = term.chars().collect();
    let len = term_chars.len();
    let max_distance = if len <= 6 { 1 } else { 2 };
    let min_len = len.saturating_sub(LENGTH_BUCKET);
    let max_len = len + LENGTH_BUCKET;
    let mut best: Option<TokenFix> = None;
    for entry in vocab {
        if entry.doc_freq < MIN_CANDIDATE_DOC_FREQ || entry.term == term {
            continue;
        }
        // Length bucket +-2. Byte length bounds the character count from
        // above, so a short byte length can never reach the bucket; ASCII
        // terms take the fast path and the rest count characters.
        if entry.term.len() < min_len {
            continue;
        }
        let candidate_len = if entry.term.is_ascii() {
            entry.term.len()
        } else {
            entry.term.chars().count()
        };
        if !(min_len..=max_len).contains(&candidate_len) {
            continue;
        }
        let Some(distance) = osa_distance_limited(&term_chars, entry.term.chars(), max_distance)
        else {
            continue;
        };
        let candidate = TokenFix {
            from: term.to_owned(),
            to: entry.term.clone(),
            distance,
            doc_freq: entry.doc_freq,
        };
        let better = match &best {
            None => true,
            Some(current) => {
                candidate.distance < current.distance
                    || (candidate.distance == current.distance
                        && (candidate.doc_freq > current.doc_freq
                            || (candidate.doc_freq == current.doc_freq
                                && candidate.to < current.to)))
            }
        };
        if better {
            best = Some(candidate);
        }
    }
    best
}

/// Optimal string alignment distance between `left` and the `right`
/// characters, or `None` when it exceeds `limit`.
///
/// The transposition term is the restricted Damerau-Levenshtein rule: an
/// adjacent swap costs one edit and no substring is edited twice. Rows whose
/// minimum already exceeds `limit` abort early.
fn osa_distance_limited(
    left: &[char],
    right: impl Iterator<Item = char>,
    limit: u32,
) -> Option<u32> {
    let right: Vec<char> = right.collect();
    let cols = right.len();
    let mut prev_prev: Vec<u32> = Vec::new();
    let mut prev: Vec<u32> = (0..=cols)
        .map(|col| u32::try_from(col).unwrap_or(u32::MAX))
        .collect();
    for (row, left_char) in left.iter().enumerate() {
        let row_index = row + 1;
        let mut current: Vec<u32> = Vec::with_capacity(cols + 1);
        current.push(u32::try_from(row_index).unwrap_or(u32::MAX));
        let mut row_min = current[0];
        for (col, right_char) in right.iter().enumerate() {
            let col_index = col + 1;
            let cost = u32::from(left_char != right_char);
            let mut value = (prev[col_index] + 1)
                .min(current[col] + 1)
                .min(prev[col] + cost);
            if row > 0
                && col > 0
                && *left_char == right[col_index - 2]
                && *right_char == left[row_index - 2]
            {
                value = value.min(prev_prev[col_index - 2] + 1);
            }
            current.push(value);
            row_min = row_min.min(value);
        }
        if row_min > limit {
            return None;
        }
        prev_prev = prev;
        prev = current;
    }
    let distance = prev[cols];
    (distance <= limit && distance > 0).then_some(distance)
}

/// One eligible raw token: its normalized term and byte span in the query.
struct Occurrence {
    term: String,
    start: usize,
    end: usize,
}

/// Recognized `field:` prefixes, mirroring [`crate::query::Field`].
const FIELD_PREFIXES: [&str; 8] = [
    "condition",
    "intervention",
    "phase",
    "status",
    "country",
    "city",
    "state",
    "title",
];

/// Scans `query` with the same cursor rules as [`crate::query::parse`] and
/// returns the positive plain-term occurrences with their byte spans.
///
/// Negated clauses, quoted phrases (closed or not), and recognized
/// `field:value` filters contribute no occurrences. An unclosed quote is
/// scanned as protected, so the cross-check against the parsed query (which
/// degrades it to free text) fails and no correction is offered -- the safe
/// outcome for malformed input.
fn eligible_occurrences(query: &str) -> Option<Vec<Occurrence>> {
    let mut occurrences = Vec::new();
    let mut cursor = Cursor::new(query);
    loop {
        cursor.skip_whitespace();
        if cursor.peek().is_none() {
            break;
        }
        let negated = cursor.eat('-');
        if negated && cursor.peek().is_none_or(char::is_whitespace) {
            continue;
        }
        if cursor.eat('"') {
            cursor.take_quoted();
            continue;
        }
        let word_start = cursor.pos;
        let word = cursor.take_word();
        if word.is_empty() {
            // The parser cannot produce a clause here either; bail out so
            // the cross-check never has to guess.
            return None;
        }
        let Some((field, value)) = split_field(word) else {
            if !negated {
                push_occurrences(&mut occurrences, word, word_start);
            }
            continue;
        };
        if !value.is_empty() {
            continue;
        }
        if cursor.eat('"') {
            let (text, _closed) = cursor.take_quoted();
            if text.trim().is_empty() && !negated {
                occurrences.push(Occurrence {
                    term: field.to_ascii_lowercase(),
                    start: word_start,
                    end: word_start + field.len(),
                });
            }
            continue;
        }
        // `field:` with no value degrades to the field name as a term.
        if !negated {
            occurrences.push(Occurrence {
                term: field.to_ascii_lowercase(),
                start: word_start,
                end: word_start + field.len(),
            });
        }
    }
    Some(occurrences)
}

/// Splits a `field:value` word when the prefix names a known field.
fn split_field(word: &str) -> Option<(&str, &str)> {
    let (prefix, value) = word.split_once(':')?;
    FIELD_PREFIXES
        .iter()
        .find(|field| prefix.eq_ignore_ascii_case(field))
        .map(|field| (*field, value))
}

/// Adds one occurrence per tokenizer token of a free-text word.
fn push_occurrences(occurrences: &mut Vec<Occurrence>, word: &str, word_start: usize) {
    for token in tokenize(word) {
        occurrences.push(Occurrence {
            term: token.term.into_owned(),
            start: word_start + token.start,
            end: word_start + token.end,
        });
    }
}

/// A char-boundary-safe reader over the query string, mirroring the parser.
struct Cursor<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    const fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek() {
            if !c.is_whitespace() {
                break;
            }
            self.pos += c.len_utf8();
        }
    }

    fn take_word(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_whitespace() || c == '"' {
                break;
            }
            self.pos += c.len_utf8();
        }
        &self.input[start..self.pos]
    }

    fn take_quoted(&mut self) -> (&'a str, bool) {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c == '"' {
                let text = &self.input[start..self.pos];
                self.pos += 1;
                return (text, true);
            }
            self.pos += c.len_utf8();
        }
        (&self.input[start..], false)
    }
}

#[cfg(test)]
mod tests {
    use super::{VocabTerm, correct_query};

    /// Sorted fake vocabulary, as a caller-built index vocabulary is.
    fn vocab(entries: &[(&str, u32)]) -> Vec<VocabTerm> {
        let mut vocab: Vec<VocabTerm> = entries
            .iter()
            .map(|(term, doc_freq)| VocabTerm {
                term: (*term).to_owned(),
                doc_freq: *doc_freq,
            })
            .collect();
        vocab.sort_by(|left, right| left.term.cmp(&right.term));
        vocab
    }

    fn medical_vocab() -> Vec<VocabTerm> {
        vocab(&[
            ("breast", 40),
            ("cancer", 50),
            ("diabetes", 80),
            ("hypertension", 30),
            ("patients", 90),
            ("study", 70),
            ("therapy", 60),
            ("trial", 100),
        ])
    }

    #[test]
    fn corrects_a_missing_letter() {
        let correction = correct_query("diabetis patients", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "diabetes patients");
        assert_eq!(correction.corrections.len(), 1);
        let fix = &correction.corrections[0];
        assert_eq!(fix.from, "diabetis");
        assert_eq!(fix.to, "diabetes");
        assert_eq!(fix.distance, 1);
        assert_eq!(fix.doc_freq, 80);
    }

    #[test]
    fn corrects_a_substituted_letter() {
        let correction = correct_query("breasr cancer", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "breast cancer");
        assert_eq!(correction.corrections[0].to, "breast");
        assert_eq!(correction.corrections[0].distance, 1);
    }

    #[test]
    fn corrects_hypertention() {
        let correction = correct_query("hypertention study", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "hypertension study");
        assert_eq!(correction.corrections[0].to, "hypertension");
    }

    #[test]
    fn corrects_a_long_token_at_distance_two() {
        // `hybertenxion` (12 chars) is two substitutions from
        // `hypertension`, allowed because long tokens permit distance 2.
        let correction = correct_query("hybertenxion trial", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "hypertension trial");
        assert_eq!(correction.corrections[0].distance, 2);
    }

    #[test]
    fn short_tokens_allow_only_distance_one() {
        // `breasr` is distance 1 from `breast`; `breaxx` is distance 2 from
        // a 6-char token's target and must not be corrected.
        let short_vocab = vocab(&[("breast", 40), ("cancer", 50)]);
        assert!(correct_query("breasr", &short_vocab).is_some());
        assert_eq!(correct_query("breaxx", &short_vocab), None);
        // A 5-char token at distance 2 is likewise rejected (`txixl` needs
        // two substitutions to reach `trial`).
        let five = vocab(&[("trial", 10)]);
        assert_eq!(correct_query("txixl", &five), None);
        assert!(correct_query("triol", &five).is_some());
    }

    #[test]
    fn candidates_below_min_doc_freq_are_rejected() {
        let rare = vocab(&[("diabetes", 1), ("patients", 90)]);
        assert_eq!(correct_query("diabetis", &rare), None);
        let shared = vocab(&[("diabetes", 2), ("patients", 90)]);
        assert!(correct_query("diabetis", &shared).is_some());
    }

    #[test]
    fn ranking_prefers_distance_then_doc_freq_then_term() {
        // Both candidates are distance 1 from `patents`; the higher
        // document frequency wins over `patent`.
        let by_freq = vocab(&[("patent", 5), ("patients", 50)]);
        let correction = correct_query("patents", &by_freq).expect("fix");
        assert_eq!(correction.corrections[0].to, "patients");
        // Equal distance and frequency: the alphabetically first term wins.
        // Both `baked` and `baker` are one substitution from `bakes`.
        let by_term = vocab(&[("baked", 10), ("baker", 10)]);
        let correction = correct_query("bakes", &by_term).expect("fix");
        assert_eq!(correction.corrections[0].to, "baked");
    }

    #[test]
    fn digit_and_joiner_tokens_are_skipped() {
        let with_ids = vocab(&[
            ("cancer", 50),
            ("her2-positive", 9),
            ("nct12345", 3),
            ("therapy", 60),
        ]);
        // `nct1234x` carries a digit; `her2-positve` carries digit and `-`.
        assert_eq!(correct_query("nct1234x cancer", &with_ids), None);
        assert_eq!(correct_query("her2-positve therapy", &with_ids), None);
    }

    #[test]
    fn negated_phrase_and_field_spans_are_untouched() {
        let correction = correct_query(
            "-diabetis \"breasr cancer\" condition:diabetis diabetis",
            &medical_vocab(),
        )
        .expect("fix");
        assert_eq!(
            correction.corrected_query,
            "-diabetis \"breasr cancer\" condition:diabetis diabetes"
        );
        assert_eq!(correction.corrections.len(), 1);
        assert_eq!(correction.corrections[0].from, "diabetis");
    }

    #[test]
    fn at_most_three_tokens_are_corrected() {
        let many = vocab(&[("alpha", 10), ("bravo", 10), ("charlie", 10), ("delta", 10)]);
        let correction = correct_query("alphi bravy charlei delty", &many).expect("fix");
        assert_eq!(correction.corrections.len(), 3);
        assert_eq!(correction.corrected_query, "alpha bravo charlie delty");
    }

    #[test]
    fn a_token_without_candidate_is_omitted_not_fatal() {
        let correction = correct_query("zqxwkj diabetis", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "zqxwkj diabetes");
        assert_eq!(correction.corrections.len(), 1);
    }

    #[test]
    fn in_vocabulary_and_stopword_tokens_are_left_alone() {
        assert_eq!(correct_query("diabetes patients", &medical_vocab()), None);
        // `that` is a planner-dropped stopword of exactly 4 chars: even
        // with `than` (distance 1) in the vocabulary it is never corrected.
        let with_than = vocab(&[("study", 70), ("than", 50)]);
        assert_eq!(correct_query("that study", &with_than), None);
        // Unknown short tokens never produce a correction.
        assert_eq!(correct_query("zzq trial", &medical_vocab()), None);
    }

    #[test]
    fn repeated_typo_is_corrected_everywhere_with_one_fix() {
        let correction = correct_query("diabetis diabetis study", &medical_vocab()).expect("fix");
        assert_eq!(correction.corrected_query, "diabetes diabetes study");
        assert_eq!(correction.corrections.len(), 1);
    }

    #[test]
    fn unclosed_quote_yields_no_correction() {
        // The parser degrades an unclosed quote to free text while the raw
        // scan protects it; the disagreement must refuse reconstruction.
        assert_eq!(correct_query("\"diabetis patients", &medical_vocab()), None);
    }
}
