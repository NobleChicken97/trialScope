//! Best-window snippet generation with `<mark>` highlighting.
//!
//! A snippet is a window of at most [`SNIPPET_MAX_CHARS`] characters of the
//! field text around the densest cluster of matched query terms. Matches use
//! the same normalization as the index: text is tokenized with the biomedical
//! tokenizer and a token matches when one of its alphanumeric runs equals a
//! query term (query terms are already lowercase index terms). The window is
//! HTML-escaped before the `<mark>` tags are inserted, so the output is safe
//! to embed in a page.

use std::collections::HashSet;

use browspriv_engine::tokenize;

/// Maximum number of characters of source text in one snippet window.
pub const SNIPPET_MAX_CHARS: usize = 200;

/// Characters of context before the anchor match.
const CONTEXT_BEFORE: usize = 60;

/// Builds a snippet of at most `max_chars` source characters around the best
/// match cluster, wrapping matched spans in `<mark>` tags.
///
/// Returns an empty string for empty input. Without matches the text is simply
/// truncated to `max_chars` characters.
#[must_use]
pub fn make_snippet(text: &str, terms: &[String], max_chars: usize) -> String {
    let max_chars = max_chars.max(1);
    let total_chars = text.chars().count();
    if total_chars == 0 {
        return String::new();
    }

    let matches = match_spans(text, terms);
    if matches.is_empty() {
        return truncate_chars(text, max_chars);
    }

    let match_chars: Vec<(usize, usize)> = matches
        .iter()
        .map(|&(start, end)| (byte_to_char(text, start), byte_to_char(text, end)))
        .collect();

    // Keep the anchor inside the window even for very small windows.
    let before = CONTEXT_BEFORE.min(max_chars / 2);

    // Best window: the anchor whose window contains the most matches,
    // earliest anchor on ties.
    let mut best = (0_usize, 0_usize);
    for (index, &(start, _)) in match_chars.iter().enumerate() {
        let window_start = start.saturating_sub(before);
        let window_end = window_start.saturating_add(max_chars);
        let count = match_chars
            .iter()
            .filter(|&&(position, _)| position >= window_start && position < window_end)
            .count();
        if count > best.0 {
            best = (count, index);
        }
    }

    let anchor = match_chars[best.1].0;
    let mut start = anchor.saturating_sub(before);
    let mut end = start.saturating_add(max_chars).min(total_chars);
    if end <= anchor {
        end = anchor.saturating_add(1).min(total_chars);
        start = end.saturating_sub(max_chars);
    }

    // Do not start or end in the middle of a word.
    while start < anchor && !starts_word(text, start) {
        start += 1;
    }
    while end < total_chars && end > anchor && !starts_word(text, end) {
        end -= 1;
    }

    let window_start = char_to_byte(text, start);
    let window_end = char_to_byte(text, end);

    let mut output = String::new();
    if start > 0 {
        output.push('…');
    }
    let mut cursor = window_start;
    for &(match_start, match_end) in &matches {
        let span_start = match_start.max(window_start);
        let span_end = match_end.min(window_end);
        if span_start >= span_end {
            continue;
        }
        output.push_str(&escape_html(&text[cursor..span_start]));
        output.push_str("<mark>");
        output.push_str(&escape_html(&text[span_start..span_end]));
        output.push_str("</mark>");
        cursor = span_end;
    }
    output.push_str(&escape_html(&text[cursor..window_end]));
    if end < total_chars {
        output.push('…');
    }
    output
}

/// Byte ranges of tokens whose alphanumeric runs include a wanted term.
fn match_spans(text: &str, terms: &[String]) -> Vec<(usize, usize)> {
    let wanted: HashSet<&str> = terms.iter().map(String::as_str).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    tokenize(text)
        .into_iter()
        .filter(|token| {
            token
                .term
                .split(|character: char| !character.is_alphanumeric())
                .any(|run| wanted.contains(run))
        })
        .map(|token| (token.start, token.end))
        .collect()
}

/// Truncates to at most `max_chars` characters, marking the cut.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

/// Whether the character at `index` begins a word (or is whitespace).
fn starts_word(text: &str, index: usize) -> bool {
    text.chars().nth(index).is_none_or(char::is_whitespace)
}

/// Byte offset of the `char_index`-th character.
fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// Character index of a byte offset.
fn byte_to_char(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Escapes the HTML-significant characters of `text`.
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::{SNIPPET_MAX_CHARS, make_snippet};

    fn terms(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn highlights_a_match_in_the_middle() {
        let text = "A randomized study of breast cancer treatment in adults.";
        let snippet = make_snippet(text, &terms(&["breast"]), SNIPPET_MAX_CHARS);
        assert!(snippet.contains("<mark>breast</mark>"), "{snippet}");
        assert!(snippet.contains("cancer"), "{snippet}");
    }

    #[test]
    fn picks_the_window_with_the_most_matches() {
        let mut text = String::from("irrelevant filler words about the weather. ");
        text.push_str(&"padding sentence without hits. ".repeat(10));
        text.push_str("Diabetes and metformin response in type 2 diabetes.");
        let snippet = make_snippet(&text, &terms(&["diabetes", "metformin"]), SNIPPET_MAX_CHARS);
        assert!(snippet.contains("<mark>Diabetes</mark>"), "{snippet}");
        assert!(snippet.contains("<mark>metformin</mark>"), "{snippet}");
        assert!(snippet.starts_with('…'), "{snippet}");
    }

    #[test]
    fn source_window_respects_the_cap() {
        let text = "word ".repeat(200);
        let snippet = make_snippet(&text, &terms(&["missing"]), SNIPPET_MAX_CHARS);
        let source_chars = snippet.trim_end_matches('…').chars().count();
        assert!(source_chars <= SNIPPET_MAX_CHARS, "{source_chars}");
    }

    #[test]
    fn escapes_html_before_inserting_marks() {
        let text = "A <script>alert(1)</script> trial about breast cancer.";
        let snippet = make_snippet(text, &terms(&["breast"]), SNIPPET_MAX_CHARS);
        assert!(!snippet.contains("<script>"), "{snippet}");
        assert!(snippet.contains("&lt;script&gt;"), "{snippet}");
        assert!(snippet.contains("<mark>breast</mark>"), "{snippet}");
    }

    #[test]
    fn handles_multibyte_text_without_splitting_characters() {
        let text = "Étude sur le cancer du sein : naïve café, breast cancer cohort.";
        let snippet = make_snippet(text, &terms(&["breast"]), 40);
        assert!(snippet.contains("<mark>breast</mark>"), "{snippet}");
        assert!(
            snippet.contains("naïve") || snippet.starts_with('…'),
            "{snippet}"
        );
    }

    #[test]
    fn empty_text_and_no_match() {
        assert_eq!(make_snippet("", &terms(&["x"]), 20), "");
        let snippet = make_snippet("plain text", &terms(&["absent"]), 20);
        assert_eq!(snippet, "plain text");
    }
}
