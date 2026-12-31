//! Query parsing into an abstract syntax tree.
//!
//! The parser accepts a small search syntax:
//!
//! - free text: `diabetes trial`
//! - quoted phrases: `"beta cell"`
//! - negation with a leading minus: `-placebo`, `-"beta cell"`, `-phase:3`
//! - field filters: `condition:diabetes`, `intervention:metformin`,
//!   `phase:3`, `status:recruiting`, `country:germany`, `city:Ghent`,
//!   `state:Oost-Vlaanderen`, `title:asthma`.
//!   Values containing spaces are quoted: `country:"united states"`.
//!
//! Parsing never fails. Malformed input degrades to something searchable:
//! an empty field (`condition:`) becomes the term `condition`, an unknown
//! prefix (`foo:bar`) is tokenized as free text, and an unclosed quote in
//! free text is tokenized as terms. Terms go through the biomedical
//! [tokenizer](crate::tokenizer), so `HER2-positive` and `CD4+` stay intact.

use crate::tokenizer::tokenize;

/// Fields that can be filtered with a `field:value` prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    /// Trial condition, e.g. `condition:diabetes`.
    Condition,
    /// Intervention or drug name, e.g. `intervention:metformin`.
    Intervention,
    /// Trial phase, e.g. `phase:3`.
    Phase,
    /// Recruitment status, e.g. `status:recruiting`.
    Status,
    /// Country of a trial location, e.g. `country:germany`.
    Country,
    /// City of a trial location, e.g. `city:Ghent`.
    City,
    /// State or province of a trial location, e.g. `state:Oost-Vlaanderen`.
    State,
    /// Title field, e.g. `title:asthma`.
    Title,
}

impl Field {
    /// Every recognized field, in query-prefix order.
    const ALL: [Self; 8] = [
        Self::Condition,
        Self::Intervention,
        Self::Phase,
        Self::Status,
        Self::Country,
        Self::City,
        Self::State,
        Self::Title,
    ];

    /// The prefix used in a query, e.g. `"condition"`.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_engine::query::Field;
    ///
    /// assert_eq!(Field::Country.as_str(), "country");
    /// assert_eq!(Field::Title.as_str(), "title");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Condition => "condition",
            Self::Intervention => "intervention",
            Self::Phase => "phase",
            Self::Status => "status",
            Self::Country => "country",
            Self::City => "city",
            Self::State => "state",
            Self::Title => "title",
        }
    }

    /// Looks up a field by its query prefix, case-insensitively.
    fn from_prefix(prefix: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|field| prefix.eq_ignore_ascii_case(field.as_str()))
    }
}

/// One clause of a parsed query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clause {
    /// A single free-text term, already normalized by the tokenizer.
    Term {
        /// Normalized term text.
        term: String,
        /// Whether the user prefixed the term with `-`.
        negated: bool,
    },
    /// A quoted phrase.
    Phrase {
        /// Raw text between the quotes, trimmed.
        text: String,
        /// Tokenized terms of the phrase, in order.
        terms: Vec<String>,
        /// Whether the user prefixed the phrase with `-`.
        negated: bool,
    },
    /// A `field:value` filter.
    Filter {
        /// The field the filter applies to.
        field: Field,
        /// Raw, trimmed filter value; matching should be case-insensitive.
        value: String,
        /// Whether the user prefixed the filter with `-`.
        negated: bool,
    },
}

/// A parsed user query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Clauses in the order the user wrote them.
    pub clauses: Vec<Clause>,
}

impl Query {
    /// Parses `input`; see [`parse`] for the syntax and degradation rules.
    #[must_use]
    pub fn parse(input: &str) -> Self {
        parse(input)
    }

    /// Whether the query contains no clauses.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.clauses.is_empty()
    }

    /// Positive free-text content of the query: single terms and phrase term
    /// sequences, in clause order.
    ///
    /// Field filters and negated clauses are omitted. This is the input of the
    /// engine scorers ([`Bm25::search_with_phrases`](crate::Bm25::search_with_phrases));
    /// filters and negation are applied by the caller on top.
    #[must_use]
    pub fn text_terms(&self) -> (Vec<String>, Vec<Vec<String>>) {
        let mut terms = Vec::new();
        let mut phrases = Vec::new();
        for clause in &self.clauses {
            match clause {
                Clause::Term {
                    term,
                    negated: false,
                } => terms.push(term.clone()),
                Clause::Phrase {
                    terms: phrase,
                    negated: false,
                    ..
                } => phrases.push(phrase.clone()),
                _ => {}
            }
        }
        (terms, phrases)
    }
}

