//! Disease and gene relevance scoring for ranking patient-to-trial pairs.
//!
//! The rule verdict is a safety classification: 90% of judged pairs share one
//! verdict and it carries no within-bucket score, so it cannot order results
//! (`docs/research/ELIGIBILITY-RANKING.md` section 1.2 measured it at nDCG@10
//! 0.130 against 0.131 for a random order). This module produces the ordering
//! signal: how well a trial's disease, gene/variant and demographics match the
//! patient, following the TREC-PM relevance definition (disease exact or more
//! specific, at least one gene exact, demographic exact or not discussed).
//!
//! # Score
//!
//! `score = (disease_weight * disease + gene_weight * gene) / (disease_weight +
//! gene_weight)`, in `[0, 1]`. Both components are graded, not binary:
//!
//! - **Disease** takes the best of four strands: the trial's structured
//!   `conditions` (set relation against one profile condition: exact, more
//!   specific, more general or partial), the brief title, the summary and the
//!   first [`RelevanceConfig::eligibility_scan_chars`] characters of the
//!   eligibility text. Each profile condition is scored on its own and the best
//!   match wins. A full token match in several strands adds
//!   [`RelevanceConfig::multi_strand_bonus`].
//! - **Gene** is exact when the symbol (or a known alias) and the variant both
//!   appear in the trial text, weaker when only one of them does. Class
//!   variants are matched by their synonyms (`amplification` against
//!   "overexpression" or "positive", `deletion` against "loss", `methylation`
//!   against "hypermethylated"), and a protein change also matches a different
//!   substitution at the same position (`V600K` for `V600E`). The position
//!   rule is kept because the stricter form loses gene coverage on 6% of
//!   Definitely-Relevant pairs at no measured cost in nDCG@10.
//!
//! Demographic compatibility is a **veto**, not a reward: an unknown
//! demographic must not change the score, so compatibility never adds points;
//! an incompatible sex or age caps the total at
//! [`RelevanceConfig::incompatible_cap`].
//!
//! # Normalization
//!
//! Tokens are lowercased alphanumeric runs with two-character-and-longer
//! content words; plurals of the generic terms are folded; `carcinoma`,
//! `neoplasm` and `tumour` are folded onto `cancer`/`tumor`; and a small
//! synonym/subtype table replaces the pm-vocabulary phrases with their
//! canonical tokens (`NSCLC`, `GIST`, `CRC`, `HNSCC`, `SCLC`, `RCC`, `HCC`,
//! `GBM`, `AML`, `CLL`, `MDS`, `PDAC`, `ESCC`, `NHL`), so
//! "non-small cell lung cancer" and "NSCLC" compare equal and "colon cancer"
//! meets "colorectal cancer".
//!
//! The `MeSH` concept dictionary the server already loads was measured as an
//! alternative normalizer: canonical-concept equality lowered nDCG@10 on
//! TREC-PM 2019 from 0.524 to 0.497 and did not change the operating point, so
//! this module stays dictionary-free and deterministic
//! (`docs/benchmarks/eligibility-trec-pm.md`, relevance ranker section).
//!
//! Every weight is a field of [`RelevanceConfig`], so a caller can re-weight
//! without touching the logic. The defaults are the measured configuration.

/// Weights and limits of the relevance scorer.
#[derive(Debug, Clone, PartialEq)]
pub struct RelevanceConfig {
    /// Weight of the disease component.
    pub disease_weight: f32,
    /// Weight of the gene component.
    pub gene_weight: f32,
    /// Disease score when the trial's condition equals the patient's.
    pub exact_disease: f32,
    /// Disease score when the trial's condition is a strict superset (a more
    /// specific disease than the patient's).
    pub more_specific_disease: f32,
    /// Disease score when the trial's condition is a strict subset (a more
    /// general disease than the patient's).
    pub more_general_disease: f32,
    /// Disease score multiplier for a partial token overlap; multiplied by the
    /// weighted share of the patient's disease tokens that matched.
    pub partial_disease: f32,
    /// Multiplier for a full disease token match in the brief title.
    pub title_weight: f32,
    /// Multiplier for a full disease token match in the summary.
    pub summary_weight: f32,
    /// Multiplier for a full disease token match in the eligibility prefix.
    pub eligibility_weight: f32,
    /// Bonus when two or more disease strands match fully.
    pub multi_strand_bonus: f32,
    /// Gene score when the symbol and the variant both appear.
    pub gene_exact: f32,
    /// Gene score when only the symbol appears.
    pub gene_only: f32,
    /// Gene score when only the variant appears.
    pub variant_only: f32,
    /// Characters of the eligibility text scanned for disease tokens.
    pub eligibility_scan_chars: usize,
    /// Whether an incompatible sex or age caps the score.
    pub demographic_veto: bool,
    /// Cap applied when the demographics are incompatible.
    pub incompatible_cap: f32,
    /// Score at or above which a pair is *on target* for this patient.
    ///
    /// The default is the largest round cut (0.05 grid) that keeps the
    /// false-exclusion budget on TREC-PM 2019: at 0.45 it keeps 95.5% of
    /// Definitely-Relevant trials at a 4.5% false-exclusion rate, and every cut
    /// in 0.375..=0.475 meets both the 0.15 F1 floor and the 5% budget
    /// (`docs/benchmarks/eligibility-trec-pm.md`).
    pub on_target_threshold: f32,
}

