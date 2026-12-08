//! `LightGBM` text-model parsing, scoring and reranker feature assembly.
//!
//! The learned reranker (PRD F12) is trained in Python
//! (`python/ranker/train.py`) and exported as a `Booster::model_to_string`
//! text dump. This module parses that text and scores feature vectors; it is
//! shared by the offline evaluator (`crates/tools/src/bin/rerank_eval.rs`) and
//! the query server, so training-time and serving-time scoring cannot drift
//! apart.
//!
//! Leaf-sum convention: for a `LambdaMART` model the prediction is the raw
//! score, i.e. the plain sum of every tree's leaf value for the input vector.
//! The leaf values in the text dump already include the shrinkage
//! (`learning_rate`) applied during training, so no extra scaling is applied
//! here; `python/ranker/parity.py` checks this against `LightGBM`'s own
//! `predict`.
//!
//! Splits are numerical (`feature <= threshold` goes left, else right).
//! Categorical splits are rejected at parse time because the reranker has
//! none; a missing value (NaN) follows the model's default direction
//! (`decision_type` carries the missing type in bits 0-1 and default-left in
//! bit 2).
//!
//! Feature contributions are path-dependent mean-difference values (the
//! Saabas method): while one tree is walked for an input, each split
//! attributes `mean(child subtree) - mean(parent subtree)` to the feature it
//! splits on, where a subtree's mean is the uniform average of its leaves.
//! Summed over the trees, the contributions plus the ensemble's base value
//! (the sum of the root means) reproduce the prediction exactly, so they are
//! an additive explanation of the score rather than a post-hoc
//! approximation.

use std::fmt;

/// Feature names in the fixed order of `python/ranker/features.py`.
///
/// This is the serving contract: the server computes exactly these values and
/// refuses a model trained on a different feature set.
pub const FEATURES: [&str; 11] = [
    "bm25_score",
    "term_contrib_0",
    "term_contrib_1",
    "term_contrib_2",
    "term_contrib_3",
    "term_contrib_4",
    "doc_length",
    "term_match_count",
    "query_length",
    "term_match_ratio",
    "doc_length_rank",
];

/// Number of per-query-term contributions kept in the feature vector
/// (`term_contrib_0..4`).
pub const TOP_TERMS: usize = 5;

/// Errors raised while parsing, checking or scoring a reranker model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RerankError {
    /// The model text is malformed or uses an unsupported feature.
    Model(String),
    /// A feature vector or manifest does not match the model.
    Features(String),
}

