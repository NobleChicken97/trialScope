//! Biomedical-aware tokenization.
//!
//! Clinical text mixes natural language with identifiers, lab values and
//! gene or protein names. The tokenizer keeps those units together:
//!
//! - letters and digits from any script form the core of a term;
//! - `-`, `.`, `/` and `+` stay inside a term when they connect to
//!   alphanumerics, so `HER2-positive`, `2.5`, `5mg/dL`, `IL-6` and `CD4+`
//!   survive as single terms;
//! - a trailing `+` is kept because it is meaningful (`CD4+`, `HER2+`), and a
//!   run of `+` is kept whole (`C++`);
//! - text is lowercased with full Unicode case mapping, independent of
//!   locale: Turkish dotted and dotless I follow Unicode rules, not a
//!   locale-specific rule.
//!
//! Greek letters are letters, so they stay inside terms as their character:
//! `TNF-α` becomes `tnf-α`. They are deliberately not transliterated to
//! `alpha`/`beta`: naive transliteration merges distinct terms (`µg` would
//! become `mug`), and mapping `α` to `alpha` belongs to synonym expansion,
//! not tokenization.
//!
//! CJK scripts are written without spaces between words, so a run of CJK
//! characters becomes one term rather than being dictionary-segmented. A
//! switch between CJK and non-CJK letters starts a new term (`患者CD4+`
//! becomes `患者` and `cd4+`); digits stay attached to either side.
//!
//! Each token carries byte offsets into the original input, so snippet
//! generation can highlight the exact source span.

use std::borrow::Cow;

/// One token produced by [`tokenize`].
///
/// `start` and `end` are byte offsets into the original input and always lie
/// on UTF-8 character boundaries. `term` is the normalized text; it borrows
/// from the input when lowercasing changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token<'a> {
    /// Normalized, lowercased term text.
    pub term: Cow<'a, str>,
    /// Byte offset of the first byte of the token in the input.
    pub start: usize,
    /// Byte offset one past the last byte of the token in the input.
    pub end: usize,
}

/// Tokenizes `input` into normalized terms with source byte offsets.
///
/// The rules are described in the [module documentation](self); in short,
/// alphanumeric runs are kept together with the joiners `-`, `.`, `/` and
/// `+`, and the result is lowercased. This function never panics: every byte
/// position it slices at comes from decoding the input itself, so arbitrary
/// UTF-8 (including mixed scripts and combining marks) is safe.
///
/// # Examples
///
/// ```
/// use browspriv_engine::tokenizer::tokenize;
///
/// let tokens = tokenize("HER2-positive CD4+ cells");
/// let terms: Vec<&str> = tokens.iter().map(|token| token.term.as_ref()).collect();
/// assert_eq!(terms, ["her2-positive", "cd4+", "cells"]);
/// assert_eq!(tokens[0].start, 0);
/// assert_eq!(tokens[0].end, "HER2-positive".len());
/// ```
#[must_use]
pub fn tokenize(input: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut pos = 0;

    while let Some(first) = input[pos..].chars().next() {
        if !first.is_alphanumeric() {
            pos += first.len_utf8();
            continue;
        }

        let start = pos;
        let mut last = first;
        pos += first.len_utf8();

        while let Some(next) = input[pos..].chars().next() {
            if next.is_alphanumeric() {
                if !same_run(last, next) {
                    break;
                }
                last = next;
                pos += next.len_utf8();
            } else if next == '+' {
                // `+` may trail (`CD4+`), but it only joins a following
                // alphanumeric of the same script run.
                let stays = input[pos + 1..]
                    .chars()
                    .next()
                    .is_none_or(|after| !after.is_alphanumeric() || same_run(last, after));
                if !stays {
                    break;
                }
                while input[pos..].starts_with('+') {
                    pos += 1;
                }
            } else if matches!(next, '-' | '.' | '/') {
                // An infix joiner must connect two alphanumerics of the same
                // script run.
                let joins = input[pos + next.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(|after| after.is_alphanumeric() && same_run(last, after));
                if !joins {
                    break;
                }
                pos += next.len_utf8();
            } else {
                break;
            }
        }

        push_token(&mut tokens, input, start, pos);
    }

    tokens
}

/// Appends the token spanning `start..end`, lowercasing it when needed.
fn push_token<'a>(tokens: &mut Vec<Token<'a>>, input: &'a str, start: usize, end: usize) {
    let raw = &input[start..end];
    let lowered = raw.to_lowercase();
    let term = if lowered == raw {
        Cow::Borrowed(raw)
    } else {
        Cow::Owned(lowered)
    };
    tokens.push(Token { term, start, end });
}