impl Default for RelevanceConfig {
    fn default() -> Self {
        Self {
            disease_weight: 0.6,
            gene_weight: 0.4,
            exact_disease: 1.0,
            more_specific_disease: 0.9,
            more_general_disease: 0.45,
            partial_disease: 0.3,
            title_weight: 0.9,
            summary_weight: 0.8,
            eligibility_weight: 0.6,
            multi_strand_bonus: 0.1,
            gene_exact: 1.0,
            gene_only: 0.6,
            variant_only: 0.35,
            eligibility_scan_chars: 1200,
            demographic_veto: true,
            incompatible_cap: 0.25,
            on_target_threshold: 0.45,
        }
    }
}

/// Trial-side text and structured fields the scorer reads.
#[derive(Debug, Clone, Default)]
pub struct TrialText<'a> {
    /// Brief registry title.
    pub title: &'a str,
    /// Registry summary.
    pub summary: &'a str,
    /// Eligibility text.
    pub eligibility: &'a str,
    /// Structured condition names from the registry.
    pub conditions: &'a [String],
    /// Registry sex restriction (`FEMALE`, `MALE`, `ALL` or empty).
    pub sex: Option<&'a str>,
    /// Minimum age in days.
    pub min_age_days: Option<u32>,
    /// Maximum age in days.
    pub max_age_days: Option<u32>,
}

/// How the trial's disease relates to the patient's condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiseaseLevel {
    /// Same tokens.
    Exact,
    /// The trial names a more specific disease (adds tokens).
    MoreSpecific,
    /// The trial names a more general disease (drops tokens).
    MoreGeneral,
    /// Part of the patient's disease tokens match.
    Partial,
    /// No token matches.
    None,
}

impl DiseaseLevel {
    /// Wire name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::MoreSpecific => "more_specific",
            Self::MoreGeneral => "more_general",
            Self::Partial => "partial",
            Self::None => "none",
        }
    }
}

/// The disease component of a relevance score.
#[derive(Debug, Clone, PartialEq)]
pub struct DiseaseMatch {
    /// Specificity level.
    pub level: DiseaseLevel,
    /// Component score in `[0, 1]`.
    pub score: f32,
    /// Which strand produced the score: `condition`, `title`, `summary`,
    /// `eligibility` or `none`.
    pub strand: &'static str,
    /// The trial condition the match came from, when it came from one.
    pub condition: Option<String>,
    /// Patient disease tokens found in the best strand.
    pub matched: Vec<String>,
    /// Number of strands with a full token match.
    pub full_strands: usize,
}

/// How the trial's gene/variant matches the patient's biomarker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneLevel {
    /// Symbol and variant both appear.
    Exact,
    /// Only the symbol appears.
    GeneOnly,
    /// Only the variant appears.
    VariantOnly,
    /// Neither appears (or the patient has no biomarker).
    None,
}

impl GeneLevel {
    /// Wire name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::GeneOnly => "gene_only",
            Self::VariantOnly => "variant_only",
            Self::None => "none",
        }
    }
}

/// The gene component of a relevance score.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneMatch {
    /// Match level.
    pub level: GeneLevel,
    /// Component score in `[0, 1]`.
    pub score: f32,
    /// Gene symbol the patient's biomarker named, when parsed.
    pub symbol: Option<String>,
    /// Variant the patient's biomarker named, when parsed.
    pub variant: Option<String>,
}

/// Demographic compatibility between the patient and the trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemographicMatch {
    /// Sex and age are inside the trial's bounds.
    Compatible,
    /// The trial does not state them, or the profile does not carry them.
    Unknown,
    /// The trial restricts sex or age away from the patient.
    Incompatible,
}

impl DemographicMatch {
    /// Wire name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compatible => "compatible",
            Self::Unknown => "unknown",
            Self::Incompatible => "incompatible",
        }
    }
}

/// One scored pair.
#[derive(Debug, Clone, PartialEq)]
pub struct Relevance {
    /// Total score in `[0, 1]`.
    pub score: f32,
    /// Whether `score` reaches [`RelevanceConfig::on_target_threshold`].
    pub on_target: bool,
    /// Disease component.
    pub disease: DiseaseMatch,
    /// Gene component.
    pub gene: GeneMatch,
    /// Demographic compatibility.
    pub demographic: DemographicMatch,
    /// One-sentence explanation built from trial-side facts only.
    pub why: String,
}

/// Disease tokens treated as content-free on their own.
const GENERIC_TERMS: &[&str] = &[
    "cancer",
    "carcinoma",
    "disease",
    "disorder",
    "malignancy",
    "neoplasm",
    "syndrome",
    "tumor",
];

/// Function words dropped before comparison.
const STOPWORDS: &[&str] = &[
    "a", "an", "and", "at", "by", "for", "in", "of", "on", "or", "the", "to", "with",
];

/// Plural forms folded onto their singular.
const PLURALS: &[(&str, &str)] = &[
    ("cancers", "cancer"),
    ("carcinomas", "carcinoma"),
    ("diseases", "disease"),
    ("disorders", "disorder"),
    ("malignancies", "malignancy"),
    ("neoplasms", "neoplasm"),
    ("syndromes", "syndrome"),
    ("tumors", "tumor"),
    ("tumours", "tumor"),
];

/// Tissue-word synonyms folded onto one token.
const TOKEN_SYNONYMS: &[(&str, &str)] = &[
    ("carcinoma", "cancer"),
    ("neoplasm", "cancer"),
    ("tumour", "tumor"),
];

