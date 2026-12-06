# ADR 013: Reranker features and Rust evaluation

- Status: Accepted (2026-12-06, measured on the BEIR test split)
- Related: PRD v1.1 section 7.5 (stage 3) and section 12, ADR 003,
  `docs/benchmarks/ours-vs-lucene.md`, `docs/logs/CP19.md`

## Context

PRD 7.5 stage 3 is a learned reranker (LightGBM LambdaMART) over the top 100
BM25 candidates, with the model exported as text and evaluated by our own Rust
serving code, verified against Python. This ADR records the v1 feature set,
the label policy, how the cross-validation is done, the measured numbers, and
the serving-parity result.

Inputs: BEIR nfcorpus and scifact under `data/judged/beir/`, our Porter-analyzed
BM25 top-100 run (`beir_eval --analysis porter --k1 0.9 --b 0.4 --hits 100`,
the project default from ADR 003), and the BEIR test qrels.

## Decision

### Features

One deterministic order, defined once in `FEATURES` in
`python/ranker/features.py` and copied into the model manifest that the Rust
binary checks:

| # | feature | definition |
| --- | --- | --- |
| 0 | `bm25_score` | the engine's BM25 score for the pair, read from the run file |
| 1-5 | `term_contrib_0..4` | the five largest per-query-term BM25 contributions, descending, padded with 0; ties break by term ascending |
| 6 | `doc_length` | document length in analyzed tokens |
| 7 | `term_match_count` | number of distinct query terms occurring in the document |
| 8 | `query_length` | number of analyzed query tokens, repeats counted |

A per-term contribution is the engine's BM25 term score
(`idf * tf * (k1 + 1) / (tf + k1 * len_norm)`) summed over repeated query-term
occurrences. **Phrase match count is not a feature**: `InMemoryIndex` stores
`(doc_id, tf)` postings without positions (`crates/engine/src/index.rs`), so
the engine cannot answer phrase queries on this path. Per-field BM25,
concept overlap, MeSH, status/phase/recency and eligibility features from PRD
7.5 need the trial fields and a patient profile, and are deferred to the
clinical-trial collections.

The Python side ports the engine tokenizer, Porter stemmer and BM25 formula so
features can be computed without a Rust round trip. Two details make the port
exact: `beir_eval` stems documents, joins the terms with spaces and lets
`InMemoryIndex::add_document` tokenize again, which drops a trailing `-`, `.`
or `/` left by stemming (`dhea-s` -> `dhea-` -> `dhea`); and query terms are
*not* re-tokenized, so the same quirk is asymmetric between query and
document. `ranker.features` reports the difference between its BM25 sum and
the engine's run score for every pair: max abs diff 5.1e-6 over 223,296
nfcorpus pairs and 1.15e-5 over 110,900 scifact pairs (f32 run scores printed
with 6 decimals vs f64 accumulation), 0 pairs over the 1e-3 relative
tolerance.

### Label policy

BEIR qrels are used as-is, capped at grade 2:

- **label = min(qrels grade, 2)**. nfcorpus keeps its graded 1/2 judgments,
  scifact's binary judgments become 0/1. An unjudged candidate is 0.
- LightGBM's default `label_gain` (2^label - 1) maps the labels to gains.
- This is the BEIR mapping. TREC Clinical Trials' eligible/excluded/not
  relevant scale is a different scale; when those collections are added, the
  mapping must be defined separately before mixing, and transfer results
  reported separately from in-domain ones (PRD 7.5).

### Training and cross-validation

- Candidates: BM25 top-100. Labels: qrels. Rows are grouped by query.
- **Topic-level 5-fold CV** (`seed=42`): every judged query of both
  collections is assigned to exactly one fold, so no query's candidates are
  ever split between train and test. A query with no BM25 hits is evaluated
  as 0 (the official convention), which is why the BM25 fold means reproduce
  the published 0.3091 / 0.6701.
- Groups with no positive label are excluded from training (LambdaMART has no
  gradient there) but still evaluated.
- LambdaMART: `objective=lambdarank`, `metric=ndcg`, `ndcg_eval_at=[10]`,
  `num_leaves=15`, `learning_rate=0.05`, `min_data_in_leaf=50`,
  `feature_fraction=0.9`, `bagging_fraction=0.9`, `lambdarank_truncation_level=30`,
  up to 500 rounds, early stopping (50) on the held-out fold.
- **Caveat:** early stopping observes the held-out fold (as the CP19 brief
  specifies), so each fold's nDCG@10 is mildly optimistic. The final model
  uses `round(mean(best_iteration + 1)) = 89` trees, trained on all topics.

## Measured results

nDCG@10, 5 folds. "mean ± std" is across fold means (unweighted); "pooled" is
over all judged queries, which matches the eval CLI exactly.

| Collection | Queries | BM25 mean ± std | Reranker mean ± std | Paired delta | Reranker pooled | BM25 pooled |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | 323 | 0.3118 ± 0.0616 | 0.3150 ± 0.0664 | +0.0032 ± 0.0053 | 0.3121 | 0.3091 |
| scifact | 300 | 0.6710 ± 0.0666 | 0.6876 ± 0.0580 | +0.0166 ± 0.0143 | 0.6872 | 0.6701 |

The nfcorpus gain is small: the paired delta is positive on average but its
standard deviation exceeds it, so on nfcorpus the reranker is not
distinguishable from BM25 at this data size. scifact improves by about a third
of a fold standard deviation, consistent across folds.

