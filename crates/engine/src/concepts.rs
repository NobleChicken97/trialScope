//! Concept normalization and query expansion over an ontology dictionary.
//!
//! The dictionary is a TSV (`source`, `concept_id`, `canonical`, `term`), one
//! row per surface form, as produced by `python/nlp/ontology.py` from `MeSH`,
//! `ICD-10` and `RxNorm` (zstd-compressed on disk; the server decompresses it
//! and hands the text to [`ConceptDictionary::from_tsv`]).
//!
//! Matching is an Aho-Corasick automaton over token sequences, implemented
//! here with the standard library only: a trie with failure links, frozen
//! into flat arrays after construction. Terms are tokenized with the
//! biomedical tokenizer, so matching is case-insensitive (tokens are already
//! lowercased) and punctuation separates tokens exactly as it does for
//! indexing. Overlapping candidate matches are resolved left to right with
//! longest-match-wins, and a dictionary-wide cap bounds how many concepts one
//! document reports.
//!
//! Query expansion maps a matched surface form to the concept's canonical
//! name and its other entry terms: terms already present in the query keep
//! weight `1.0`, newly added terms get `0.5`, and duplicates keep the higher
//! weight.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use crate::tokenizer::{Token, tokenize};

/// Weight of a query term that already appears verbatim in the query.
pub const EXACT_WEIGHT: f32 = 1.0;

/// Weight of a term added by concept expansion.
pub const EXPANDED_WEIGHT: f32 = 0.5;

/// Default cap on the matches reported for one document.
pub const DEFAULT_MAX_MATCHES: usize = 64;

/// Default cap on expansion terms taken from one concept.
pub const DEFAULT_MAX_TERMS_PER_CONCEPT: usize = 8;

/// Default cap on expansion terms over the whole query.
pub const DEFAULT_MAX_EXPANSION_TERMS: usize = 32;

/// One match of a dictionary concept in a token sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConceptMatch {
    /// Dictionary concept id, e.g. `MESH:D009203` or `RXNORM:1191`.
    pub concept_id: String,
    /// Preferred (canonical) name of the concept.
    pub canonical: String,
    /// Byte offset of the first matched token in the original input.
    pub start: usize,
    /// Byte offset one past the last matched token in the original input.
    pub end: usize,
}

/// One expanded query term.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedTerm<'a> {
    /// Normalized term text (space-joined tokens).
    pub term: &'a str,
    /// `1.0` when the term is already in the query, `0.5` when expansion
    /// added it.
    pub weight: f32,
    /// Concept that produced the term.
    pub concept_id: &'a str,
}

/// Errors raised while loading a concept dictionary.
#[derive(Debug)]
pub enum ConceptError {
    /// A dictionary file could not be read.
    Io(io::Error),
    /// A TSV row is malformed.
    Parse {
        /// Index of the text in the input slice.
        text: usize,
        /// One-based line number inside that text.
        line: usize,
        /// What is wrong with the row.
        message: String,
    },
}

impl fmt::Display for ConceptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "io error: {error}"),
            Self::Parse {
                text,
                line,
                message,
            } => {
                write!(formatter, "dictionary text {text}, line {line}: {message}")
            }
        }
    }
}

impl std::error::Error for ConceptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Parse { .. } => None,
        }
    }
}

impl From<io::Error> for ConceptError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// One concept: its id, canonical name and every normalized surface form.
#[derive(Debug, Default)]
struct Concept {
    /// Concept id from the dictionary.
    id: Box<str>,
    /// Canonical name as written in the dictionary (lowercased).
    canonical: Box<str>,
    /// Canonical name normalized to space-joined tokens.
    canonical_key: Box<str>,
    /// Normalized surface forms, deduplicated, in dictionary order.
    terms: Vec<Box<str>>,
}

/// One dictionary pattern: a normalized surface form of a concept.
#[derive(Debug)]
struct Pattern {
    /// Index into [`ConceptDictionary::concepts`].
    concept: u32,
    /// Number of tokens in the surface form.
    token_len: u32,
}

/// A match before the overlap resolution, in token indices.
#[derive(Debug, Clone, Copy)]
struct RawMatch {
    /// First token index of the match.
    start: usize,
    /// One past the last token index of the match.
    end: usize,
    /// Index into [`ConceptDictionary::patterns`].
    pattern: u32,
}