/// Multiword disease phrases and the canonical tokens they stand for.
///
/// Ordered longest first: matching stops at the first phrase that covers a
/// token span, so `non small cell lung cancer` is not also read as
/// `small cell lung cancer`. `NSCLC` and `SCLC` are deliberately kept apart: a
/// small-cell trial is a different disease from a non-small-cell one, and the
/// plain tokenizer cannot tell them apart because `non-small` splits into
/// `non` + `small`.
const PHRASES: &[(&str, &[&str])] = &[
    (
        "head and neck squamous cell carcinoma",
        &["hnscc", "head", "neck", "squamous", "cancer"],
    ),
    (
        "esophageal squamous cell carcinoma",
        &["escc", "esophageal", "squamous", "cancer"],
    ),
    (
        "oesophageal squamous cell carcinoma",
        &["escc", "esophageal", "squamous", "cancer"],
    ),
    (
        "non small cell lung cancer",
        &["nsclc", "non", "small", "cell", "lung", "cancer"],
    ),
    (
        "non small cell lung carcinoma",
        &["nsclc", "non", "small", "cell", "lung", "cancer"],
    ),
    (
        "small cell lung cancer",
        &["sclc", "small", "cell", "lung", "cancer"],
    ),
    (
        "small cell lung carcinoma",
        &["sclc", "small", "cell", "lung", "cancer"],
    ),
    (
        "gastrointestinal stromal tumor",
        &["gist", "gastrointestinal", "stromal", "tumor"],
    ),
    (
        "gastrointestinal stromal tumour",
        &["gist", "gastrointestinal", "stromal", "tumor"],
    ),
    (
        "pancreatic ductal adenocarcinoma",
        &["pdac", "pancreatic", "ductal", "adenocarcinoma"],
    ),
    (
        "chronic lymphocytic leukemia",
        &["cll", "chronic", "lymphocytic", "leukemia"],
    ),
    (
        "myelodysplastic syndrome",
        &["mds", "myelodysplastic", "syndrome"],
    ),
    (
        "acute myeloid leukemia",
        &["aml", "acute", "myeloid", "leukemia"],
    ),
    (
        "non hodgkin lymphoma",
        &["nhl", "non", "hodgkin", "lymphoma"],
    ),
    (
        "colorectal cancer",
        &["crc", "colon", "colorectal", "cancer"],
    ),
    (
        "colorectal carcinoma",
        &["crc", "colon", "colorectal", "cancer"],
    ),
    ("colon cancer", &["crc", "colon", "colorectal", "cancer"]),
    ("colon carcinoma", &["crc", "colon", "colorectal", "cancer"]),
    ("renal cell carcinoma", &["rcc", "renal", "cell", "cancer"]),
    (
        "hepatocellular carcinoma",
        &["hcc", "liver", "hepatocellular", "cancer"],
    ),
    ("glioblastoma multiforme", &["gbm", "glioblastoma"]),
    (
        "nsclc",
        &["nsclc", "non", "small", "cell", "lung", "cancer"],
    ),
    ("sclc", &["sclc", "small", "cell", "lung", "cancer"]),
    ("gist", &["gist", "gastrointestinal", "stromal", "tumor"]),
    ("crc", &["crc", "colon", "colorectal", "cancer"]),
    ("hnscc", &["hnscc", "head", "neck", "squamous", "cancer"]),
    ("rcc", &["rcc", "renal", "cell", "cancer"]),
    ("hcc", &["hcc", "liver", "hepatocellular", "cancer"]),
    ("gbm", &["gbm", "glioblastoma"]),
    ("aml", &["aml", "acute", "myeloid", "leukemia"]),
    ("cll", &["cll", "chronic", "lymphocytic", "leukemia"]),
    ("mds", &["mds", "myelodysplastic", "syndrome"]),
    ("pdac", &["pdac", "pancreatic", "ductal", "adenocarcinoma"]),
    ("escc", &["escc", "esophageal", "squamous", "cancer"]),
    ("nhl", &["nhl", "non", "hodgkin", "lymphoma"]),
];

/// Gene symbols and the aliases that name the same gene in trial text.
const GENE_ALIASES: &[(&str, &[&str])] = &[
    (
        "ERBB2",
        &["her2", "her-2", "her2/neu", "her-2/neu", "erbb2", "neu"],
    ),
    ("KIT", &["cd117", "c-kit", "ckit"]),
    ("EGFR", &["erbb1", "her1", "erbb1"]),
    ("PDGFRA", &["cd140a"]),
    ("TP53", &["p53"]),
    ("BRAF", &["b-raf"]),
    ("KRAS", &["k-ras"]),
    ("NRAS", &["n-ras"]),
    ("HRAS", &["h-ras"]),
    ("MET", &["c-met", "cmet"]),
    ("ALK", &["cd246"]),
    ("SCN5A", &["nav1.5"]),
    ("KCNH2", &["herg"]),
    ("AURKA", &["aurora-a", "aurora a"]),
    ("PIK3CA", &["pi3k-alpha", "pi3kalpha"]),
    ("BRCA1", &["brca-1"]),
    ("BRCA2", &["brca-2"]),
];

/// Matches `amplification` and its clinical synonyms.
const AMPLIFICATION_CUES: &[&str] = &[
    "amplif",
    "overexpress",
    "over-express",
    "positive",
    "positivity",
];
/// Matches `deletion` and its clinical synonyms.
const DELETION_CUES: &[&str] = &["delet", "loss", "losses"];
/// Matches `methylation` and its clinical synonyms.
const METHYLATION_CUES: &[&str] = &["methylat", "hypermethylat"];