/// Whether `next` continues the same term as `previous`.
///
/// Digits attach to any script (`2型糖尿病`, `hba1c`); letters only continue a
/// run of the same script class, CJK or non-CJK.
fn same_run(previous: char, next: char) -> bool {
    if previous.is_numeric() || next.is_numeric() {
        return true;
    }
    is_cjk(previous) == is_cjk(next)
}

/// Whether `c` belongs to a script written without spaces between words.
///
/// This is a block-based heuristic, good enough to keep a Han run separate
/// from adjacent Latin text; it is not a full Unicode script property.
fn is_cjk(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1100..=0x11FF
            | 0x2E80..=0x2FDF
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

#[cfg(test)]
mod tests {
    use super::{Token, tokenize};
    use crate::test_support::Rng;

    fn terms(input: &str) -> Vec<String> {
        tokenize(input)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect()
    }

    #[test]
    fn keeps_biomedical_terms_together() {
        assert_eq!(terms("HER2-positive"), ["her2-positive"]);
        assert_eq!(terms("CD4+"), ["cd4+"]);
        assert_eq!(terms("5mg/dL"), ["5mg/dl"]);
        assert_eq!(terms("IL-6"), ["il-6"]);
        assert_eq!(
            terms("non-small cell lung cancer"),
            ["non-small", "cell", "lung", "cancer"]
        );
        assert_eq!(terms("2.5 mg"), ["2.5", "mg"]);
    }

    #[test]
    fn keeps_greek_letters_as_characters() {
        assert_eq!(terms("TNF-α"), ["tnf-α"]);
        assert_eq!(terms("ΑΒΓ"), ["αβγ"]);
        assert_eq!(terms("β-cell"), ["β-cell"]);
    }

    #[test]
    fn empty_or_punctuation_only_input_has_no_tokens() {
        assert!(terms("").is_empty());
        assert!(terms("   \t\n").is_empty());
        assert!(terms("!!! --- +").is_empty());
    }

    #[test]
    fn cjk_runs_and_mixed_scripts() {
        assert_eq!(terms("糖尿病患者"), ["糖尿病患者"]);
        assert_eq!(terms("患者CD4+ count"), ["患者", "cd4+", "count"]);
        assert_eq!(terms("2型糖尿病"), ["2型糖尿病"]);
        assert_eq!(
            terms("糖尿病 diabetes 患者"),
            ["糖尿病", "diabetes", "患者"]
        );
    }

    #[test]
    fn offsets_point_into_the_original_input() {
        let input = "IL-6 and CD4+";
        let tokens = tokenize(input);
        assert_eq!(tokens.len(), 3);
        let spans: Vec<&str> = tokens
            .iter()
            .map(|token| &input[token.start..token.end])
            .collect();
        assert_eq!(spans, ["IL-6", "and", "CD4+"]);
        assert_eq!(tokens[0].term.as_ref(), "il-6");
        assert_eq!(tokens[2].term.as_ref(), "cd4+");
    }

    #[test]
    fn lowercases_with_full_unicode_mapping() {
        // U+0130 lowercases to `i` plus a combining dot above.
        assert_eq!(terms("İstanbul"), ["i\u{307}stanbul"]);
        assert_eq!(terms("ÄÖÜ"), ["äöü"]);
    }

    #[test]
    fn drops_unattached_punctuation() {
        assert_eq!(terms("--placebo--"), ["placebo"]);
        assert_eq!(
            terms("(diabetes), hypertension."),
            ["diabetes", "hypertension"]
        );
        assert_eq!(terms("e.g. 5mg/dL)"), ["e.g", "5mg/dl"]);
        assert_eq!(terms("C++"), ["c++"]);
    }

    #[test]
    fn fuzz_never_panics_and_keeps_offsets_valid() {
        let mut rng = Rng::new(0x5EED_1234_ABCD_0001);
        for _ in 0..10_000 {
            let input = rng.arbitrary_string();
            let tokens: Vec<Token<'_>> = tokenize(&input);
            let mut previous_end = 0;
            for token in &tokens {
                assert!(token.start < token.end, "empty token span");
                assert!(token.end <= input.len(), "token past end of input");
                assert!(
                    input.is_char_boundary(token.start),
                    "start is not a char boundary"
                );
                assert!(
                    input.is_char_boundary(token.end),
                    "end is not a char boundary"
                );
                assert!(
                    token.start >= previous_end,
                    "tokens overlap or are unordered"
                );
                assert!(!token.term.is_empty(), "empty term");
                previous_end = token.end;
            }
        }
    }
}
