//! `LightGBM` text-model evaluation and reranked run generation.
//!
//! Parses the text model written by `Booster::model_to_string` (the
//! `data/models/reranker-v1.txt` artifact of the CP19 reranker), scores
//! feature vectors exported by `python/ranker/train.py`, and writes either a
//! scores `JSONL` or a reranked TREC run.
//!
//! Leaf-sum convention: for a `LambdaMART` model the prediction is the raw
//! score, i.e. the plain sum of every tree's leaf value for the input
//! vector. The leaf values in the text dump already include the shrinkage
//! (`learning_rate`) applied during training, so no extra scaling is applied
//! here; `python/ranker/parity.py` checks this against `LightGBM`'s own
//! `predict`.
//!
//! Splits are numerical (`feature <= threshold` goes left, else right).
//! Categorical splits are rejected at parse time because the reranker has
//! none; a missing value (NaN) follows the model's default direction
//! (`decision_type` carries the missing type in bits 0-1 and default-left in
//! bit 2).

use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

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

/// `decision_type` bits, from `LightGBM`'s `Tree::ToString`: the missing type
/// occupies bits 0-1 (0 none, 1 zero, 2 NaN) and bit 2 is default-left.
const DECISION_MISSING_MASK: u8 = 0b11;
const DECISION_MISSING_NAN: u8 = 2;
const DECISION_DEFAULT_LEFT: u8 = 1 << 2;

impl Tree {
    /// Predicts one leaf value for a feature vector.
    fn predict(&self, features: &[f64]) -> Result<f64, String> {
        let mut node = 0_usize;
        loop {
            let feature = self.split_feature[node];
            let value = *features
                .get(feature)
                .ok_or_else(|| format!("feature index {feature} out of range"))?;
            let decision = self.decision_type[node];
            let default_left = decision & DECISION_DEFAULT_LEFT != 0;
            let go_left =
                if value.is_nan() && decision & DECISION_MISSING_MASK == DECISION_MISSING_NAN {
                    default_left
                } else {
                    value <= self.threshold[node]
                };
            let child = if go_left {
                self.left_child[node]
            } else {
                self.right_child[node]
            };
            if child >= 0 {
                node = usize::try_from(child)
                    .map_err(|_| format!("internal node index {child} does not fit usize"))?;
            } else {
                // LightGBM convention: child c < 0 is leaf -c - 1.
                let leaf = usize::try_from(-i64::from(child) - 1)
                    .map_err(|_| format!("leaf index for child {child} does not fit usize"))?;
                return self
                    .leaf_value
                    .get(leaf)
                    .copied()
                    .ok_or_else(|| format!("leaf index {leaf} out of range"));
            }
        }
    }
}

/// A parsed `LightGBM` text model (one class, one tree per iteration).
struct Model {
    trees: Vec<Tree>,
    feature_names: Vec<String>,
    objective: String,
}

impl Model {
    /// Parses `Booster::model_to_string` output.
    fn parse(text: &str) -> Result<Model, String> {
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
                        return Err("categorical splits are not supported".to_owned());
                    }
                    _ => {}
                },
            }
        }

        if trees.is_empty() {
            return Err("model has no trees".to_owned());
        }
        if num_class != 1 || num_tree_per_iteration != 1 {
            return Err(format!(
                "expected a single-class model, got num_class={num_class} and \
                 num_tree_per_iteration={num_tree_per_iteration}"
            ));
        }
        Ok(Model {
            trees,
            feature_names,
            objective,
        })
    }

    /// Raw `LambdaMART` score: the sum of every tree's leaf value.
    fn predict(&self, features: &[f64]) -> Result<f64, String> {
        if features.len() < self.feature_names.len() {
            return Err(format!(
                "feature vector has {} values, the model expects {}",
                features.len(),
                self.feature_names.len()
            ));
        }
        let mut score = 0.0;
        for tree in &self.trees {
            score += tree.predict(features)?;
        }
        Ok(score)
    }
}

/// Parses a whitespace-separated list from one model line.
fn parse_numbers<T: std::str::FromStr>(value: &str, field: &str) -> Result<Vec<T>, String> {
    value
        .split_whitespace()
        .map(|part| {
            part.parse::<T>()
                .map_err(|_| format!("invalid {field} value: {part}"))
        })
        .collect()
}

/// One exported feature row.
struct Row {
    qid: String,
    docid: String,
    rank: usize,
    features: Vec<f64>,
}

/// Reads the features `JSONL` written by `python/ranker/train.py`.
fn read_rows(path: &Path) -> Result<Vec<Row>, Box<dyn Error>> {
    let reader = BufReader::new(File::open(path)?);
    let mut rows = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(&line)
            .map_err(|error| format!("{}:{}: {error}", path.display(), index + 1))?;
        let qid = value["qid"]
            .as_str()
            .ok_or("row without a string qid")?
            .to_owned();
        let docid = value["docid"]
            .as_str()
            .ok_or("row without a string docid")?
            .to_owned();
        #[allow(clippy::cast_possible_truncation)] // BM25 ranks are far below u32.
        let rank = value["rank"].as_u64().unwrap_or(0) as usize;
        let features = value["features"]
            .as_array()
            .ok_or("row without a features array")?
            .iter()
            .map(|item| item.as_f64().ok_or("feature is not a number"))
            .collect::<Result<Vec<f64>, _>>()?;
        rows.push(Row {
            qid,
            docid,
            rank,
            features,
        });
    }
    Ok(rows)
}