/// Scores `profile` against `trial` with `config`.
///
/// The score never panics and is deterministic for the same inputs.
#[must_use]
pub fn relevance(
    profile: &crate::PatientProfile,
    trial: &TrialText<'_>,
    config: &RelevanceConfig,
) -> Relevance {
    let disease = score_disease(profile, trial, config);
    let gene = score_gene(profile, trial, config);
    let demographic = demographic_match(profile, trial);
    let total_weight = config.disease_weight + config.gene_weight;
    let mut score = if total_weight > 0.0 {
        (config.disease_weight * disease.score + config.gene_weight * gene.score) / total_weight
    } else {
        0.0
    };
    if config.demographic_veto && demographic == DemographicMatch::Incompatible {
        score = score.min(config.incompatible_cap);
    }
    let why = explain(&disease, &gene, demographic);
    let score = (score * 10_000.0).round() / 10_000.0;
    Relevance {
        score,
        on_target: score >= config.on_target_threshold,
        disease,
        gene,
        demographic,
        why,
    }
}

/// Lowercased content tokens of `text`, with plurals and tissue synonyms
/// folded and phrase synonyms expanded.
#[must_use]
pub fn disease_tokens(text: &str) -> Vec<String> {
    let mut base = Vec::new();
    for word in words(text) {
        if word.chars().count() < 2 || STOPWORDS.contains(&word.as_str()) {
            continue;
        }
        base.push(fold(&word));
    }
    // Phrase synonyms: a matched phrase contributes its canonical tokens, and
    // an already expanded span is not matched again by a shorter phrase. The
    // phrase's own tokens stay in the result, so an unmatched qualifier
    // ("mucosal melanoma") still counts.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut extra: Vec<String> = Vec::new();
    for (phrase, expansion) in PHRASES {
        let needle: Vec<&str> = phrase.split(' ').collect();
        if needle.is_empty() || needle.len() > base.len() {
            continue;
        }
        let last = base.len() - needle.len();
        for start in 0..=last {
            if base[start..start + needle.len()]
                .iter()
                .zip(&needle)
                .any(|(token, word)| token != word)
            {
                continue;
            }
            let end = start + needle.len();
            if spans.iter().any(|(from, to)| start < *to && *from < end) {
                continue;
            }
            spans.push((start, end));
            for token in *expansion {
                if !base.iter().any(|present| present == token)
                    && !extra.iter().any(|present| present == token)
                {
                    extra.push((*token).to_owned());
                }
            }
            break;
        }
    }
    base.extend(extra);
    base
}

/// Lowercased alphanumeric words of `text`.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            current.extend(character.to_lowercase());
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Folds one token onto its canonical spelling: plural first, then the
/// tissue synonym (`neoplasms` → `neoplasm` → `cancer`).
fn fold(word: &str) -> String {
    let singular = PLURALS
        .iter()
        .find(|(from, _)| word == *from)
        .map_or(word, |(_, to)| *to);
    TOKEN_SYNONYMS
        .iter()
        .find(|(from, _)| singular == *from)
        .map_or_else(|| singular.to_owned(), |(_, to)| (*to).to_owned())
}

/// Weight of one disease token: generic tissue words carry little evidence.
fn token_weight(token: &str) -> f32 {
    if GENERIC_TERMS.contains(&token) {
        0.3
    } else {
        1.0
    }
}

/// Set of disease tokens with their weights.
fn weighted_set(text: &str) -> Vec<(String, f32)> {
    let mut out: Vec<(String, f32)> = Vec::new();
    for token in disease_tokens(text) {
        if !out.iter().any(|(present, _)| *present == token) {
            let weight = token_weight(&token);
            out.push((token, weight));
        }
    }
    out
}

/// Weighted share of `query` tokens present in `candidate`.
fn coverage(query: &[(String, f32)], candidate: &[(String, f32)]) -> (f32, Vec<String>) {
    let total: f32 = query.iter().map(|(_, weight)| weight).sum();
    if total <= 0.0 {
        return (0.0, Vec::new());
    }
    let mut matched = Vec::new();
    let mut covered = 0.0;
    for (token, weight) in query {
        if candidate.iter().any(|(present, _)| present == token) {
            covered += weight;
            matched.push(token.clone());
        }
    }
    (covered / total, matched)
}

/// Specificity of a condition token set against the query token set.
fn condition_level(
    query: &[(String, f32)],
    condition: &[(String, f32)],
    config: &RelevanceConfig,
) -> (DiseaseLevel, f32, Vec<String>) {
    if condition.is_empty() || query.is_empty() {
        return (DiseaseLevel::None, 0.0, Vec::new());
    }
    let query_only: Vec<&String> = query
        .iter()
        .map(|(token, _)| token)
        .filter(|token| !condition.iter().any(|(present, _)| present == *token))
        .collect();
    let condition_only: Vec<&String> = condition
        .iter()
        .map(|(token, _)| token)
        .filter(|token| !query.iter().any(|(present, _)| present == *token))
        .collect();
    if query_only.is_empty() && condition_only.is_empty() {
        return (DiseaseLevel::Exact, config.exact_disease, tokens_of(query));
    }
    if query_only.is_empty() {
        return (
            DiseaseLevel::MoreSpecific,
            config.more_specific_disease,
            tokens_of(query),
        );
    }
    if condition_only.is_empty() {
        return (
            DiseaseLevel::MoreGeneral,
            config.more_general_disease,
            tokens_of(condition),
        );
    }
    let (share, matched) = coverage(query, condition);
    if share > 0.0 {
        (
            DiseaseLevel::Partial,
            config.partial_disease * share,
            matched,
        )
    } else {
        (DiseaseLevel::None, 0.0, Vec::new())
    }
}

