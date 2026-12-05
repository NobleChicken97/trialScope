//! Text analysis on top of the tokenizer: stopword removal and stemming.
//!
//! [`tokenize`](crate::tokenize) normalizes and splits text; this module runs
//! the extra stages a retrieval system applies after tokenization:
//!
//! - **Stopword removal** ([`AnalyzerConfig::stopwords`]): drops English
//!   function words. Medical exceptions (`no`, `not`, `none`, `without`,
//!   `non`, `plus`) are never dropped: in eligibility text they carry the
//!   negation that decides whether a criterion applies.
//! - **Stemming** ([`AnalyzerConfig::stemming`]): [`Stemmer::Light`] strips
//!   conservative plural and verb-`s` endings; [`Stemmer::Porter`] is the
//!   full Porter (1980) algorithm, the same family Lucene's
//!   `EnglishAnalyzer` uses.
//!
//! Analysis runs after tokenization and never changes a token's byte
//! offsets, so snippet highlighting keeps working with analysis enabled.

use std::borrow::Cow;

use crate::tokenizer::{Token, tokenize};

/// Which stemmer the analyzer applies after tokenization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stemmer {
    /// Leave terms unchanged.
    #[default]
    None,
    /// Conservative plural and verb-`s` stripping.
    Light,
    /// The Porter (1980) stemming algorithm.
    Porter,
}

/// Analysis options applied to tokenized text.
///
/// The default ([`AnalyzerConfig::NONE`]) applies no analysis and reproduces
/// raw tokenizer output exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnalyzerConfig {
    /// Remove English stopwords; medical exceptions are always kept.
    pub stopwords: bool,
    /// Stemmer applied to the remaining terms.
    pub stemming: Stemmer,
}

impl AnalyzerConfig {
    /// No stopword removal and no stemming.
    pub const NONE: Self = Self {
        stopwords: false,
        stemming: Stemmer::None,
    };
}

/// English stopwords, the `EnglishAnalyzer` default set from Lucene.
///
/// The array is sorted for binary search. `no` and `not` appear in the
/// original Lucene list but are protected here by [`MEDICAL_EXCEPTIONS`].
pub const ENGLISH_STOPWORDS: [&str; 33] = [
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "for", "if", "in", "into", "is", "it",
    "no", "not", "of", "on", "or", "such", "that", "the", "their", "then", "there", "these",
    "they", "this", "to", "was", "will", "with",
];

/// Words that are never removed, even when they look like stopwords.
///
/// Negation changes the meaning of eligibility text ("no prior
/// chemotherapy", "not pregnant", "without warfarin"), and `non` and `plus`
/// are productive medical prefixes and joiners (`non-small`, `CD4+`).
pub const MEDICAL_EXCEPTIONS: [&str; 6] = ["no", "non", "none", "not", "plus", "without"];

/// Whether `term` is an English stopword that analysis should remove.
///
/// Medical exceptions are never stopwords.
#[must_use]
pub fn is_stopword(term: &str) -> bool {
    !MEDICAL_EXCEPTIONS.contains(&term) && ENGLISH_STOPWORDS.binary_search(&term).is_ok()
}

/// Tokenizes `input` and applies `config`'s analysis stages.
///
/// Stopword removal runs before stemming, matching the order of Lucene's
/// analyzer chain. Byte offsets are copied from the underlying tokenizer, so
/// each token still points into `input`.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // The config grows; keep the call sites borrowing.
pub fn tokenize_with<'a>(input: &'a str, config: &AnalyzerConfig) -> Vec<Token<'a>> {
    tokenize(input)
        .into_iter()
        .filter(|token| !(config.stopwords && is_stopword(&token.term)))
        .map(|token| {
            let Token { term, start, end } = token;
            let term = match config.stemming {
                Stemmer::None => term,
                Stemmer::Light => Cow::Owned(light_stem(&term)),
                Stemmer::Porter => Cow::Owned(porter_stem(&term)),
            };
            Token { term, start, end }
        })
        .collect()
}