/// One trie node after freezing.
///
/// Edges of a node are a contiguous, token-sorted range of
/// [`FrozenTrie::edges`]; outputs are a contiguous range of
/// [`FrozenTrie::outputs`].
#[derive(Debug, Clone, Copy, Default)]
struct FrozenNode {
    /// First edge index of this node.
    edge_start: u32,
    /// Number of edges of this node.
    edge_count: u32,
    /// Failure-link target node.
    fail: u32,
    /// First output index of this node.
    output_start: u32,
    /// Number of outputs of this node.
    output_count: u32,
}

/// One trie edge: a token and the child node.
#[derive(Debug, Clone, Copy)]
struct Edge {
    /// Byte offset of the token in the token arena.
    token_start: u32,
    /// Byte length of the token.
    token_len: u32,
    /// Child node index.
    child: u32,
}

/// The frozen Aho-Corasick automaton.
#[derive(Debug, Default)]
struct FrozenTrie {
    /// Nodes, indexed by build id.
    nodes: Vec<FrozenNode>,
    /// All edges, grouped by node.
    edges: Vec<Edge>,
    /// Pattern ids per node (a node inherits the outputs of its fail chain).
    outputs: Vec<u32>,
    /// Concatenated edge tokens.
    tokens: String,
}

impl FrozenTrie {
    /// Child of `node` along `token`, if any.
    fn child(&self, node: u32, token: &str) -> Option<u32> {
        let node = &self.nodes[node as usize];
        let start = node.edge_start as usize;
        let end = start + node.edge_count as usize;
        let edges = &self.edges[start..end];
        let position = edges.binary_search_by(|edge| {
            let token_start = edge.token_start as usize;
            let token_end = token_start + edge.token_len as usize;
            self.tokens[token_start..token_end].cmp(token)
        });
        position.ok().map(|index| edges[index].child)
    }

    /// Pattern ids ending at `node`.
    fn outputs(&self, node: u32) -> &[u32] {
        let node = &self.nodes[node as usize];
        let start = node.output_start as usize;
        &self.outputs[start..start + node.output_count as usize]
    }

    /// Failure link of `node`.
    fn fail(&self, node: u32) -> u32 {
        self.nodes[node as usize].fail
    }
}

/// Mutable trie node used during construction.
#[derive(Debug, Default)]
struct BuildNode {
    /// Token to child node.
    children: HashMap<Box<str>, u32>,
    /// Failure-link target.
    fail: u32,
    /// Pattern ids ending exactly here.
    outputs: Vec<u32>,
}

/// Builds the frozen automaton from tokenized patterns.
fn build_trie(patterns: &[&[&str]]) -> FrozenTrie {
    let mut nodes: Vec<BuildNode> = vec![BuildNode::default()];
    for (pattern_id, tokens) in patterns.iter().enumerate() {
        let mut node = 0_usize;
        for token in *tokens {
            let child = if let Some(child) = nodes[node].children.get(*token) {
                *child
            } else {
                let child = u32::try_from(nodes.len()).expect("trie fits u32");
                nodes.push(BuildNode::default());
                nodes[node].children.insert(Box::from(*token), child);
                child
            };
            node = child as usize;
        }
        nodes[node]
            .outputs
            .push(u32::try_from(pattern_id).expect("patterns fit u32"));
    }

    // Failure links in breadth-first order; root children fail to the root.
    let mut queue: VecDeque<u32> = nodes[0].children.values().copied().collect();
    while let Some(node) = queue.pop_front() {
        let tokens: Vec<Box<str>> = nodes[node as usize].children.keys().cloned().collect();
        for token in tokens {
            let child = nodes[node as usize].children[&token];
            let mut fail = nodes[node as usize].fail;
            loop {
                if let Some(next) = nodes[fail as usize].children.get(&token)
                    && *next != child
                {
                    fail = *next;
                    break;
                }
                if fail == 0 {
                    break;
                }
                fail = nodes[fail as usize].fail;
            }
            nodes[child as usize].fail = fail;
            // Inherit the fail chain's outputs so a node reports every
            // pattern that ends here, including suffix patterns.
            let inherited = nodes[fail as usize].outputs.clone();
            nodes[child as usize].outputs.extend(inherited);
            queue.push_back(child);
        }
    }

    // Freeze: nodes keep their ids; edges and outputs become flat ranges.
    let mut trie = FrozenTrie::default();
    trie.nodes.reserve(nodes.len());
    for node in &nodes {
        let edge_start = u32::try_from(trie.edges.len()).expect("edges fit u32");
        let output_start = u32::try_from(trie.outputs.len()).expect("outputs fit u32");
        let mut children: Vec<(&Box<str>, u32)> = node
            .children
            .iter()
            .map(|(token, child)| (token, *child))
            .collect();
        children.sort_unstable_by(|left, right| left.0.as_ref().cmp(right.0.as_ref()));
        for (token, child) in children {
            let token_start = u32::try_from(trie.tokens.len()).expect("token arena fits u32");
            trie.tokens.push_str(token);
            trie.edges.push(Edge {
                token_start,
                token_len: u32::try_from(token.len()).expect("tokens fit u32"),
                child,
            });
        }
        trie.outputs.extend_from_slice(&node.outputs);
        trie.nodes.push(FrozenNode {
            edge_start,
            edge_count: u32::try_from(node.children.len()).expect("children fit u32"),
            fail: node.fail,
            output_start,
            output_count: u32::try_from(node.outputs.len()).expect("outputs fit u32"),
        });
    }
    trie
}