/// Tokens of a weighted set, in order.
fn tokens_of(set: &[(String, f32)]) -> Vec<String> {
    set.iter().map(|(token, _)| token.clone()).collect()
}

/// Disease component of the score: the best match over the profile's
/// conditions.
///
/// Each condition is scored on its own and the best match wins, so a second
/// condition (a comorbidity, or one extracted from free text) cannot dilute
/// the disease that actually matches the trial.
fn score_disease(
    profile: &crate::PatientProfile,
    trial: &TrialText<'_>,
    config: &RelevanceConfig,
) -> DiseaseMatch {
    let mut best = DiseaseMatch {
        level: DiseaseLevel::None,
        score: 0.0,
        strand: "none",
        condition: None,
        matched: Vec::new(),
        full_strands: 0,
    };
    for condition in &profile.conditions {
        let query = weighted_set(condition);
        if query.is_empty() {
            continue;
        }
        let found = score_condition(&query, trial, config);
        if found.score > best.score {
            best = found;
        }
    }
    best
}

/// Scores one patient condition against the trial.
fn score_condition(
    query: &[(String, f32)],
    trial: &TrialText<'_>,
    config: &RelevanceConfig,
) -> DiseaseMatch {
    let mut best = DiseaseMatch {
        level: DiseaseLevel::None,
        score: 0.0,
        strand: "none",
        condition: None,
        matched: Vec::new(),
        full_strands: 0,
    };
    // A condition made only of generic tissue words ("cancer", "neoplasm")
    // cannot establish a disease match: every oncological trial would satisfy
    // it. This also keeps a stray extraction from the free-text notes from
    // lifting a score.
    if !query.iter().any(|(_, weight)| *weight >= 1.0) {
        return best;
    }
    // Strand 1: the structured condition field, where a set relation can
    // distinguish exact / more specific / more general.
    for condition in trial.conditions {
        let candidate = weighted_set(condition);
        let (level, score, matched) = condition_level(query, &candidate, config);
        if score > best.score {
            best = DiseaseMatch {
                level,
                score,
                strand: "condition",
                condition: Some(condition.clone()),
                matched,
                full_strands: 0,
            };
        }
    }
    // Strands 2-4: free text. A text strand cannot see the set relation, so it
    // contributes only when the whole query token set is present.
    let prefix: String = trial
        .eligibility
        .chars()
        .take(config.eligibility_scan_chars)
        .collect();
    let strands: [(&str, &str, f32, bool); 3] = [
        ("title", trial.title, config.title_weight, true),
        ("summary", trial.summary, config.summary_weight, true),
        (
            "eligibility",
            prefix.as_str(),
            config.eligibility_weight,
            false,
        ),
    ];
    let mut full_strands = usize::from(
        best.strand == "condition"
            && matches!(best.level, DiseaseLevel::Exact | DiseaseLevel::MoreSpecific),
    );
    for (name, text, weight, counts) in strands {
        let candidate = weighted_set(text);
        let (share, matched) = coverage(query, &candidate);
        if counts && share >= 1.0 {
            full_strands += 1;
        }
        let score = weight * share;
        if score > best.score {
            best = DiseaseMatch {
                level: if share >= 1.0 {
                    DiseaseLevel::Exact
                } else {
                    DiseaseLevel::Partial
                },
                score,
                strand: name,
                condition: None,
                matched,
                full_strands: 0,
            };
        }
    }
    best.full_strands = full_strands;
    if full_strands >= 2 {
        best.score = (best.score + config.multi_strand_bonus).min(1.0);
    }
    best.score = (best.score * 10_000.0).round() / 10_000.0;
    best
}

/// Gene component of the score: the best match over the profile's biomarkers.
fn score_gene(
    profile: &crate::PatientProfile,
    trial: &TrialText<'_>,
    config: &RelevanceConfig,
) -> GeneMatch {
    let text = format!("{} {} {}", trial.title, trial.summary, trial.eligibility);
    let lower = text.to_lowercase();
    let compact: String = lower
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    let mut best = GeneMatch {
        level: GeneLevel::None,
        score: 0.0,
        symbol: None,
        variant: None,
    };
    for biomarker in &profile.biomarkers {
        let (symbol, variant) = parse_biomarker(biomarker);
        if symbol.is_empty() && variant.is_empty() {
            continue;
        }
        // A free-text biomarker field can carry a phrase ("high tumor
        // mutational burden", "microsatellite instability"); only a gene-like
        // symbol may match as a gene, or ordinary words would lift the score.
        let symbol_hit = gene_like(&symbol) && symbol_present(&lower, &symbol);
        let variant_hit = !variant.is_empty() && variant_present(&lower, &compact, &variant);
        let (level, score) = if symbol_hit && variant_hit {
            (GeneLevel::Exact, config.gene_exact)
        } else if symbol_hit {
            (GeneLevel::GeneOnly, config.gene_only)
        } else if variant_hit {
            (GeneLevel::VariantOnly, config.variant_only)
        } else {
            (GeneLevel::None, 0.0)
        };
        if score > best.score {
            best = GeneMatch {
                level,
                score,
                symbol: if symbol.is_empty() {
                    None
                } else {
                    Some(symbol.to_uppercase())
                },
                variant: if variant.is_empty() {
                    None
                } else {
                    Some(variant.clone())
                },
            };
        }
    }
    best
}

