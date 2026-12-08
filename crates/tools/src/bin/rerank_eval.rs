//! `LightGBM` text-model evaluation and reranked run generation.
//!
//! Scores feature vectors exported by `python/ranker/train.py` with the shared
//! model parser in [`browspriv_engine::rerank`] (the same code the query
//! server runs), and writes either a scores `JSONL` or a reranked TREC run.
//!
//! Leaf-sum convention: for a `LambdaMART` model the prediction is the raw
//! score, i.e. the plain sum of every tree's leaf value for the input vector.
//! The leaf values in the text dump already include the shrinkage
//! (`learning_rate`) applied during training, so no extra scaling is applied
//! here; `python/ranker/parity.py` checks this against `LightGBM`'s own
//! `predict`.

use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use browspriv_engine::rerank::Model;
use serde_json::Value;

/// One exported feature row.
struct Row {
    qid: String,
    docid: String,
    rank: usize,
    features: Vec<f64>,
}

/// Reads the features `JSONL` written by `python/ranker/train.py` (or the
/// parity export, which adds an `expected` score that is ignored here).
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
        model.check_manifest(&std::fs::read_to_string(manifest)?)?;
    }
    let rows = read_rows(&args.features)?;
    let mut scored = Vec::with_capacity(rows.len());
    for row in &rows {
        let score = model.score_f64(&row.features)?;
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
        model.tree_count(),
        scored.len(),
        if model.objective().is_empty() {
            String::new()
        } else {
            format!(", objective {}", model.objective())
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use browspriv_engine::rerank::Model;
    use serde_json::Value;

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
        assert_eq!(model.feature_names(), ["alpha", "beta", "gamma"]);
        assert_eq!(model.tree_count(), 2);
        assert_eq!(model.objective(), "lambdarank");
    }

    #[test]
    fn sums_leaf_values_with_left_for_less_or_equal() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        // f0 = 1.5 is <= 1.5 -> left leaf 1.25; f2 = 1.0 > 0 -> right leaf 3.
        let score = model.score_f64(&[1.5, 0.0, 1.0]).expect("predict");
        assert!((score - (1.25 + 3.0)).abs() < 1e-12);
        // f0 = 2.0 -> right leaf -2; f2 = 0.0 <= 0 -> left leaf -2.
        let score = model.score_f64(&[2.0, 0.0, 0.0]).expect("predict");
        assert!((score - (-2.0 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn missing_value_follows_the_default_direction() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        // decision_type 6 = NaN missing + default_left, so NaN goes left.
        let score = model.score_f64(&[0.0, 0.0, f64::NAN]).expect("predict");
        assert!((score - (1.25 - 2.0)).abs() < 1e-12);
    }

    #[test]
    fn rejects_short_feature_vectors() {
        let model = Model::parse(TINY_MODEL).expect("parse");
        assert!(model.score_f64(&[0.0, 0.0]).is_err());
    }

    #[test]
    fn rejects_multi_class_models() {
        let text = TINY_MODEL.replace("num_class=1", "num_class=2");
        assert!(Model::parse(&text).is_err());
    }

    /// Workspace root from this binary's manifest directory.
    fn workspace_root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("workspace root")
    }

    #[test]
    fn scores_the_exported_parity_pairs_within_one_micro() {
        let root = workspace_root();
        let model_path = root.join("data/models/reranker-v2.txt");
        let parity_path = root.join("target/ranker/parity.jsonl");
        if !model_path.exists() || !parity_path.exists() {
            eprintln!(
                "skipping parity: {} or {} missing (run python -m ranker.parity)",
                model_path.display(),
                parity_path.display()
            );
            return;
        }
        let model = Model::parse(&std::fs::read_to_string(&model_path).expect("model"))
            .expect("parsed model");
        let text = std::fs::read_to_string(&parity_path).expect("parity rows");
        let mut rows = 0_usize;
        let mut max_diff = 0.0_f64;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let row: Value = serde_json::from_str(line).expect("parity row");
            let features: Vec<f64> = row["features"]
                .as_array()
                .expect("features")
                .iter()
                .map(|item| item.as_f64().expect("feature"))
                .collect();
            let expected = row["expected"].as_f64().expect("expected");
            let score = model.score_f64(&features).expect("score");
            max_diff = max_diff.max((score - expected).abs());
            rows += 1;
        }
        assert!(rows > 0, "no parity rows");
        assert!(
            max_diff <= 1e-6,
            "max abs diff {max_diff:.3e} over {rows} rows"
        );
        eprintln!("parity: {rows} pairs, max abs diff {max_diff:.3e}");
    }
}