/// Builder that turns TSV rows into concepts and patterns.
#[derive(Debug, Default)]
struct Builder {
    /// Concepts in first-seen order.
    concepts: Vec<Concept>,
    /// Concept id to concept index.
    concept_ids: HashMap<Box<str>, u32>,
    /// Patterns in first-seen order.
    patterns: Vec<Pattern>,
    /// Normalized surface form of every pattern, parallel to `patterns`.
    pattern_keys: Vec<Box<str>>,
    /// `(concept index, normalized term)` pairs already inserted.
    seen: HashSet<(u32, Box<str>)>,
}

impl Builder {
    /// Adds one dictionary row.
    fn add(&mut self, concept_id: &str, canonical: &str, term: &str) {
        let Some(term_key) = normalize(term) else {
            return;
        };
        let concept_id = concept_id.trim();
        if concept_id.is_empty() {
            return;
        }
        let index = if let Some(index) = self.concept_ids.get(concept_id) {
            *index
        } else {
            let index = u32::try_from(self.concepts.len()).expect("concepts fit u32");
            let canonical = canonical.trim().to_lowercase();
            let canonical_key = normalize(&canonical).unwrap_or_else(|| term_key.clone());
            self.concepts.push(Concept {
                id: Box::from(concept_id),
                canonical: Box::from(canonical),
                canonical_key: Box::from(canonical_key),
                terms: Vec::new(),
            });
            self.concept_ids.insert(Box::from(concept_id), index);
            index
        };
        self.add_term(index, &term_key);
        let canonical_key = self.concepts[index as usize].canonical_key.clone();
        self.add_term(index, &canonical_key);
    }

    /// Inserts one normalized term for a concept, once.
    fn add_term(&mut self, concept: u32, term_key: &str) {
        let key = (concept, Box::from(term_key));
        if !self.seen.insert(key) {
            return;
        }
        let Ok(token_len) = u32::try_from(term_key.split(' ').count()) else {
            return;
        };
        self.patterns.push(Pattern { concept, token_len });
        self.concepts[concept as usize]
            .terms
            .push(Box::from(term_key));
        self.pattern_keys.push(Box::from(term_key));
    }

    /// Freezes the builder into a dictionary.
    fn finish(self) -> ConceptDictionary {
        let token_sequences: Vec<Vec<&str>> = self
            .pattern_keys
            .iter()
            .map(|key| key.split(' ').collect())
            .collect();
        let slices: Vec<&[&str]> = token_sequences.iter().map(Vec::as_slice).collect();
        let trie = build_trie(&slices);
        ConceptDictionary {
            concepts: self.concepts,
            patterns: self.patterns,
            trie,
            max_matches: DEFAULT_MAX_MATCHES,
            max_terms_per_concept: DEFAULT_MAX_TERMS_PER_CONCEPT,
            max_expansion_terms: DEFAULT_MAX_EXPANSION_TERMS,
        }
    }
}