/// Splits a biomarker string into a gene symbol and a variant.
///
/// `BRAF (V600E)` is `BRAF` + `V600E`, `ATM deletion` is `ATM` + `deletion`
/// and `KIT exon 9` is `KIT` + `exon 9`.
#[must_use]
pub fn parse_biomarker(value: &str) -> (String, String) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }
    if let Some(open) = trimmed.find('(')
        && trimmed.ends_with(')')
    {
        let close = trimmed.len() - 1;
        if open < close {
            return (
                trimmed[..open].trim().to_owned(),
                trimmed[open + 1..close].trim().to_owned(),
            );
        }
    }
    match trimmed.find(char::is_whitespace) {
        Some(index) => (
            trimmed[..index].to_owned(),
            trimmed[index..].trim().to_owned(),
        ),
        None => (trimmed.to_owned(), String::new()),
    }
}

/// Whether a token looks like a gene symbol rather than an English word.
///
/// A gene symbol is at most twelve characters of letters, digits, `-` or `.`,
/// and is either written in capitals (`KRAS`, `BRCA1`) or is a known symbol
/// (`braf`, `her2`). `high`, `tumor` and `microsatellite` are rejected, so a
/// descriptive biomarker phrase cannot match as a gene.
fn gene_like(symbol: &str) -> bool {
    let trimmed = symbol.trim();
    let length = trimmed.chars().count();
    if !(2..=12).contains(&length)
        || !trimmed.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '.'
        })
    {
        return false;
    }
    let has_capital = trimmed
        .chars()
        .any(|character| character.is_ascii_uppercase());
    let has_lower = trimmed
        .chars()
        .any(|character| character.is_ascii_lowercase());
    if has_capital && !has_lower {
        return true;
    }
    known_gene(&trimmed.to_ascii_uppercase())
}

/// Whether `upper` is a known gene symbol or alias.
fn known_gene(upper: &str) -> bool {
    GENE_ALIASES.iter().any(|(name, aliases)| {
        *name == upper
            || aliases
                .iter()
                .any(|alias| alias.to_ascii_uppercase() == upper)
    })
}

/// Whether `symbol` (or one of its known aliases) appears as a word in
/// `lower`.
fn symbol_present(lower: &str, symbol: &str) -> bool {
    let upper = symbol.to_uppercase();
    let mut candidates: Vec<String> = vec![upper.clone()];
    for (name, aliases) in GENE_ALIASES {
        if *name == upper {
            candidates.extend(aliases.iter().map(|alias| (*alias).to_owned()));
        }
    }
    candidates
        .iter()
        .any(|candidate| contains_word(lower, &candidate.to_lowercase()))
}

/// Whether `needle` occurs in `haystack` with alphanumeric boundaries.
fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(offset) = haystack[start..].find(needle) {
        let begin = start + offset;
        let end = begin + needle.len();
        let before_ok = haystack[..begin]
            .chars()
            .next_back()
            .is_none_or(|character| !character.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|character| !character.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = begin + needle.len().max(1);
    }
    false
}