Final model, reranked run scored with the eval CLI (in-sample: trained on
these queries, so optimistic - the CV rows above are the honest estimate):

| Collection | System | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | BM25 | 0.3091 | 0.5098 | 0.2338 |
| nfcorpus | reranker (in-sample) | 0.3375 | 0.5799 | 0.2338 |
| scifact | BM25 | 0.6701 | 0.6349 | 0.8969 |
| scifact | reranker (in-sample) | 0.7821 | 0.7651 | 0.8969 |

Recall@100 is unchanged by construction: reranking only reorders the same
top-100 candidates.

## Rust serving and parity

`crates/tools/src/bin/rerank_eval.rs` parses the text model
(`Booster::model_to_string`) and scores exported feature vectors:

- Lists in the dump are whitespace-separated; each `Tree=` block has
  `split_feature`, `threshold`, `decision_type`, `left_child`, `right_child`
  and `leaf_value`.
- **Leaf-sum convention**: the prediction is the plain sum of every tree's
  leaf value. The leaf values in the dump already include the shrinkage, so no
  extra learning-rate scaling is applied. For LambdaMART this raw score is the
  ranking score (no sigmoid).
- `feature <= threshold` goes left, otherwise right. A child `>= 0` is an
  internal node and `-c - 1` is leaf `c`. `decision_type` carries the missing
  type in bits 0-1 and default-left in bit 2; NaN follows the default
  direction. Categorical splits (`num_cat > 0`) are rejected - the reranker
  has none.
- Reranked TREC runs order by score descending, then original BM25 rank, then
  doc id; the feature manifest is checked against the model's
  `feature_names` before scoring.

Parity (`python -m ranker.parity`, 200 evenly spaced pairs from both
collections): the independent Python tree walker agrees with LightGBM's
compiled `predict` to **1.78e-15**, and the Rust binary agrees with the Python
scores to **1.78e-15**, far inside the required 1e-6. `rerank_eval` also has
unit tests for the split convention, leaf indexing, the NaN default direction,
short feature vectors and multi-class rejection.

## Consequences

- v1 is a document-search reranker with BM25-derived features only. It does
  not yet use the trial-specific fields the PRD lists; those arrive with the
  clinical-trial collections.
- It never hurts the candidate set (recall is fixed), but the nfcorpus gain is
  within noise, so the reranker is not yet a quality claim on nfcorpus.
- The 1e-6 parity gate is now a repeatable check: `python -m ranker.parity`
  and `python/tests/test_ranker.py`.
- Artifacts: `data/models/reranker-v1.txt` (158,502 bytes, 89 trees) and
  `data/models/reranker-v1.manifest.json` (features, label policy, params, CV
  numbers).

## v2 (2026-12-06): query-relative features, sweep and transfer

v2 keeps everything above and adds two cheap features, a hyperparameter
sweep and a cross-collection transfer measurement. Full tables and commands
are in [CP19-v2](../logs/CP19-v2.md); this section records the decisions and
the numbers that change the v1 conclusions.

### Features 9-10

Appended after the v1 nine (the v1 order is unchanged, so `FEATURES[:9]` is
exactly the v1 set):

| # | feature | definition |
| --- | --- | --- |
| 9 | `term_match_ratio` | `term_match_count / query_length` (0 for an empty query) |
| 10 | `doc_length_rank` | percentile of the document's length among the query's BM25 candidates, in [0, 1] |

`doc_length_rank` is the only query-relative feature: it is computed per
candidate list at feature-export time. The Rust evaluator is unchanged - it
consumes exported vectors and checks `feature_names` against the manifest.

### Measured

- Ablation (9 vs 11 features, same protocol): 0.4927 ± 0.0508 ->
  0.4996 ± 0.0444 overall (+0.0069 ± 0.0139 paired, 3/5 folds, t = 1.11).
  scifact +0.0174, nfcorpus -0.0032. Kept for the overall mean and the lower
  spread, not because the gain is proven.
- Sweep (`num_leaves {7,15,31}`, `min_data_in_leaf {5,20}`,
  `learning_rate {0.05,0.1}`, 200 rounds, early stopping): no grid point
  beats the default; the best grid point is 0.4983 vs default 0.4996
  (-0.0013 ± 0.0089, t = -0.34). The chosen config stays v1's default.
- Transfer (train on one collection, evaluate the other): nfcorpus -> scifact
  0.5723 vs BM25 0.6701; scifact -> nfcorpus 0.2901 vs BM25 0.3091. Neither
  direction transfers - the features are scale-dependent across collections
  and the reranker needs in-domain data.
- Final v2 model (96 trees): nfcorpus +0.0000 ± 0.0104 (no measurable gain),
  scifact +0.0339 ± 0.0266 (paired t = 2.85 across folds).
- Parity: Python vs LightGBM 2.665e-15, Python vs Rust 2.665e-15 over 200
  pairs.

### Consequences

- scifact is the one collection with a consistent reranker gain (+0.034);
  nfcorpus is not (delta 0.0000). Do not claim quality on nfcorpus.
- Cross-collection transfer is negative in both directions, so the model
  must be trained per collection (or with collection-normalized features)
  before it is reused.
- Hyperparameter tuning is not the lever at this data size; features and
  in-domain training data are.
- Artifacts: `data/models/reranker-v2.txt` (171,262 bytes, 96 trees) and
  `data/models/reranker-v2.manifest.json`. v1's artifacts are untouched.