/// Normalizes a dictionary term with the biomedical tokenizer.
///
/// Returns the space-joined tokens, or `None` when the text has none.
fn normalize(text: &str) -> Option<String> {
    let tokens = tokenize(text);
    if tokens.is_empty() {
        return None;
    }
    Some(
        tokens
            .iter()
            .map(|token| token.term.as_ref())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// A loaded concept dictionary with its matching automaton.
#[derive(Debug)]
pub struct ConceptDictionary {
    /// Concepts, indexed by the pattern's `concept`.
    concepts: Vec<Concept>,
    /// Patterns, indexed by the automaton outputs.
    patterns: Vec<Pattern>,
    /// The frozen automaton over pattern token sequences.
    trie: FrozenTrie,
    /// Cap on matches reported per document.
    max_matches: usize,
    /// Cap on expansion terms taken from one concept.
    max_terms_per_concept: usize,
    /// Cap on expansion terms over the whole query.
    max_expansion_terms: usize,
}

impl ConceptDictionary {
    /// Loads and merges TSV dictionaries from `paths`.
    ///
    /// `#` comment lines and blank lines are skipped; every other line must
    /// have exactly the four tab-separated columns `source`, `concept_id`,
    /// `canonical` and `term`.
    ///
    /// # Errors
    ///
    /// Returns [`ConceptError::Io`] when a file cannot be read and
    /// [`ConceptError::Parse`] when a row is malformed.
    pub fn load<P: AsRef<Path>>(paths: &[P]) -> Result<Self, ConceptError> {
        let texts = paths
            .iter()
            .map(fs::read_to_string)
            .collect::<io::Result<Vec<_>>>()?;
        let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
        Self::from_tsv(&borrowed)
    }

    /// Builds a dictionary from in-memory TSV texts, merged in order.
    ///
    /// # Errors
    ///
    /// Returns [`ConceptError::Parse`] when a row is malformed.
    pub fn from_tsv(texts: &[&str]) -> Result<Self, ConceptError> {
        let mut builder = Builder::default();
        for (text_index, text) in texts.iter().enumerate() {
            for (line_index, line) in text.lines().enumerate() {
                let line = line.trim_end_matches('\r');
                if line.trim().is_empty() || line.starts_with('#') {
                    continue;
                }
                let fields: Vec<&str> = line.split('\t').collect();
                let [_, concept_id, canonical, term] = fields.as_slice() else {
                    return Err(ConceptError::Parse {
                        text: text_index,
                        line: line_index + 1,
                        message: format!("expected 4 columns, found {}", fields.len()),
                    });
                };
                if concept_id.trim().is_empty() {
                    return Err(ConceptError::Parse {
                        text: text_index,
                        line: line_index + 1,
                        message: "empty concept id".to_owned(),
                    });
                }
                builder.add(concept_id, canonical, term);
            }
        }
        Ok(builder.finish())
    }

    /// Caps the matches reported per document (default
    /// [`DEFAULT_MAX_MATCHES`]).
    #[must_use]
    pub fn with_max_matches(mut self, max_matches: usize) -> Self {
        self.max_matches = max_matches;
        self
    }

    /// Caps the expansion terms per concept and per query (defaults
    /// [`DEFAULT_MAX_TERMS_PER_CONCEPT`] and [`DEFAULT_MAX_EXPANSION_TERMS`]).
    #[must_use]
    pub fn with_expansion_limits(mut self, per_concept: usize, per_query: usize) -> Self {
        self.max_terms_per_concept = per_concept;
        self.max_expansion_terms = per_query;
        self
    }

    /// Number of concepts in the dictionary.
    #[must_use]
    pub fn concept_count(&self) -> usize {
        self.concepts.len()
    }

    /// Number of distinct surface-form patterns in the dictionary.
    #[must_use]
    pub fn pattern_count(&self) -> usize {
        self.patterns.len()
    }

    /// Matcher over this dictionary.
    #[must_use]
    pub fn concepts(&self) -> Concepts<'_> {
        Concepts { dictionary: self }
    }

    /// Tokenizes `text` and matches the dictionary against it.
    #[must_use]
    pub fn match_text(&self, text: &str) -> Vec<ConceptMatch> {
        let tokens = tokenize(text);
        self.concepts().match_terms(&tokens)
    }

    /// Expands the query `tokens` through the concepts they match.
    ///
    /// Terms already in the query keep [`EXACT_WEIGHT`], new canonical and
    /// entry terms get [`EXPANDED_WEIGHT`], duplicates keep the higher
    /// weight, and the result is sorted by term for determinism.
    #[must_use]
    pub fn expand(&self, tokens: &[Token<'_>]) -> Vec<ExpandedTerm<'_>> {
        let raw = self.match_patterns(tokens);
        let mut merged: BTreeMap<&str, (f32, &str)> = BTreeMap::new();
        'concepts: for hit in raw {
            let concept = &self.concepts[self.patterns[hit.pattern as usize].concept as usize];
            let canonical = concept.canonical_key.as_ref();
            let terms = std::iter::once(canonical).chain(
                concept
                    .terms
                    .iter()
                    .map(Box::<str>::as_ref)
                    .filter(|term| *term != canonical),
            );
            for (taken, term) in terms.enumerate() {
                if taken >= self.max_terms_per_concept {
                    break;
                }
                if merged.len() >= self.max_expansion_terms && !merged.contains_key(term) {
                    break 'concepts;
                }
                let weight = if contains_term(tokens, term) {
                    EXACT_WEIGHT
                } else {
                    EXPANDED_WEIGHT
                };
                merged
                    .entry(term)
                    .and_modify(|entry| {
                        if weight > entry.0 {
                            *entry = (weight, concept.id.as_ref());
                        }
                    })
                    .or_insert((weight, concept.id.as_ref()));
            }
        }
        merged
            .into_iter()
            .map(|(term, (weight, concept_id))| ExpandedTerm {
                term,
                weight,
                concept_id,
            })
            .collect()
    }

    /// Runs the automaton and resolves overlaps: longest match wins, left to
    /// right, and equal longest matches at the same start are all kept.
    fn match_patterns(&self, tokens: &[Token<'_>]) -> Vec<RawMatch> {
        let mut candidates: Vec<RawMatch> = Vec::new();
        let mut state = 0_u32;
        for (position, token) in tokens.iter().enumerate() {
            let term = token.term.as_ref();
            loop {
                if let Some(next) = self.trie.child(state, term) {
                    state = next;
                    break;
                }
                if state == 0 {
                    break;
                }
                state = self.trie.fail(state);
            }
            for pattern in self.trie.outputs(state) {
                let token_len = self.patterns[*pattern as usize].token_len as usize;
                if token_len <= position + 1 {
                    candidates.push(RawMatch {
                        start: position + 1 - token_len,
                        end: position + 1,
                        pattern: *pattern,
                    });
                }
            }
        }

        candidates.sort_unstable_by(|left, right| {
            left.start
                .cmp(&right.start)
                .then((right.end - right.start).cmp(&(left.end - left.start)))
                .then(left.pattern.cmp(&right.pattern))
        });

        let mut kept: Vec<RawMatch> = Vec::new();
        let mut index = 0_usize;
        let mut covered_until = 0_usize;
        while index < candidates.len() {
            let start = candidates[index].start;
            let longest = candidates[index].end - start;
            if start >= covered_until {
                while index < candidates.len()
                    && candidates[index].start == start
                    && candidates[index].end - start == longest
                {
                    kept.push(candidates[index]);
                    if kept.len() >= self.max_matches {
                        return kept;
                    }
                    index += 1;
                }
                covered_until = start + longest;
            }
            while index < candidates.len() && candidates[index].start == start {
                index += 1;
            }
        }
        kept
    }
}

/// Whether `term` (space-joined tokens) appears contiguously in `tokens`.
fn contains_term(tokens: &[Token<'_>], term: &str) -> bool {
    let wanted: Vec<&str> = term.split(' ').collect();
    if wanted.is_empty() || wanted.len() > tokens.len() {
        return false;
    }
    tokens.windows(wanted.len()).any(|window| {
        window
            .iter()
            .zip(&wanted)
            .all(|(token, wanted)| token.term.as_ref() == *wanted)
    })
}

/// Matcher over a borrowed [`ConceptDictionary`].
#[derive(Debug, Clone, Copy)]
pub struct Concepts<'a> {
    /// The dictionary being matched.
    dictionary: &'a ConceptDictionary,
}

impl Concepts<'_> {
    /// Matches the dictionary against `tokens`.
    ///
    /// Matches never overlap: scanning left to right, the longest match at a
    /// position wins and shorter overlapping candidates are dropped. At most
    /// the dictionary's match cap is reported. `start`/`end` are byte offsets
    /// taken from the tokens themselves.
    #[must_use]
    pub fn match_terms(&self, tokens: &[Token<'_>]) -> Vec<ConceptMatch> {
        let mut matches: Vec<ConceptMatch> = Vec::new();
        let mut seen: HashSet<(&str, usize, usize)> = HashSet::new();
        for hit in self.dictionary.match_patterns(tokens) {
            let pattern = &self.dictionary.patterns[hit.pattern as usize];
            let concept = &self.dictionary.concepts[pattern.concept as usize];
            let start = tokens[hit.start].start;
            let end = tokens[hit.end - 1].end;
            if seen.insert((concept.id.as_ref(), start, end)) {
                matches.push(ConceptMatch {
                    concept_id: concept.id.to_string(),
                    canonical: concept.canonical.to_string(),
                    start,
                    end,
                });
            }
        }
        matches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Rng;

    /// Small dictionary covering overlaps, synonyms and multiple sources.
    const FIXTURE: &str = "\
# source concept_id canonical term
mesh\tMESH:D009203\tmyocardial infarction\tmyocardial infarction
mesh\tMESH:D009203\tmyocardial infarction\theart attack
mesh\tMESH:D006976\tarterial hypertension\thypertension
mesh\tMESH:D006976\tarterial hypertension\thigh blood pressure
rxnorm\tRXNORM:1191\taspirin\tacetylsalicylic acid
rxnorm\tRXNORM:1191\taspirin\taspirin
";

    fn dictionary() -> ConceptDictionary {
        ConceptDictionary::from_tsv(&[FIXTURE]).expect("fixture parses")
    }

    fn matches(dictionary: &ConceptDictionary, text: &str) -> Vec<(String, String)> {
        dictionary
            .match_text(text)
            .into_iter()
            .map(|hit| (hit.concept_id, hit.canonical))
            .collect()
    }

    fn expand(dictionary: &ConceptDictionary, text: &str) -> Vec<(String, f32)> {
        let tokens = tokenize(text);
        dictionary
            .expand(&tokens)
            .into_iter()
            .map(|term| (term.term.to_owned(), term.weight))
            .collect()
    }

    #[test]
    fn loads_the_fixture() {
        let dictionary = dictionary();
        assert_eq!(dictionary.concept_count(), 3);
        // 2 + 3 + 2 distinct surface forms: the canonical name of every
        // concept is one of them and duplicates are dropped.
        assert_eq!(dictionary.pattern_count(), 7);
    }

    #[test]
    fn load_reads_files_from_disk() {
        let directory = std::env::temp_dir();
        let name = format!(
            "browspriv-concepts-{}-{}.tsv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.subsec_nanos())
        );
        let path = directory.join(name);
        fs::write(&path, FIXTURE).expect("write fixture");
        let dictionary = ConceptDictionary::load(&[&path]).expect("load fixture");
        assert_eq!(dictionary.concept_count(), 3);
        fs::remove_file(&path).expect("remove fixture");
    }

    #[test]
    fn rejects_malformed_rows() {
        let error = ConceptDictionary::from_tsv(&["mesh\tonly-three-columns\n"]);
        assert!(matches!(error, Err(ConceptError::Parse { line: 1, .. })));
    }

    #[test]
    fn matches_are_case_insensitive() {
        let dictionary = dictionary();
        assert_eq!(
            matches(&dictionary, "Heart Attack"),
            vec![(
                "MESH:D009203".to_owned(),
                "myocardial infarction".to_owned()
            )]
        );
    }

    #[test]
    fn longest_match_wins_over_shorter_overlaps() {
        let dictionary = ConceptDictionary::from_tsv(&["mesh\tMESH:D1\tattack\tattack\n", FIXTURE])
            .expect("dictionary parses");
        // "heart attack" is longer than "attack", so the overlapping shorter
        // match is dropped.
        assert_eq!(
            matches(&dictionary, "heart attack"),
            vec![(
                "MESH:D009203".to_owned(),
                "myocardial infarction".to_owned()
            )]
        );
        // Without the longer prefix only "attack" matches.
        assert_eq!(
            matches(&dictionary, "panic attack"),
            vec![("MESH:D1".to_owned(), "attack".to_owned())]
        );
    }

    #[test]
    fn longest_match_wins_left_to_right() {
        let dictionary = ConceptDictionary::from_tsv(&[
            "mesh\tMESH:D1\talpha\talpha beta\n",
            "mesh\tMESH:D2\tbeta gamma\tbeta gamma\n",
        ])
        .expect("dictionary parses");
        // At position 0, "alpha beta" (2 tokens) beats "beta gamma" (which
        // starts later and overlaps it).
        let hits = dictionary.match_text("alpha beta gamma");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].concept_id, "MESH:D1");
        assert_eq!(
            &"alpha beta gamma"[hits[0].start..hits[0].end],
            "alpha beta"
        );
    }

    #[test]
    fn punctuation_boundaries_follow_the_tokenizer() {
        let dictionary = dictionary();
        // A comma separates tokens: the phrase still matches.
        assert_eq!(matches(&dictionary, "heart, attack").len(), 1);
        // A hyphen joins them into one token: no match.
        assert_eq!(matches(&dictionary, "heart-attack"), Vec::new());
        // A trailing period does not matter.
        assert_eq!(matches(&dictionary, "heart attack.").len(), 1);
    }

    #[test]
    fn repeated_occurrences_are_all_reported() {
        let dictionary = dictionary();
        assert_eq!(matches(&dictionary, "aspirin and aspirin").len(), 2);
    }

    #[test]
    fn match_cap_truncates() {
        let dictionary = dictionary().with_max_matches(1);
        assert_eq!(matches(&dictionary, "aspirin aspirin aspirin").len(), 1);
    }

    #[test]
    fn offsets_point_at_the_source_span() {
        let dictionary = dictionary();
        let hits = dictionary.match_text("history of heart attack");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            &"history of heart attack"[hits[0].start..hits[0].end],
            "heart attack"
        );
    }

    #[test]
    fn expansion_weights_exact_and_expanded() {
        let dictionary = dictionary();
        let expanded = expand(&dictionary, "heart attack");
        assert!(
            expanded.contains(&("myocardial infarction".to_owned(), EXPANDED_WEIGHT)),
            "{expanded:?}"
        );
        // The matched surface form is already in the query: exact weight.
        assert!(
            expanded.contains(&("heart attack".to_owned(), EXACT_WEIGHT)),
            "{expanded:?}"
        );
    }

    #[test]
    fn expansion_keeps_exact_terms_at_weight_one() {
        let dictionary = dictionary();
        let expanded = expand(&dictionary, "myocardial infarction");
        assert!(expanded.contains(&("myocardial infarction".to_owned(), EXACT_WEIGHT)));
        assert!(expanded.contains(&("heart attack".to_owned(), EXPANDED_WEIGHT)));
    }

    #[test]
    fn expansion_is_deduplicated_with_the_higher_weight() {
        let dictionary = dictionary();
        let expanded = expand(&dictionary, "aspirin acetylsalicylic acid");
        let aspirin: Vec<&(String, f32)> = expanded
            .iter()
            .filter(|(term, _)| term == "aspirin")
            .collect();
        assert_eq!(aspirin, vec![&("aspirin".to_owned(), EXACT_WEIGHT)]);
    }

    #[test]
    fn expansion_limits_bound_the_output() {
        let dictionary = dictionary().with_expansion_limits(1, 1);
        assert_eq!(expand(&dictionary, "heart attack").len(), 1);
    }

    #[test]
    fn fuzz_random_text_never_panics() {
        let dictionary = dictionary();
        let mut rng = Rng::new(0x5eed);
        let alphabet = [
            "heart",
            "attack",
            "aspirin",
            "hypertension",
            "blood",
            "pressure",
            "mi",
            "-",
            "+",
            ",",
            "心肌梗死",
            "α",
            "her2-positive",
            " ",
            "the",
        ];
        for _ in 0..500 {
            let text = if rng.below(2) == 0 {
                rng.arbitrary_string()
            } else {
                rng.pick_string(&alphabet)
            };
            let tokens = tokenize(&text);
            let hits = dictionary.concepts().match_terms(&tokens);
            assert!(hits.len() <= DEFAULT_MAX_MATCHES);
            let expanded = dictionary.expand(&tokens);
            assert!(expanded.len() <= DEFAULT_MAX_EXPANSION_TERMS);
        }
    }
}