/// Whether `variant` appears in the trial text, by exact string, class
/// synonym, exon number or protein position.
fn variant_present(lower: &str, compact: &str, variant: &str) -> bool {
    let variant = variant.trim().to_lowercase();
    if variant.is_empty() {
        return false;
    }
    let compact_variant: String = variant
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if !variant.contains(' ') && !compact_variant.is_empty() && compact.contains(&compact_variant) {
        return true;
    }
    let tokens = words(lower);
    let cues: Option<&[&str]> = match compact_variant.as_str() {
        "amplification" | "amplified" | "amplification)" => Some(AMPLIFICATION_CUES),
        "deletion" | "deleted" | "loss" => Some(DELETION_CUES),
        "methylation" | "hypermethylation" => Some(METHYLATION_CUES),
        _ => None,
    };
    if let Some(cues) = cues
        && tokens
            .iter()
            .any(|token| cues.iter().any(|cue| token.starts_with(cue)))
    {
        return true;
    }
    if compact_variant.starts_with("exon") {
        // The first number in the variant is the exon: `exon 9 502_503
        // duplication` is exon 9. Read it from the spaced form, so the digits
        // of a following protein change are not glued on.
        let digits: String = variant
            .chars()
            .skip_while(|character| !character.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        let trimmed = digits.trim_start_matches('0');
        let digits = if trimmed.is_empty() { "0" } else { trimmed };
        if digits != "0"
            && tokens
                .windows(2)
                .any(|pair| pair[0] == "exon" && pair[1].trim_start_matches('0') == digits)
        {
            return true;
        }
    }
    // A protein change also matches by position: V600E against "V600 mutation".
    let characters: Vec<char> = compact_variant.chars().collect();
    if characters.len() >= 4
        && characters[0].is_ascii_alphabetic()
        && characters[characters.len() - 1].is_ascii_alphabetic()
        && characters[1..characters.len() - 1]
            .iter()
            .all(char::is_ascii_digit)
    {
        let position: String = characters[1..characters.len() - 1].iter().collect();
        return tokens.iter().any(|token| {
            let token: Vec<char> = token.chars().collect();
            token.len() >= 4
                && token[0].is_ascii_alphabetic()
                && token[token.len() - 1].is_ascii_alphabetic()
                && token[1..token.len() - 1].iter().all(char::is_ascii_digit)
                && token[1..token.len() - 1].iter().collect::<String>() == position
        });
    }
    false
}

/// Demographics: incompatible only when the trial restricts sex or age away
/// from the patient.
fn demographic_match(profile: &crate::PatientProfile, trial: &TrialText<'_>) -> DemographicMatch {
    let mut known = false;
    if let (Some(trial_sex), Some(profile_sex)) = (trial.sex.and_then(sex_of), profile.sex) {
        known = true;
        if matches!(
            (trial_sex, profile_sex),
            (crate::Sex::Female, crate::Sex::Male) | (crate::Sex::Male, crate::Sex::Female)
        ) {
            return DemographicMatch::Incompatible;
        }
    }
    if let Some(age_days) = profile.age_days {
        if let Some(min) = trial.min_age_days {
            known = true;
            if age_days < min {
                return DemographicMatch::Incompatible;
            }
        }
        if let Some(max) = trial.max_age_days {
            known = true;
            if age_days > max {
                return DemographicMatch::Incompatible;
            }
        }
    }
    if known {
        DemographicMatch::Compatible
    } else {
        DemographicMatch::Unknown
    }
}

/// Sex restriction of a trial, when it names one.
fn sex_of(restriction: &str) -> Option<crate::Sex> {
    match restriction.trim().to_ascii_lowercase().as_str() {
        "female" | "f" => Some(crate::Sex::Female),
        "male" | "m" => Some(crate::Sex::Male),
        _ => None,
    }
}

/// One-sentence explanation, built from trial-side facts only.
fn explain(disease: &DiseaseMatch, gene: &GeneMatch, demographic: DemographicMatch) -> String {
    let mut parts = Vec::new();
    match disease.level {
        DiseaseLevel::Exact => parts.push(format!("disease exact ({})", disease.strand)),
        DiseaseLevel::MoreSpecific => {
            parts.push("disease more specific than the profile".to_owned());
        }
        DiseaseLevel::MoreGeneral => {
            parts.push("disease more general than the profile".to_owned());
        }
        DiseaseLevel::Partial => {
            parts.push(format!("disease partly matches ({})", disease.strand));
        }
        DiseaseLevel::None => parts.push("no disease match".to_owned()),
    }
    if let Some(condition) = &disease.condition
        && !condition.is_empty()
    {
        parts.push(format!("condition \"{condition}\""));
    }
    let gene_text = match gene.level {
        GeneLevel::Exact => gene
            .symbol
            .as_deref()
            .map(|symbol| format!("gene {symbol} with variant")),
        GeneLevel::GeneOnly => gene
            .symbol
            .as_deref()
            .map(|symbol| format!("gene {symbol} only")),
        GeneLevel::VariantOnly => gene
            .variant
            .as_deref()
            .map(|variant| format!("variant {variant} only")),
        GeneLevel::None => Some("no gene match".to_owned()),
    };
    if let Some(text) = gene_text {
        parts.push(text);
    }
    parts.push(format!("demographics {}", demographic.as_str()));
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::{
        DemographicMatch, DiseaseLevel, GeneLevel, RelevanceConfig, TrialText, parse_biomarker,
        relevance,
    };
    use crate::{PatientProfile, Sex};

    fn profile(conditions: &[&str], biomarkers: &[&str]) -> PatientProfile {
        PatientProfile {
            conditions: conditions.iter().map(|value| (*value).to_owned()).collect(),
            biomarkers: biomarkers.iter().map(|value| (*value).to_owned()).collect(),
            ..PatientProfile::default()
        }
    }

    fn trial<'a>(conditions: &'a [String], title: &'a str) -> TrialText<'a> {
        TrialText {
            title,
            conditions,
            ..TrialText::default()
        }
    }

    #[test]
    fn exact_disease_and_exact_gene_score_one() {
        let conditions = vec!["Non-Small Cell Lung Cancer".to_owned()];
        let patient = profile(&["non-small cell lung cancer"], &["EGFR (T790M)"]);
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "Erlotinib for EGFR T790M non-small cell lung cancer",
                conditions: &conditions,
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.disease.level, DiseaseLevel::Exact);
        assert_eq!(relevance.gene.level, GeneLevel::Exact);
        assert!((relevance.score - 1.0).abs() < 1e-3, "{}", relevance.score);
    }

    #[test]
    fn more_general_disease_scores_lower_than_exact() {
        let general = vec!["Lung Cancer".to_owned()];
        let exact = vec!["Non-Small Cell Lung Cancer".to_owned()];
        let patient = profile(&["non-small cell lung cancer"], &[]);
        let config = RelevanceConfig::default();
        let general_score = relevance(&patient, &trial(&general, ""), &config).score;
        let exact_score = relevance(&patient, &trial(&exact, ""), &config).score;
        assert!(
            general_score < exact_score,
            "{general_score} !< {exact_score}"
        );
        assert!((general_score - 0.6 * 0.45).abs() < 1e-3, "{general_score}");
    }

    #[test]
    fn nsclc_and_non_small_cell_lung_cancer_compare_equal() {
        let acronym = vec!["NSCLC".to_owned()];
        let patient = profile(&["non-small cell lung cancer"], &[]);
        let relevance = relevance(&patient, &trial(&acronym, ""), &RelevanceConfig::default());
        assert_eq!(
            relevance.disease.level,
            DiseaseLevel::Exact,
            "{relevance:?}"
        );
    }

    #[test]
    fn small_cell_is_not_non_small_cell() {
        let small = vec!["Small Cell Lung Cancer".to_owned()];
        let patient = profile(&["non-small cell lung cancer"], &[]);
        let relevance = relevance(&patient, &trial(&small, ""), &RelevanceConfig::default());
        assert_ne!(
            relevance.disease.level,
            DiseaseLevel::Exact,
            "{relevance:?}"
        );
        assert_ne!(relevance.disease.level, DiseaseLevel::MoreSpecific);
    }

    #[test]
    fn colon_and_colorectal_compare_equal() {
        let colorectal = vec!["Colorectal Cancer".to_owned()];
        let patient = profile(&["colon cancer"], &[]);
        let relevance = relevance(
            &patient,
            &trial(&colorectal, ""),
            &RelevanceConfig::default(),
        );
        assert_eq!(
            relevance.disease.level,
            DiseaseLevel::Exact,
            "{relevance:?}"
        );
    }

    #[test]
    fn gene_alias_counts_as_the_symbol() {
        let patient = profile(&["colon cancer"], &["ERBB2 amplification"]);
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "Trastuzumab in HER2 positive colorectal cancer",
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.gene.level, GeneLevel::Exact, "{relevance:?}");
    }

    #[test]
    fn gene_without_variant_scores_between_exact_and_none() {
        let patient = profile(&["melanoma"], &["BRAF (V600E)"]);
        let config = RelevanceConfig::default();
        let without = relevance(
            &patient,
            &TrialText {
                title: "BRAF mutant melanoma study",
                ..TrialText::default()
            },
            &config,
        );
        assert_eq!(without.gene.level, GeneLevel::GeneOnly);
        assert!(without.gene.score < config.gene_exact && without.gene.score > 0.0);
    }

    #[test]
    fn same_position_variant_matches() {
        let patient = profile(&["melanoma"], &["BRAF (V600E)"]);
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "Dabrafenib in BRAF V600K mutation positive melanoma",
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.gene.level, GeneLevel::Exact, "{relevance:?}");
    }

    #[test]
    fn demographic_veto_caps_an_otherwise_exact_match() {
        let patient = PatientProfile {
            conditions: vec!["breast cancer".to_owned()],
            sex: Some(Sex::Male),
            ..PatientProfile::default()
        };
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "breast cancer",
                sex: Some("FEMALE"),
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.demographic, DemographicMatch::Incompatible);
        assert!(relevance.score <= 0.25, "{}", relevance.score);
    }

    #[test]
    fn unknown_demographics_do_not_change_the_score() {
        let patient = profile(&["melanoma"], &[]);
        let with_none = relevance(
            &patient,
            &trial(&[], "melanoma"),
            &RelevanceConfig::default(),
        );
        let with_all = relevance(
            &patient,
            &TrialText {
                title: "melanoma",
                sex: Some("ALL"),
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(with_none.demographic, DemographicMatch::Unknown);
        assert_eq!(with_none.score, with_all.score);
    }

    #[test]
    fn weights_are_configurable() {
        let config = RelevanceConfig {
            disease_weight: 1.0,
            gene_weight: 0.0,
            ..RelevanceConfig::default()
        };
        let patient = profile(&["melanoma"], &["BRAF (V600E)"]);
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "melanoma without the gene",
                ..TrialText::default()
            },
            &config,
        );
        assert!((relevance.score - relevance.disease.score).abs() < 1e-3);
    }

    #[test]
    fn parse_biomarker_splits_symbol_and_variant() {
        assert_eq!(
            parse_biomarker("BRAF (V600E)"),
            ("BRAF".to_owned(), "V600E".to_owned())
        );
        assert_eq!(
            parse_biomarker("ATM deletion"),
            ("ATM".to_owned(), "deletion".to_owned())
        );
        assert_eq!(
            parse_biomarker("KIT exon 9"),
            ("KIT".to_owned(), "exon 9".to_owned())
        );
        assert_eq!(
            parse_biomarker("ERBB2 amplification"),
            ("ERBB2".to_owned(), "amplification".to_owned())
        );
    }

    #[test]
    fn mesh_style_plural_conditions_fold_onto_the_synonym() {
        // Registry conditions are often MeSH-style plurals: `Colorectal
        // Neoplasms` must reach `colorectal cancer`, not stop at `neoplasm`.
        let relevance = relevance(
            &profile(&["colon cancer"], &[]),
            &trial(
                &["Colorectal Neoplasms".to_owned()],
                "A colorectal cancer study",
            ),
            &RelevanceConfig::default(),
        );
        assert_eq!(
            relevance.disease.level,
            DiseaseLevel::Exact,
            "{relevance:?}"
        );
    }

    #[test]
    fn exon_variant_uses_the_first_number() {
        let patient = profile(
            &["gastrointestinal stromal tumor"],
            &["KIT exon 9 502_503 duplication"],
        );
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "Imatinib in KIT exon 9 mutant GIST",
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.gene.level, GeneLevel::Exact, "{relevance:?}");
    }

    #[test]
    fn descriptive_biomarker_phrases_do_not_match_as_genes() {
        let patient = profile(&["lung adenocarcinoma"], &["high tumor mutational burden"]);
        let relevance = relevance(
            &patient,
            &TrialText {
                title: "High grade lung adenocarcinoma with high tumor mutational burden",
                ..TrialText::default()
            },
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.gene.level, GeneLevel::None, "{relevance:?}");
    }

    #[test]
    fn a_generic_condition_cannot_establish_a_match() {
        let relevance = relevance(
            &profile(&["cancer"], &[]),
            &trial(
                &["Advanced Malignant Neoplasm".to_owned()],
                "Advanced malignant neoplasm study",
            ),
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.disease.level, DiseaseLevel::None, "{relevance:?}");
        assert_eq!(relevance.score, 0.0);
    }

    #[test]
    fn empty_inputs_score_zero_without_panicking() {
        let relevance = relevance(
            &PatientProfile::default(),
            &TrialText::default(),
            &RelevanceConfig::default(),
        );
        assert_eq!(relevance.score, 0.0);
        assert_eq!(relevance.disease.level, DiseaseLevel::None);
    }
}