impl fmt::Display for RerankError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(message) | Self::Features(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for RerankError {}

/// `decision_type` bits, from `LightGBM`'s `Tree::ToString`: the missing type
/// occupies bits 0-1 (0 none, 1 zero, 2 NaN) and bit 2 is default-left.
const DECISION_MISSING_MASK: u8 = 0b11;
const DECISION_MISSING_NAN: u8 = 2;
const DECISION_DEFAULT_LEFT: u8 = 1 << 2;

/// One decision tree from the `LightGBM` text dump.
///
/// `split_feature`, `threshold`, `decision_type`, `left_child` and
/// `right_child` are indexed by internal node id (0..num_leaves-1);
/// `leaf_value` by leaf id. A child value `>= 0` is an internal node id and a
/// negative value `c` means leaf `-c - 1`, the `LightGBM` convention.
struct Tree {
    split_feature: Vec<usize>,
    threshold: Vec<f64>,
    decision_type: Vec<u8>,
    left_child: Vec<i32>,
    right_child: Vec<i32>,
    leaf_value: Vec<f64>,
}

impl Tree {
    /// Whether a split sends `value` to the left child.
    fn go_left(&self, node: usize, value: f64) -> bool {
        let decision = self.decision_type[node];
        if value.is_nan() && decision & DECISION_MISSING_MASK == DECISION_MISSING_NAN {
            decision & DECISION_DEFAULT_LEFT != 0
        } else {
            value <= self.threshold[node]
        }
    }

    /// Leaf value reached by `features`.
    fn predict(&self, features: &[f64]) -> Result<f64, RerankError> {
        let mut node = 0_usize;
        loop {
            let feature = self.split_feature[node];
            let value = *features.get(feature).ok_or_else(|| {
                RerankError::Features(format!("feature index {feature} out of range"))
            })?;
            let child = if self.go_left(node, value) {
                self.left_child[node]
            } else {
                self.right_child[node]
            };
            if child >= 0 {
                node = usize::try_from(child).map_err(|_| {
                    RerankError::Model(format!("internal node index {child} does not fit usize"))
                })?;
            } else {
                // LightGBM convention: child c < 0 is leaf -c - 1.
                let leaf = usize::try_from(-i64::from(child) - 1).map_err(|_| {
                    RerankError::Model(format!("leaf index for child {child} does not fit usize"))
                })?;
                return self
                    .leaf_value
                    .get(leaf)
                    .copied()
                    .ok_or_else(|| RerankError::Model(format!("leaf index {leaf} out of range")));
            }
        }
    }

    /// Mean leaf value of the subtree rooted at `child`.
    ///
    /// Internal nodes are averaged uniformly over their leaves, recursively;
    /// `memo` caches the internal-node values of one tree.
    fn child_mean(&self, child: i32, memo: &mut [Option<f64>]) -> Result<f64, RerankError> {
        if child < 0 {
            let leaf = usize::try_from(-i64::from(child) - 1).map_err(|_| {
                RerankError::Model(format!("leaf index for child {child} does not fit usize"))
            })?;
            return self
                .leaf_value
                .get(leaf)
                .copied()
                .ok_or_else(|| RerankError::Model(format!("leaf index {leaf} out of range")));
        }
        let node = usize::try_from(child).map_err(|_| {
            RerankError::Model(format!("internal node index {child} does not fit usize"))
        })?;
        if let Some(mean) = memo.get(node).copied().flatten() {
            return Ok(mean);
        }
        let left = self.child_mean(self.left_child[node], memo)?;
        let right = self.child_mean(self.right_child[node], memo)?;
        let mean = f64::midpoint(left, right);
        if let Some(slot) = memo.get_mut(node) {
            *slot = Some(mean);
        }
        Ok(mean)
    }

    /// Adds this tree's mean-difference contribution per feature.
    fn add_contributions(&self, features: &[f64], total: &mut [f64]) -> Result<(), RerankError> {
        let mut memo: Vec<Option<f64>> = vec![None; self.split_feature.len()];
        let mut node = 0_usize;
        let mut parent_value = self.child_mean(0, &mut memo)?;
        loop {
            let feature = self.split_feature[node];
            let value = *features.get(feature).ok_or_else(|| {
                RerankError::Features(format!("feature index {feature} out of range"))
            })?;
            let child = if self.go_left(node, value) {
                self.left_child[node]
            } else {
                self.right_child[node]
            };
            let child_value = self.child_mean(child, &mut memo)?;
            if let Some(slot) = total.get_mut(feature) {
                *slot += child_value - parent_value;
            }
            if child >= 0 {
                node = usize::try_from(child).map_err(|_| {
                    RerankError::Model(format!("internal node index {child} does not fit usize"))
                })?;
                parent_value = child_value;
            } else {
                return Ok(());
            }
        }
    }
}

/// A parsed `LightGBM` text model (one class, one tree per iteration).
pub struct Model {
    trees: Vec<Tree>,
    feature_names: Vec<String>,
    objective: String,
}

impl fmt::Debug for Model {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Model")
            .field("trees", &self.trees.len())
            .field("feature_names", &self.feature_names)
            .field("objective", &self.objective)
            .finish()
    }
}