/// Conservative plural and verb-`s` stripping.
///
/// The rules, in order:
///
/// 1. words ending in `ss`, `us` or `is` are unchanged (`class`, `status`,
///    `analysis`);
/// 2. `ies` becomes `y` when the word is longer than four characters
///    (`studies` -> `study`, `ponies` -> `pony`);
/// 3. otherwise one trailing `s` is dropped when the word is longer than
///    three characters (`trials` -> `trial`, `diseases` -> `disease`).
///
/// Rule 3 is deliberately blunt: `diabetes` also becomes `diabete`, but the
/// same rule applies to documents and queries, so matching is preserved.
#[must_use]
pub fn light_stem(term: &str) -> String {
    if term.ends_with("ss") || term.ends_with("us") || term.ends_with("is") {
        return term.to_owned();
    }
    if term.len() > 4 && term.ends_with("ies") {
        let mut stem = term[..term.len() - 3].to_owned();
        stem.push('y');
        return stem;
    }
    if term.len() > 3 && term.ends_with('s') {
        return term[..term.len() - 1].to_owned();
    }
    term.to_owned()
}

/// Stems `term` with the Porter (1980) algorithm.
///
/// The implementation follows steps 1a to 5b of the published paper and is
/// checked against its reference examples. It works on characters, so
/// non-ASCII terms pass through unchanged unless they end in an ASCII suffix
/// that matches a rule; digits and punctuation count as consonants, as in
/// the reference implementation.
#[must_use]
pub fn porter_stem(term: &str) -> String {
    let mut word: Vec<char> = term.chars().collect();
    word = porter_step_1a(word);
    word = porter_step_1b(word);
    word = porter_step_1c(word);
    word = porter_step_2(word);
    word = porter_step_3(word);
    word = porter_step_4(word);
    word = porter_step_5a(word);
    word = porter_step_5b(word);
    word.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Porter stemmer internals
// ---------------------------------------------------------------------------

/// Step 2 suffix replacements, longest suffix first.
const PORTER_STEP_2: [(&str, &str); 21] = [
    ("ational", "ate"),
    ("ization", "ize"),
    ("iveness", "ive"),
    ("fulness", "ful"),
    ("ousness", "ous"),
    ("biliti", "ble"),
    ("tional", "tion"),
    ("ation", "ate"),
    ("alism", "al"),
    ("iviti", "ive"),
    ("ousli", "ous"),
    ("entli", "ent"),
    ("aliti", "al"),
    ("ator", "ate"),
    ("enci", "ence"),
    ("anci", "ance"),
    ("izer", "ize"),
    ("abli", "able"),
    ("alli", "al"),
    ("logi", "log"),
    ("eli", "e"),
];

/// Step 3 suffix replacements.
const PORTER_STEP_3: [(&str, &str); 7] = [
    ("icate", "ic"),
    ("ative", ""),
    ("alize", "al"),
    ("iciti", "ic"),
    ("ical", "ic"),
    ("ful", ""),
    ("ness", ""),
];

/// Step 4 suffixes, all deleted; longest first.
const PORTER_STEP_4: [&str; 19] = [
    "ement", "ance", "ence", "able", "ible", "ment", "ant", "ent", "ion", "ism", "ate", "iti",
    "ous", "ive", "ize", "al", "er", "ic", "ou",
];

/// Vowel test used by the measure: `y` is a vowel after a consonant.
fn is_vowel(c: char, previous_vowel: bool) -> bool {
    match c {
        'a' | 'e' | 'i' | 'o' | 'u' => true,
        'y' => !previous_vowel,
        _ => false,
    }
}

/// Vowel/consonant classification of every character, left to right.
fn vowel_flags(word: &[char]) -> Vec<bool> {
    let mut flags = Vec::with_capacity(word.len());
    let mut previous_vowel = false;
    for &c in word {
        let vowel = is_vowel(c, previous_vowel);
        flags.push(vowel);
        previous_vowel = vowel;
    }
    flags
}

/// Porter's measure `m`: the number of vowel-consonant sequences.
fn measure(word: &[char]) -> usize {
    vowel_flags(word)
        .windows(2)
        .filter(|pair| pair[0] && !pair[1])
        .count()
}

/// Whether `word` contains a vowel.
fn contains_vowel(word: &[char]) -> bool {
    vowel_flags(word).contains(&true)
}

/// Whether `word` ends with `suffix`.
fn ends_with(word: &[char], suffix: &str) -> bool {
    let suffix: Vec<char> = suffix.chars().collect();
    word.len() >= suffix.len() && word[word.len() - suffix.len()..] == suffix[..]
}

/// Replaces the last `suffix_len` characters with `replacement`.
fn replace_suffix(word: &mut Vec<char>, suffix_len: usize, replacement: &str) {
    word.truncate(word.len() - suffix_len);
    word.extend(replacement.chars());
}

/// Whether `word` ends in a double consonant that step 1b may reduce.
///
/// `l`, `s` and `z` are kept, matching the reference examples (`fall`,
/// `hiss`, `fizz`).
fn ends_double_consonant(word: &[char]) -> bool {
    let len = word.len();
    len >= 2
        && word[len - 1] == word[len - 2]
        && !is_vowel(word[len - 1], false)
        && !matches!(word[len - 1], 'l' | 's' | 'z')
}

/// Whether `word` ends consonant-vowel-consonant with a final letter other
/// than `w`, `x` or `y`.
fn ends_cvc(word: &[char]) -> bool {
    let len = word.len();
    if len < 3 {
        return false;
    }
    let flags = vowel_flags(word);
    !flags[len - 3]
        && flags[len - 2]
        && !flags[len - 1]
        && !matches!(word[len - 1], 'w' | 'x' | 'y')
}

/// Step 1a: plural forms.
fn porter_step_1a(mut word: Vec<char>) -> Vec<char> {
    if ends_with(&word, "sses") {
        word.truncate(word.len() - 2);
    } else if ends_with(&word, "ies") {
        replace_suffix(&mut word, 3, "i");
    } else if !ends_with(&word, "ss") && ends_with(&word, "s") {
        // Delete only when the stem has a vowel not immediately before the
        // `s` (the paper keeps `gas` and `this` but reduces `gaps`).
        let stem = &word[..word.len() - 1];
        let flags = vowel_flags(stem);
        if flags.iter().take(stem.len().saturating_sub(1)).any(|&v| v) {
            word.pop();
        }
    }
    word
}

/// Step 1b: past participles and gerunds, then the e/ed/ing cleanups.
fn porter_step_1b(mut word: Vec<char>) -> Vec<char> {
    let mut stripped = false;
    if ends_with(&word, "eed") {
        if measure(&word[..word.len() - 3]) > 0 {
            word.truncate(word.len() - 1);
        }
    } else if ends_with(&word, "ed") {
        if contains_vowel(&word[..word.len() - 2]) {
            word.truncate(word.len() - 2);
            stripped = true;
        }
    } else if ends_with(&word, "ing") && contains_vowel(&word[..word.len() - 3]) {
        word.truncate(word.len() - 3);
        stripped = true;
    }
    if !stripped {
        return word;
    }
    if ends_with(&word, "at") || ends_with(&word, "bl") || ends_with(&word, "iz") {
        word.push('e');
    } else if ends_double_consonant(&word) {
        word.pop();
    } else if measure(&word) == 1 && ends_cvc(&word) {
        word.push('e');
    }
    word
}

/// Step 1c: terminal `y` becomes `i` when the stem has a vowel.
fn porter_step_1c(mut word: Vec<char>) -> Vec<char> {
    if ends_with(&word, "y")
        && contains_vowel(&word[..word.len() - 1])
        && let Some(last) = word.last_mut()
    {
        *last = 'i';
    }
    word
}

/// Applies one suffix-replacement step when the stem measure exceeds
/// `min_measure`.
fn porter_replace(word: &mut Vec<char>, rules: &[(&str, &str)], min_measure: usize) {
    for (suffix, replacement) in rules {
        if ends_with(word, suffix) {
            let suffix_len = suffix.chars().count();
            if measure(&word[..word.len() - suffix_len]) > min_measure {
                replace_suffix(word, suffix_len, replacement);
            }
            return;
        }
    }
}

/// Step 2: derivational suffixes with `m > 0`.
fn porter_step_2(mut word: Vec<char>) -> Vec<char> {
    porter_replace(&mut word, &PORTER_STEP_2, 0);
    word
}

/// Step 3: more derivational suffixes with `m > 0`.
fn porter_step_3(mut word: Vec<char>) -> Vec<char> {
    porter_replace(&mut word, &PORTER_STEP_3, 0);
    word
}

/// Step 4: suffixes deleted when `m > 1`; `ion` only after `s` or `t`.
fn porter_step_4(mut word: Vec<char>) -> Vec<char> {
    for suffix in PORTER_STEP_4 {
        if ends_with(&word, suffix) {
            let suffix_len = suffix.chars().count();
            let stem_len = word.len() - suffix_len;
            if measure(&word[..stem_len]) > 1 {
                let stem_ends_ok = suffix != "ion"
                    || word[..stem_len]
                        .last()
                        .is_some_and(|&c| matches!(c, 's' | 't'));
                if stem_ends_ok {
                    word.truncate(stem_len);
                }
            }
            return word;
        }
    }
    word
}

/// Step 5a: drop a final `e` when `m > 1`, or when `m == 1` and the stem is
/// not consonant-vowel-consonant.
fn porter_step_5a(mut word: Vec<char>) -> Vec<char> {
    if ends_with(&word, "e") {
        let stem_len = word.len() - 1;
        let m = measure(&word[..stem_len]);
        if m > 1 || (m == 1 && !ends_cvc(&word[..stem_len])) {
            word.truncate(stem_len);
        }
    }
    word
}

/// Step 5b: a final double `l` loses one `l` when `m > 1`.
fn porter_step_5b(mut word: Vec<char>) -> Vec<char> {
    if ends_with(&word, "ll") && measure(&word[..word.len() - 1]) > 1 {
        word.pop();
    }
    word
}

#[cfg(test)]
mod tests {
    use super::{
        AnalyzerConfig, ENGLISH_STOPWORDS, MEDICAL_EXCEPTIONS, Stemmer, is_stopword, light_stem,
        porter_stem, porter_step_1b, tokenize_with,
    };
    use crate::tokenizer::tokenize;

    fn assert_stems(cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            assert_eq!(porter_stem(input), *expected, "stemming {input}");
        }
    }

    #[test]
    fn english_stopwords_are_sorted_for_binary_search() {
        let mut sorted = ENGLISH_STOPWORDS;
        sorted.sort_unstable();
        assert_eq!(sorted, ENGLISH_STOPWORDS);
    }

    #[test]
    fn medical_exceptions_are_never_stopwords() {
        for exception in MEDICAL_EXCEPTIONS {
            assert!(!is_stopword(exception), "{exception} must be kept");
        }
        assert!(is_stopword("the"));
        assert!(is_stopword("with"));
        assert!(is_stopword("was"));
        assert!(!is_stopword("cancer"));
        assert!(!is_stopword(""));
    }

    #[test]
    fn porter_step_1a_reference_examples() {
        assert_stems(&[
            ("caresses", "caress"),
            ("ponies", "poni"),
            ("caress", "caress"),
            ("cats", "cat"),
            // The paper's vowel nuance: `gas` and `this` keep the s.
            ("gas", "gas"),
            ("this", "this"),
            ("gaps", "gap"),
            ("kiwis", "kiwi"),
        ]);
    }

    #[test]
    fn porter_step_1b_matches_the_paper_table() {
        // The paper's table is per step: `agreed`, `conflated` and `troubled`
        // are shortened again by steps 4 and 5a in the full pipeline.
        let cases = [
            ("feed", "feed"),
            ("agreed", "agree"),
            ("plastered", "plaster"),
            ("bled", "bled"),
            ("motoring", "motor"),
            ("sing", "sing"),
            ("conflated", "conflate"),
            ("troubled", "trouble"),
            ("sized", "size"),
            ("hopping", "hop"),
            ("tanned", "tan"),
            ("falling", "fall"),
            ("hissing", "hiss"),
            ("fizzed", "fizz"),
            ("failing", "fail"),
            ("filing", "file"),
        ];
        for (input, expected) in cases {
            let chars: Vec<char> = input.chars().collect();
            let result: String = porter_step_1b(chars).into_iter().collect();
            assert_eq!(result, expected, "step 1b on {input}");
        }
    }

    #[test]
    fn porter_step_1c_reference_examples() {
        assert_stems(&[("happy", "happi"), ("sky", "sky")]);
    }

    #[test]
    fn porter_step_2_reference_examples() {
        assert_stems(&[
            ("relational", "relat"),
            ("conditional", "condit"),
            ("rational", "ration"),
            ("valenci", "valenc"),
            ("hesitanci", "hesit"),
            ("digitizer", "digit"),
            ("conformabli", "conform"),
            ("radicalli", "radic"),
            ("differentli", "differ"),
            ("vileli", "vile"),
            ("analogousli", "analog"),
            ("vietnamization", "vietnam"),
            ("predication", "predic"),
            ("operator", "oper"),
            ("feudalism", "feudal"),
            ("decisiveness", "decis"),
            ("hopefulness", "hope"),
            ("callousness", "callous"),
            ("formaliti", "formal"),
            ("sensitiviti", "sensit"),
            ("sensibiliti", "sensibl"),
        ]);
    }

    #[test]
    fn porter_step_3_reference_examples() {
        assert_stems(&[
            ("triplicate", "triplic"),
            ("formative", "form"),
            ("formalize", "formal"),
            ("electriciti", "electr"),
            ("electrical", "electr"),
            ("hopeful", "hope"),
            ("goodness", "good"),
        ]);
    }

    #[test]
    fn porter_step_4_reference_examples() {
        assert_stems(&[
            ("revival", "reviv"),
            ("allowance", "allow"),
            ("inference", "infer"),
            ("airliner", "airlin"),
            ("gyroscopic", "gyroscop"),
            ("adjustable", "adjust"),
            ("defensible", "defens"),
            ("irritant", "irrit"),
            ("replacement", "replac"),
            ("adjustment", "adjust"),
            ("dependent", "depend"),
            ("adoption", "adopt"),
            ("homologou", "homolog"),
            ("communism", "commun"),
            ("activate", "activ"),
            ("angulariti", "angular"),
            ("homologous", "homolog"),
            ("effective", "effect"),
            ("bowdlerize", "bowdler"),
        ]);
    }

    #[test]
    fn porter_step_5_reference_examples() {
        assert_stems(&[
            ("probate", "probat"),
            ("rate", "rate"),
            ("cease", "ceas"),
            ("controlling", "control"),
            ("rolling", "roll"),
            ("roll", "roll"),
            ("controll", "control"),
        ]);
    }

    #[test]
    fn porter_leaves_biomedical_identifiers_alone() {
        assert_stems(&[
            ("cd4+", "cd4+"),
            ("tnf-α", "tnf-α"),
            ("5mg/dl", "5mg/dl"),
            ("β-cell", "β-cell"),
            ("", ""),
        ]);
    }

    #[test]
    fn light_stemmer_rules() {
        let cases = [
            ("trial", "trial"),
            ("trials", "trial"),
            ("disease", "disease"),
            ("diseases", "disease"),
            ("ponies", "pony"),
            ("ties", "tie"),
            ("class", "class"),
            ("status", "status"),
            ("analysis", "analysis"),
            ("gas", "gas"),
        ];
        for (input, expected) in cases {
            assert_eq!(light_stem(input), expected, "light stemming {input}");
        }
    }

    #[test]
    fn tokenize_with_none_matches_plain_tokenization() {
        let input = "HER2-positive CD4+ 2.5 mg non-small";
        let plain: Vec<String> = tokenize(input)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        let analyzed: Vec<String> = tokenize_with(input, &AnalyzerConfig::NONE)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        assert_eq!(plain, analyzed);
    }

    #[test]
    fn tokenize_with_removes_stopwords_but_keeps_medical_exceptions() {
        let input = "No prior chemotherapy is required for the trial without warfarin";
        let config = AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::None,
        };
        let terms: Vec<String> = tokenize_with(input, &config)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        assert_eq!(
            terms,
            [
                "no",
                "prior",
                "chemotherapy",
                "required",
                "trial",
                "without",
                "warfarin"
            ]
        );
    }

    #[test]
    fn tokenize_with_stems_after_stopword_removal() {
        let input = "the cancers are treated";
        let config = AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::Porter,
        };
        let terms: Vec<String> = tokenize_with(input, &config)
            .into_iter()
            .map(|token| token.term.into_owned())
            .collect();
        assert_eq!(terms, ["cancer", "treat"]);
    }

    #[test]
    fn tokenize_with_keeps_offsets_into_the_input() {
        let input = "the cancer trial";
        let config = AnalyzerConfig {
            stopwords: true,
            stemming: Stemmer::Light,
        };
        let tokens = tokenize_with(input, &config);
        let spans: Vec<&str> = tokens
            .iter()
            .map(|token| &input[token.start..token.end])
            .collect();
        assert_eq!(spans, ["cancer", "trial"]);
        assert_eq!(tokens[0].term.as_ref(), "cancer");
    }
}