/// Parses `input` into a [`Query`].
///
/// Recognized syntax:
/// - `word` free-text terms (normalized with the biomedical tokenizer);
/// - `"quoted phrase"` phrase terms;
/// - `-word`, `-"quoted phrase"` and `-field:value` negation;
/// - `condition:`, `intervention:`, `phase:`, `status:`, `country:`,
///   `city:`, `state:` and `title:` field filters, with quoted values when
///   they contain spaces.
///
/// Malformed input never fails:
/// - an empty field (`condition:`) becomes the term `condition`;
/// - an unknown prefix (`foo:bar`) is tokenized as free text;
/// - an unclosed quote in free text is tokenized as terms;
/// - an unclosed quote in a field value runs to the end of the input.
///
/// This function never panics: it scans the input by decoded characters and
/// only slices at character boundaries.
///
/// # Examples
///
/// ```
/// use browspriv_engine::query::{parse, Clause, Field};
///
/// let query = parse("condition:diabetes \"beta cell\" -placebo");
/// assert_eq!(query.clauses.len(), 3);
/// assert!(matches!(
///     &query.clauses[0],
///     Clause::Filter { field: Field::Condition, value, negated: false } if value == "diabetes"
/// ));
/// let (terms, phrases) = query.text_terms();
/// assert!(terms.is_empty());
/// assert_eq!(phrases, vec![vec!["beta".to_string(), "cell".to_string()]]);
/// ```
#[must_use]
pub fn parse(input: &str) -> Query {
    let mut clauses = Vec::new();
    let mut cursor = Cursor::new(input);

    loop {
        cursor.skip_whitespace();
        if cursor.peek().is_none() {
            break;
        }

        let negated = cursor.eat('-');
        if negated && cursor.peek().is_none_or(char::is_whitespace) {
            // A lone minus negates nothing.
            continue;
        }

        if cursor.eat('"') {
            let (text, closed) = cursor.take_quoted();
            let text = text.trim();
            if closed {
                push_phrase(&mut clauses, text, negated);
            } else {
                // An unclosed quote degrades to free-text terms.
                push_terms(&mut clauses, text, negated);
            }
            continue;
        }

        let word = cursor.take_word();
        let Some((field, value)) = split_field(word) else {
            push_terms(&mut clauses, word, negated);
            continue;
        };

        if !value.is_empty() {
            clauses.push(Clause::Filter {
                field,
                value: value.to_string(),
                negated,
            });
        } else if cursor.eat('"') {
            // `condition:"beta cell"`: the value is quoted.
            let (text, _closed) = cursor.take_quoted();
            let value = text.trim();
            if value.is_empty() {
                // `condition:""` is an empty field: degrade to a term.
                push_terms(&mut clauses, field.as_str(), negated);
            } else {
                clauses.push(Clause::Filter {
                    field,
                    value: value.to_string(),
                    negated,
                });
            }
        } else {
            // `condition:` with no value: degrade to a term.
            push_terms(&mut clauses, field.as_str(), negated);
        }
    }

    Query { clauses }
}

/// Splits a `field:value` word, if the prefix names a known field.
fn split_field(word: &str) -> Option<(Field, &str)> {
    let (prefix, value) = word.split_once(':')?;
    let field = Field::from_prefix(prefix)?;
    Some((field, value))
}

/// Tokenizes `text` into free-text term clauses.
fn push_terms(clauses: &mut Vec<Clause>, text: &str, negated: bool) {
    for token in tokenize(text) {
        clauses.push(Clause::Term {
            term: token.term.into_owned(),
            negated,
        });
    }
}

/// Tokenizes `text` into a phrase clause; empty phrases are dropped.
fn push_phrase(clauses: &mut Vec<Clause>, text: &str, negated: bool) {
    let terms: Vec<String> = tokenize(text)
        .into_iter()
        .map(|token| token.term.into_owned())
        .collect();
    if terms.is_empty() {
        return;
    }
    clauses.push(Clause::Phrase {
        text: text.to_string(),
        terms,
        negated,
    });
}