impl Model {
    /// Parses `Booster::model_to_string` output.
    ///
    /// # Errors
    ///
    /// Returns [`RerankError::Model`] when the text has no trees, declares a
    /// multi-class model, or carries categorical splits.
    pub fn parse(text: &str) -> Result<Model, RerankError> {
        let mut trees: Vec<Tree> = Vec::new();
        let mut feature_names: Vec<String> = Vec::new();
        let mut objective = String::new();
        let mut num_class = 1_i64;
        let mut num_tree_per_iteration = 1_i64;

        let mut current: Option<Tree> = None;
        for line in text.lines() {
            if line.starts_with("Tree=") {
                if let Some(tree) = current.take() {
                    trees.push(tree);
                }
                current = Some(Tree {
                    split_feature: Vec::new(),
                    threshold: Vec::new(),
                    decision_type: Vec::new(),
                    left_child: Vec::new(),
                    right_child: Vec::new(),
                    leaf_value: Vec::new(),
                });
                continue;
            }
            if line.starts_with("end of trees") {
                if let Some(tree) = current.take() {
                    trees.push(tree);
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match current {
                None => match key {
                    "feature_names" => {
                        feature_names = value.split_whitespace().map(str::to_owned).collect();
                    }
                    "objective" => value.clone_into(&mut objective),
                    "num_class" => num_class = value.parse().unwrap_or(1),
                    "num_tree_per_iteration" => {
                        num_tree_per_iteration = value.parse().unwrap_or(1);
                    }
                    _ => {}
                },
                Some(ref mut tree) => match key {
                    "split_feature" => {
                        tree.split_feature = parse_numbers::<usize>(value, "split_feature")?;
                    }
                    "threshold" => tree.threshold = parse_numbers::<f64>(value, "threshold")?,
                    "decision_type" => {
                        tree.decision_type = parse_numbers::<u8>(value, "decision_type")?;
                    }
                    "left_child" => tree.left_child = parse_numbers::<i32>(value, "left_child")?,
                    "right_child" => {
                        tree.right_child = parse_numbers::<i32>(value, "right_child")?;
                    }
                    "leaf_value" => tree.leaf_value = parse_numbers::<f64>(value, "leaf_value")?,
                    "num_cat" if value.trim() != "0" => {
                        return Err(RerankError::Model(
                            "categorical splits are not supported".to_owned(),
                        ));
                    }
                    _ => {}
                },
            }
        }

        if trees.is_empty() {
            return Err(RerankError::Model("model has no trees".to_owned()));
        }
        if num_class != 1 || num_tree_per_iteration != 1 {
            return Err(RerankError::Model(format!(
                "expected a single-class model, got num_class={num_class} and \
                 num_tree_per_iteration={num_tree_per_iteration}"
            )));
        }
        Ok(Model {
            trees,
            feature_names,
            objective,
        })
    }

    /// Feature names the model expects, in order.
    #[must_use]
    pub fn feature_names(&self) -> &[String] {
        &self.feature_names
    }

    /// Objective recorded in the model text (`lambdarank` for the reranker).
    #[must_use]
    pub fn objective(&self) -> &str {
        &self.objective
    }

    /// Number of decision trees.
    #[must_use]
    pub fn tree_count(&self) -> usize {
        self.trees.len()
    }

    /// Raw `LambdaMART` score for an `f32` feature vector: the sum of every
    /// tree's leaf value, returned as `f32` (the serving precision).
    ///
    /// # Errors
    ///
    /// Returns [`RerankError::Features`] when the vector is shorter than the
    /// model's feature list.
    pub fn score(&self, features: &[f32]) -> Result<f32, RerankError> {
        let widened: Vec<f64> = features.iter().map(|&value| f64::from(value)).collect();
        let score = self.score_f64(&widened)?;
        #[allow(clippy::cast_possible_truncation)] // Serving features are f32 by contract.
        Ok(score as f32)
    }

    /// Raw `LambdaMART` score for an `f64` feature vector: the sum of every
    /// tree's leaf value (the convention parity checks against Python).
    ///
    /// # Errors
    ///
    /// Returns [`RerankError::Features`] when the vector is shorter than the
    /// model's feature list.
    pub fn score_f64(&self, features: &[f64]) -> Result<f64, RerankError> {
        if features.len() < self.feature_names.len() {
            return Err(RerankError::Features(format!(
                "feature vector has {} values, the model expects {}",
                features.len(),
                self.feature_names.len()
            )));
        }
        let mut score = 0.0;
        for tree in &self.trees {
            score += tree.predict(features)?;
        }
        Ok(score)
    }

    /// Mean-difference contribution of every feature to the score of
    /// `features` (see the module docs), in feature order.
    ///
    /// # Errors
    ///
    /// Returns [`RerankError::Features`] when the vector is shorter than the
    /// model's feature list.
    pub fn contributions(&self, features: &[f32]) -> Result<Vec<f32>, RerankError> {
        if features.len() < self.feature_names.len() {
            return Err(RerankError::Features(format!(
                "feature vector has {} values, the model expects {}",
                features.len(),
                self.feature_names.len()
            )));
        }
        let widened: Vec<f64> = features.iter().map(|&value| f64::from(value)).collect();
        let mut total = vec![0.0_f64; self.feature_names.len()];
        for tree in &self.trees {
            tree.add_contributions(&widened, &mut total)?;
        }
        Ok(total
            .into_iter()
            .map(|contribution| {
                #[allow(clippy::cast_possible_truncation)] // Explained at f32 precision.
                {
                    contribution as f32
                }
            })
            .collect())
    }

    /// Checks the `features` array of a manifest JSON text against the model.
    ///
    /// The manifest is the one written next to the exported model
    /// (`reranker-v2.manifest.json`); only its flat string array is read, so a
    /// minimal scanner is used instead of a JSON dependency.
    ///
    /// # Errors
    ///
    /// Returns [`RerankError::Features`] when the manifest has no readable
    /// `features` array or it differs from the model's feature names.
    pub fn check_manifest(&self, manifest: &str) -> Result<(), RerankError> {
        let features = json_string_array(manifest, "features")
            .ok_or_else(|| RerankError::Features("manifest without a features array".to_owned()))?;
        if features != self.feature_names {
            return Err(RerankError::Features(format!(
                "manifest features {features:?} do not match model features {:?}",
                self.feature_names
            )));
        }
        Ok(())
    }
}

/// Parses a whitespace-separated list from one model line.
fn parse_numbers<T: std::str::FromStr>(value: &str, field: &str) -> Result<Vec<T>, RerankError> {
    value
        .split_whitespace()
        .map(|part| {
            part.parse::<T>()
                .map_err(|_| RerankError::Model(format!("invalid {field} value: {part}")))
        })
        .collect()
}

/// Reads the flat string array stored under `key` in a JSON text.
///
/// Handles the subset a machine-written manifest uses: a key, a colon and an
/// array of double-quoted strings with `\"` and `\\` escapes. Anything else
/// returns `None` instead of guessing.
fn json_string_array(text: &str, key: &str) -> Option<Vec<String>> {
    let needle = format!("\"{key}\"");
    let after_key = text.find(&needle)? + needle.len();
    let rest = &text[after_key..];
    let open = rest.find('[')?;
    let mut chars = rest[open + 1..].chars().peekable();
    let mut values = Vec::new();
    loop {
        while chars
            .peek()
            .is_some_and(|character| character.is_whitespace() || *character == ',')
        {
            let _ = chars.next();
        }
        match chars.peek() {
            Some(']') => return Some(values),
            Some('"') => {
                let _ = chars.next();
                let mut value = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some('"') => value.push('"'),
                            Some('\\') => value.push('\\'),
                            Some(other) => value.push(other),
                            None => return None,
                        },
                        Some(other) => value.push(other),
                        None => return None,
                    }
                }
                values.push(value);
            }
            _ => return None,
        }
    }
}