/// Scores every row and writes `{"qid","docid","rank","score"}` `JSONL`.
fn write_scores(
    path: &Path,
    scored: &[(String, String, usize, f64)],
) -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(File::create(path)?);
    for (qid, docid, rank, score) in scored {
        writeln!(
            out,
            "{}",
            serde_json::json!({"qid": qid, "docid": docid, "rank": rank, "score": score})
        )?;
    }
    out.flush()?;
    Ok(())
}

/// Writes a TREC run ordered by score descending, ties by original rank.
fn write_run(path: &Path, scored: &[(String, String, usize, f64)]) -> Result<(), Box<dyn Error>> {
    let mut groups: BTreeMap<&str, Vec<(&str, usize, f64)>> = BTreeMap::new();
    for (qid, docid, rank, score) in scored {
        groups
            .entry(qid.as_str())
            .or_default()
            .push((docid.as_str(), *rank, *score));
    }
    let mut out = BufWriter::new(File::create(path)?);
    for (qid, mut hits) in groups {
        hits.sort_by(|left, right| {
            right
                .2
                .total_cmp(&left.2)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.0.cmp(right.0))
        });
        for (position, (docid, _, score)) in hits.iter().enumerate() {
            writeln!(out, "{qid} Q0 {docid} {} {score:.6} reranker", position + 1)?;
        }
    }
    out.flush()?;
    Ok(())
}

/// Verifies the model's feature order against a features manifest.
fn check_manifest(path: &Path, model: &Model) -> Result<(), Box<dyn Error>> {
    let manifest: Value = serde_json::from_reader(BufReader::new(File::open(path)?))?;
    let features = manifest["features"]
        .as_array()
        .ok_or("manifest without a features array")?
        .iter()
        .map(|item| item.as_str().unwrap_or_default().to_owned())
        .collect::<Vec<String>>();
    if features != model.feature_names {
        return Err(format!(
            "manifest features {:?} do not match model features {:?}",
            features, model.feature_names
        )
        .into());
    }
    Ok(())
}

/// Parsed command-line arguments.
struct Args {
    model: PathBuf,
    features: PathBuf,
    scores_out: Option<PathBuf>,
    run_out: Option<PathBuf>,
    manifest: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut model = None;
    let mut features = None;
    let mut scores_out = None;
    let mut run_out = None;
    let mut manifest = None;
    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--model" => model = Some(PathBuf::from(value)),
            "--features" => features = Some(PathBuf::from(value)),
            "--scores-out" => scores_out = Some(PathBuf::from(value)),
            "--run-out" => run_out = Some(PathBuf::from(value)),
            "--manifest" => manifest = Some(PathBuf::from(value)),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    let args = Args {
        model: model.ok_or("missing --model")?,
        features: features.ok_or("missing --features")?,
        scores_out,
        run_out,
        manifest,
    };
    if args.scores_out.is_none() && args.run_out.is_none() {
        return Err("nothing to write: pass --scores-out and/or --run-out".to_owned());
    }
    Ok(args)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!(
            "{message}\nusage: rerank_eval --model FILE --features FILE \
             [--manifest FILE] [--scores-out FILE] [--run-out FILE]"
        )
    })?;

    let text = std::fs::read_to_string(&args.model)?;
    let model = Model::parse(&text)?;
    if let Some(manifest) = &args.manifest {
        check_manifest(manifest, &model)?;
    }
    let rows = read_rows(&args.features)?;
    let mut scored = Vec::with_capacity(rows.len());
    for row in &rows {
        let score = model.predict(&row.features)?;
        scored.push((row.qid.clone(), row.docid.clone(), row.rank, score));
    }
    if let Some(path) = &args.scores_out {
        write_scores(path, &scored)?;
    }
    if let Some(path) = &args.run_out {
        write_run(path, &scored)?;
    }
    eprintln!(
        "{}: {} trees, {} rows scored{}",
        args.model.display(),
        model.trees.len(),
        scored.len(),
        if model.objective.is_empty() {
            String::new()
        } else {
            format!(", objective {}", model.objective)
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Model;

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

    #[test]
    fn parses_trees_and_feature_names() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        assert_eq!(model.feature_names, ["alpha", "beta", "gamma"]);
        assert_eq!(model.trees.len(), 2);
        assert_eq!(model.objective, "lambdarank");
    }

    #[test]
    fn sums_leaf_values_with_left_for_less_or_equal() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        // f0 = 1.5 is <= 1.5 -> left leaf 1.25; f2 = 1.0 > 0 -> right leaf 3.
        let score = model.predict(&[1.5, 0.0, 1.0]).expect("predict");
        assert!((score - (1.25 + 3.0)).abs() < 1e-12);
        // f0 = 2.0 -> right leaf -2; f2 = 0.0 <= 0 -> left leaf -2.
        let score = model.predict(&[2.0, 0.0, 0.0]).expect("predict");
        assert!((score - (-2.0 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn missing_value_follows_the_default_direction() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        // decision_type 6 = NaN missing + default_left, so NaN goes left.
        let score = model.predict(&[0.0, 0.0, f64::NAN]).expect("predict");
        assert!((score - (1.25 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn rejects_short_feature_vectors() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        assert!(model.predict(&[0.0, 0.0]).is_err());
    }

    #[test]
    fn rejects_multi_class_models() {
        let text = TINY_MODEL.replace("num_class=1", "num_class=2");
        assert!(Model::parse(&text).is_err());
    }
}