/// A char-boundary-safe reader over the query string.
struct Cursor<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// Creates a cursor at the start of `input`.
    const fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    /// Returns the next character without consuming it.
    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    /// Consumes `expected` if it is next; returns whether it was consumed.
    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }

    /// Skips any run of whitespace.
    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek() {
            if !c.is_whitespace() {
                break;
            }
            self.pos += c.len_utf8();
        }
    }

    /// Reads a word up to whitespace or a quote; the terminator is not
    /// consumed.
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

    /// Reads the text after an opening quote. Returns the text and whether a
    /// closing quote was found (it is consumed when present).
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
    use super::{Clause, Field, parse};
    use crate::test_support::Rng;

    fn term(text: &str) -> Clause {
        Clause::Term {
            term: text.to_string(),
            negated: false,
        }
    }

    fn filter(field: Field, value: &str) -> Clause {
        Clause::Filter {
            field,
            value: value.to_string(),
            negated: false,
        }
    }

    fn phrase(text: &str, terms: &[&str]) -> Clause {
        Clause::Phrase {
            text: text.to_string(),
            terms: terms.iter().map(|term| (*term).to_string()).collect(),
            negated: false,
        }
    }

    #[test]
    fn parses_terms_phrases_and_filters() {
        let query = parse("condition:diabetes \"beta cell\" -placebo");
        assert_eq!(
            query.clauses,
            vec![
                filter(Field::Condition, "diabetes"),
                phrase("beta cell", &["beta", "cell"]),
                Clause::Term {
                    term: "placebo".to_string(),
                    negated: true,
                },
            ]
        );
    }

    #[test]
    fn text_terms_keeps_positive_terms_and_phrases() {
        let query = parse("diabetes \"breast cancer\" -placebo phase:3 -\"beta cell\"");
        let (terms, phrases) = query.text_terms();
        assert_eq!(terms, vec!["diabetes".to_string()]);
        assert_eq!(
            phrases,
            vec![vec!["breast".to_string(), "cancer".to_string()]]
        );
    }

    #[test]
    fn parses_every_field() {
        let query = parse(
            "condition:x intervention:y phase:3 status:recruiting country:germany \
             city:Ghent state:Oost-Vlaanderen title:asthma",
        );
        assert_eq!(
            query.clauses,
            vec![
                filter(Field::Condition, "x"),
                filter(Field::Intervention, "y"),
                filter(Field::Phase, "3"),
                filter(Field::Status, "recruiting"),
                filter(Field::Country, "germany"),
                filter(Field::City, "Ghent"),
                filter(Field::State, "Oost-Vlaanderen"),
                filter(Field::Title, "asthma"),
            ]
        );
    }

    #[test]
    fn city_and_state_filters_round_trip_through_as_str() {
        assert_eq!(Field::City.as_str(), "city");
        assert_eq!(Field::State.as_str(), "state");
        assert_eq!(
            parse("cancer city:Ghent state:\"Oost Vlaanderen\" -city:Brussels").clauses,
            vec![
                term("cancer"),
                filter(Field::City, "Ghent"),
                filter(Field::State, "Oost Vlaanderen"),
                Clause::Filter {
                    field: Field::City,
                    value: "Brussels".to_string(),
                    negated: true,
                },
            ]
        );
        // Field names are case-insensitive, like every other prefix.
        assert_eq!(
            parse("CITY:Ghent State:Flanders").clauses,
            vec![
                filter(Field::City, "Ghent"),
                filter(Field::State, "Flanders"),
            ]
        );
    }

    #[test]
    fn field_names_are_case_insensitive() {
        assert_eq!(
            parse("Condition:diabetes").clauses,
            vec![filter(Field::Condition, "diabetes")]
        );
    }

    #[test]
    fn quoted_field_values_keep_spaces() {
        assert_eq!(
            parse("country:\"united states\"").clauses,
            vec![filter(Field::Country, "united states")]
        );
    }

    #[test]
    fn negates_terms_phrases_and_filters() {
        assert_eq!(
            parse("-placebo -\"beta cell\" -phase:3").clauses,
            vec![
                Clause::Term {
                    term: "placebo".to_string(),
                    negated: true,
                },
                Clause::Phrase {
                    text: "beta cell".to_string(),
                    terms: vec!["beta".to_string(), "cell".to_string()],
                    negated: true,
                },
                Clause::Filter {
                    field: Field::Phase,
                    value: "3".to_string(),
                    negated: true,
                },
            ]
        );
    }

    #[test]
    fn lone_minus_is_ignored() {
        assert!(parse("-").clauses.is_empty());
        assert_eq!(parse("- placebo").clauses, vec![term("placebo")]);
    }

    #[test]
    fn unknown_prefix_is_free_text() {
        assert_eq!(parse("foo:bar").clauses, vec![term("foo"), term("bar")]);
    }

    #[test]
    fn empty_field_degrades_to_term() {
        assert_eq!(parse("condition:").clauses, vec![term("condition")]);
        assert_eq!(
            parse("condition: diabetes").clauses,
            vec![term("condition"), term("diabetes")]
        );
        assert_eq!(parse("condition:\"\"").clauses, vec![term("condition")]);
    }

    #[test]
    fn unbalanced_quotes_degrade_gracefully() {
        // Free-text quote: the rest is tokenized as terms.
        assert_eq!(
            parse("\"beta cell").clauses,
            vec![term("beta"), term("cell")]
        );
        // Field value: the quote closes implicitly at the end of the input.
        assert_eq!(
            parse("condition:\"beta cell").clauses,
            vec![filter(Field::Condition, "beta cell")]
        );
        // A lone quote produces nothing.
        assert!(parse("\"").clauses.is_empty());
    }

    #[test]
    fn empty_input_and_empty_clauses() {
        assert!(parse("").clauses.is_empty());
        assert!(parse("   \t\n ").clauses.is_empty());
        assert!(parse("\"\"").clauses.is_empty());
        assert!(parse("!!! +").clauses.is_empty());
        assert!(parse("!!!").clauses.is_empty());
    }

    #[test]
    fn normalizes_free_text_with_the_tokenizer() {
        assert_eq!(parse("HER2-POSITIVE").clauses, vec![term("her2-positive")]);
        assert_eq!(parse("CD4+").clauses, vec![term("cd4+")]);
        assert_eq!(
            parse("\"non-small cell lung cancer\"").clauses,
            vec![phrase(
                "non-small cell lung cancer",
                &["non-small", "cell", "lung", "cancer"]
            )]
        );
    }

    #[test]
    fn fuzz_never_panics() {
        const ALPHABET: [&str; 24] = [
            "condition:",
            "intervention:",
            "phase:",
            "status:",
            "country:",
            "city:",
            "state:",
            "title:",
            "\"",
            "-",
            ":",
            " ",
            "\t",
            "diabetes",
            "β",
            "細胞",
            "+",
            "(",
            ")",
            "\\",
            "\u{0}",
            "\"beta cell\"",
            "5mg/dL",
            "non-small",
        ];
        let mut rng = Rng::new(0xC0FF_EE00_1234_5678);
        for i in 0..10_000 {
            let input = if i % 2 == 0 {
                rng.arbitrary_string()
            } else {
                rng.pick_string(&ALPHABET)
            };
            let query = parse(&input);
            for clause in &query.clauses {
                match clause {
                    Clause::Term { term, .. } => {
                        assert!(!term.is_empty(), "empty term");
                        assert!(
                            !term.chars().any(char::is_whitespace),
                            "term contains whitespace"
                        );
                    }
                    Clause::Phrase { terms, .. } => {
                        assert!(!terms.is_empty(), "empty phrase");
                    }
                    Clause::Filter { value, .. } => {
                        assert!(!value.trim().is_empty(), "empty filter value");
                    }
                }
            }
        }
    }

    /// Renders one clause back to query text; the round-trip generator only
    /// produces clauses this rendering reproduces exactly.
    fn render(clause: &Clause) -> String {
        let sign = |negated: bool| if negated { "-" } else { "" };
        match clause {
            Clause::Term { term, negated } => format!("{}{term}", sign(*negated)),
            Clause::Phrase { text, negated, .. } => format!("{}\"{text}\"", sign(*negated)),
            Clause::Filter {
                field,
                value,
                negated,
            } => {
                let prefix = format!("{}{}", sign(*negated), field.as_str());
                if value.chars().any(char::is_whitespace) {
                    format!("{prefix}:\"{value}\"")
                } else {
                    format!("{prefix}:{value}")
                }
            }
        }
    }

    /// Random clause that is representable as query text: single-token terms,
    /// quote-free phrase text, and non-empty quote-free filter values.
    fn random_clause(rng: &mut Rng) -> Clause {
        const TERMS: [&str; 8] = [
            "alpha", "beta", "her2", "cd4", "diabetes", "breast", "cell", "asthma",
        ];
        const VALUES: [&str; 6] = [
            "diabetes",
            "United States",
            "phase-3",
            "germany",
            "type 2",
            "x",
        ];
        const FIELDS: [Field; 8] = [
            Field::Condition,
            Field::Intervention,
            Field::Phase,
            Field::Status,
            Field::Country,
            Field::City,
            Field::State,
            Field::Title,
        ];
        let negated = rng.below(2) == 0;
        match rng.below(3) {
            0 => Clause::Term {
                term: TERMS[rng.below(TERMS.len())].to_string(),
                negated,
            },
            1 => {
                let terms: Vec<String> = (0..=rng.below(3))
                    .map(|_| TERMS[rng.below(TERMS.len())].to_string())
                    .collect();
                Clause::Phrase {
                    text: terms.join(" "),
                    terms,
                    negated,
                }
            }
            _ => Clause::Filter {
                field: FIELDS[rng.below(FIELDS.len())],
                value: VALUES[rng.below(VALUES.len())].to_string(),
                negated,
            },
        }
    }

    #[test]
    fn ast_round_trips_through_text() {
        let mut rng = Rng::new(0x5EED_0BAD_CAFE);
        for case in 0..2_000 {
            let clauses: Vec<Clause> = (0..rng.below(5)).map(|_| random_clause(&mut rng)).collect();
            let text = clauses
                .iter()
                .map(render)
                .collect::<Vec<String>>()
                .join(" ");
            assert_eq!(parse(&text).clauses, clauses, "case {case}: {text:?}");
        }
    }
}