/// Whether `names` is exactly the [`FEATURES`] contract, in order.
#[must_use]
pub fn is_features_contract(names: &[String]) -> bool {
    names.len() == FEATURES.len()
        && names
            .iter()
            .zip(FEATURES)
            .all(|(name, expected)| name == expected)
}

/// Inputs of one candidate's feature vector.
///
/// The caller supplies what the serving path already knows: the BM25 score,
/// the summed contribution per distinct matched term (from the ranking
/// explanation), the analyzed query tokens and the document length.
pub struct FeatureInput<'a> {
    /// The candidate's BM25F score.
    pub bm25_score: f32,
    /// Summed BM25F contribution per distinct matched term, in any order.
    pub term_contributions: &'a [(String, f32)],
    /// Analyzed query tokens in order, repeats kept.
    pub query_terms: &'a [String],
    /// Document length in analyzed tokens.
    pub doc_length: u32,
    /// Percentile of this document's length among the query's candidates,
    /// from [`doc_length_ranks`].
    pub doc_length_rank: f32,
}

/// Builds the feature vector in [`FEATURES`] order, exactly as
/// `python/ranker/features.py` defines it.
///
/// `term_contrib_0..4` are the five largest per-query-term contributions,
/// descending, ties broken by term ascending and padded with `0`;
/// `term_match_count` counts matching query-term occurrences (repeats
/// included, as the Python loop does), `query_length` counts analyzed query
/// tokens (repeats included) and `term_match_ratio` is their quotient (`0` for
/// an empty query).
#[must_use]
pub fn feature_vector(input: &FeatureInput<'_>) -> [f32; FEATURES.len()] {
    let mut contribution_of: std::collections::BTreeMap<&str, f32> =
        std::collections::BTreeMap::new();
    for (term, contribution) in input.term_contributions {
        *contribution_of.entry(term.as_str()).or_insert(0.0) += *contribution;
    }

    let mut per_term: std::collections::BTreeMap<&str, f32> = std::collections::BTreeMap::new();
    let mut match_count = 0_usize;
    for term in input.query_terms {
        let Some(&contribution) = contribution_of.get(term.as_str()) else {
            continue;
        };
        match_count += 1;
        *per_term.entry(term.as_str()).or_insert(0.0) += contribution;
    }
    let mut ranked: Vec<(&str, f32)> = per_term.into_iter().collect();
    ranked.sort_by(|left, right| right.1.total_cmp(&left.1).then_with(|| left.0.cmp(right.0)));

    let mut features = [0.0_f32; FEATURES.len()];
    features[0] = input.bm25_score;
    for (slot, (_, value)) in ranked.iter().take(TOP_TERMS).enumerate() {
        features[1 + slot] = *value;
    }
    #[allow(clippy::cast_precision_loss)] // Token and term counts stay far below 2^24.
    let doc_length = input.doc_length as f32;
    features[6] = doc_length;
    #[allow(clippy::cast_precision_loss)] // Token and term counts stay far below 2^24.
    let matches = match_count as f32;
    features[7] = matches;
    #[allow(clippy::cast_precision_loss)] // Token and term counts stay far below 2^24.
    let query_length = input.query_terms.len() as f32;
    features[8] = query_length;
    features[9] = if input.query_terms.is_empty() {
        0.0
    } else {
        matches / query_length
    };
    features[10] = input.doc_length_rank;
    features
}

/// Percentile of each candidate's length among the candidates: `0` for the
/// shortest, `1` for the longest, `(# strictly shorter) / (candidates - 1)`.
///
/// Ties share the value of the strictly-shorter count and a single candidate
/// is `0`, matching `doc_length_ranks` in `python/ranker/features.py`.
#[must_use]
pub fn doc_length_ranks(lengths: &[u32]) -> Vec<f32> {
    let mut sorted = lengths.to_vec();
    sorted.sort_unstable();
    let denominator = lengths.len().saturating_sub(1);
    lengths
        .iter()
        .map(|&length| {
            if denominator == 0 {
                return 0.0;
            }
            let shorter = sorted.partition_point(|&candidate| candidate < length);
            #[allow(clippy::cast_precision_loss)] // Candidate counts stay small.
            {
                shorter as f32 / denominator as f32
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        FEATURES, FeatureInput, Model, RerankError, doc_length_ranks, feature_vector,
        is_features_contract,
    };

    /// Two trees over three features: the first splits `f0 <= 1.5`, the
    /// second splits `f2 <= 0.0` with a missing-value default to the right.
    const TINY_MODEL: &str = "\
tree
version=v4
num_class=1
num_tree_per_iteration=1
max_feature_idx=2
objective=lambdarank
feature_names=alpha beta gamma
Tree=0
num_leaves=2
split_feature=0
threshold=1.5
decision_type=2
left_child=-1
right_child=-2
leaf_value=1.25 -2.0
leaf_weight=1
leaf_count=1
Tree=1
num_leaves=2
split_feature=2
threshold=0.0
decision_type=6
left_child=-1
right_child=-2
leaf_value=-2.0 3.0
leaf_weight=1
leaf_count=1
end of trees

feature_importances:
alpha=1

parameters:
[boosting: gbdt]

end of model
";

    fn parse() -> Model {
        Model::parse(TINY_MODEL).expect("parse")
    }

    /// Query tokens of the assembly tests, with one repeated term.
    fn query_terms() -> Vec<String> {
        ["breast", "cancer", "cancer"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn parses_trees_and_feature_names() {
        let model = parse();
        assert_eq!(model.feature_names(), ["alpha", "beta", "gamma"]);
        assert_eq!(model.tree_count(), 2);
        assert_eq!(model.objective(), "lambdarank");
    }

    #[test]
    fn sums_leaf_values_with_left_for_less_or_equal() {
        let model = parse();
        // f0 = 1.5 is <= 1.5 -> left leaf 1.25; f2 = 1.0 > 0 -> right leaf 3.
        let score = model.score_f64(&[1.5, 0.0, 1.0]).expect("predict");
        assert!((score - (1.25 + 3.0)).abs() < 1e-12);
        // f0 = 2.0 -> right leaf -2; f2 = 0.0 <= 0 -> left leaf -2.
        let score = model.score_f64(&[2.0, 0.0, 0.0]).expect("predict");
        assert!((score - (-2.0 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn f32_scores_are_the_widened_f64_scores() {
        let model = parse();
        let f32_score = model.score(&[1.5, 0.0, 1.0]).expect("score");
        assert!((f32_score - 4.25).abs() < 1e-6);
    }

    #[test]
    fn missing_value_follows_the_default_direction() {
        let model = parse();
        // decision_type 6 = NaN missing + default_left, so NaN goes left.
        let score = model.score_f64(&[0.0, 0.0, f64::NAN]).expect("predict");
        assert!((score - (1.25 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn rejects_short_feature_vectors() {
        let model = parse();
        assert!(matches!(
            model.score(&[0.0, 0.0]),
            Err(RerankError::Features(_))
        ));
        assert!(model.score_f64(&[0.0, 0.0]).is_err());
        assert!(model.contributions(&[0.0, 0.0]).is_err());
    }

    #[test]
    fn rejects_multi_class_models() {
        let text = TINY_MODEL.replace("num_class=1", "num_class=2");
        assert!(Model::parse(&text).is_err());
    }

    #[test]
    fn contributions_add_up_to_the_score_minus_the_base() {
        let model = parse();
        for features in [[1.5_f32, 0.0, 1.0], [2.0, 0.0, 0.0], [0.0, 0.0, f32::NAN]] {
            let score = model.score(&features).expect("score");
            let contributions = model.contributions(&features).expect("contributions");
            // Base value: root mean of tree 0 ((1.25 - 2.0) / 2) plus root mean
            // of tree 1 ((-2.0 + 3.0) / 2).
            let base = f64::midpoint(1.25, -2.0) + f64::midpoint(-2.0, 3.0);
            let total: f32 = contributions.iter().sum();
            assert!(
                (f64::from(score) - (f64::from(total) + base)).abs() < 1e-6,
                "{features:?}: score {score} vs base {base} + contributions {total}"
            );
        }
    }

    #[test]
    fn contributions_follow_the_split_path() {
        let model = parse();
        // f0 = 2.0 goes right: -2.0 - (1.25 - 2.0)/2 = -1.625. f2 = 1.0 goes
        // right: 3.0 - (-2.0 + 3.0)/2 = 2.5.
        let contributions = model
            .contributions(&[2.0, 0.0, 1.0])
            .expect("contributions");
        assert!(
            (contributions[0] - (-1.625)).abs() < 1e-6,
            "{contributions:?}"
        );
        assert!((contributions[2] - 2.5).abs() < 1e-6, "{contributions:?}");
    }

    #[test]
    fn manifest_features_must_match_the_model() {
        let model = parse();
        model
            .check_manifest(r#"{"features": ["alpha", "beta", "gamma"], "rounds": 2}"#)
            .expect("matching manifest");
        let error = model
            .check_manifest(r#"{"features": ["alpha", "gamma"]}"#)
            .expect_err("mismatch");
        assert!(error.to_string().contains("do not match"), "{error}");
        assert!(model.check_manifest(r#"{"rounds": 2}"#).is_err());
    }

    #[test]
    fn features_contract_is_the_python_order() {
        let names: Vec<String> = FEATURES.iter().map(|name| (*name).to_owned()).collect();
        assert!(is_features_contract(&names));
        assert!(!is_features_contract(&names[..10]));
        let mut swapped = names;
        swapped.swap(0, 1);
        assert!(!is_features_contract(&swapped));
    }

    #[test]
    fn feature_vector_matches_the_python_definition() {
        // Same inputs as the documented example: contributions breast=1.0,
        // cancer=0.5 (query repeats cancer twice, so its entry doubles),
        // doc_length 12, bm25_score 3.5, rank 0.5.
        let contributions = [("breast".to_owned(), 1.0_f32), ("cancer".to_owned(), 0.5)];
        let input = FeatureInput {
            bm25_score: 3.5,
            term_contributions: &contributions,
            query_terms: &query_terms(),
            doc_length: 12,
            doc_length_rank: 0.5,
        };
        let features = feature_vector(&input);
        // term_contrib_*: breast 1.0 then cancer 0.5 + 0.5 = 1.0 (tie broken
        // by term ascending), padded with 0.
        assert_eq!(
            features,
            [3.5, 1.0, 1.0, 0.0, 0.0, 0.0, 12.0, 3.0, 3.0, 1.0, 0.5]
        );
    }

    #[test]
    fn feature_vector_pads_and_handles_an_empty_query() {
        let contributions: Vec<(String, f32)> = Vec::new();
        let input = FeatureInput {
            bm25_score: 1.0,
            term_contributions: &contributions,
            query_terms: &[],
            doc_length: 0,
            doc_length_rank: 0.0,
        };
        assert_eq!(
            feature_vector(&input),
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn doc_length_ranks_are_percentiles_with_ties_shared() {
        assert_eq!(doc_length_ranks(&[]), Vec::<f32>::new());
        assert_eq!(doc_length_ranks(&[7]), vec![0.0]);
        let ranks = doc_length_ranks(&[20, 5, 10, 10]);
        assert_eq!(ranks[0], 1.0);
        assert_eq!(ranks[1], 0.0);
        assert!((ranks[2] - 1.0 / 3.0).abs() < 1e-6);
        assert!((ranks[3] - 1.0 / 3.0).abs() < 1e-6);
    }
}
