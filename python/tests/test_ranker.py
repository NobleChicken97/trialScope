"""Tests for the CP19 learned reranker: features, labels, CV splits, parity."""

from __future__ import annotations

import json
import math
import subprocess
from pathlib import Path

import pytest

from ranker import features as F
from ranker import parity, train

REPO = Path(__file__).resolve().parents[2]
MODEL = REPO / "data" / "models" / "reranker-v2.txt"
MANIFEST = REPO / "data" / "models" / "reranker-v2.manifest.json"
RUST_BINARY = REPO / "target" / "release" / "rerank_eval"


# ---------------------------------------------------------------------------
# Feature contract
# ---------------------------------------------------------------------------


def test_features_are_deterministic_and_fixed_length():
    corpus = {"d1": "Breast cancer cells feed on cholesterol. HER2-positive study."}
    queries = {"q1": "breast cancer cholesterol"}
    run = {"q1": [("d1", 2.5)]}
    first, first_stats = F.extract(corpus, queries, run)
    second, second_stats = F.extract(corpus, queries, run)
    assert first == second
    assert first_stats.max_abs_diff == second_stats.max_abs_diff
    assert len(first[0]["features"]) == len(F.FEATURES)
    assert F.FEATURES[0] == "bm25_score"
    assert F.FEATURES[-1] == "doc_length_rank"
    assert F.FEATURES[9] == "term_match_ratio"


def test_top_term_contributions_are_sorted_padded_and_sum_checked():
    corpus = {"d1": "alpha beta gamma delta epsilon zeta"}
    queries = {"q1": "alpha beta gamma delta epsilon zeta"}
    index = F.Bm25Index.build(corpus.items())
    terms = F.analyze(queries["q1"])
    score = sum(index.term_contributions(term, 0.9, 0.4).get("d1", 0.0) for term in terms)
    run = {"q1": [("d1", score)]}
    rows, stats = F.extract(corpus, queries, run)
    vector = rows[0]["features"]
    contributions = vector[1:6]
    assert contributions == sorted(contributions, reverse=True)
    assert all(value > 0 for value in contributions)
    # The doc contains every query term, so the count is the query length.
    assert vector[6] == 6.0  # doc_length
    assert vector[7] == 6.0  # term_match_count
    assert vector[8] == 6.0  # query_length
    assert vector[9] == 1.0  # term_match_ratio: 6 matched / 6 query terms
    assert vector[10] == 0.0  # doc_length_rank: one candidate
    assert stats.over_tolerance == 0


def test_match_ratio_and_length_rank_are_relative_to_the_query():
    corpus = {"short": "alpha beta", "long": "alpha beta gamma delta epsilon zeta"}
    queries = {"q1": "alpha beta missing"}
    run = {"q1": [("short", 2.0), ("long", 1.0)]}
    rows, _ = F.extract(corpus, queries, run)
    by_doc = {row["docid"]: row["features"] for row in rows}
    # Two of three query terms match in both documents.
    assert by_doc["short"][9] == pytest.approx(2 / 3)
    assert by_doc["long"][9] == pytest.approx(2 / 3)
    # Two candidates: the shortest is 0 and the longest is 1.
    assert by_doc["short"][10] == 0.0
    assert by_doc["long"][10] == 1.0


def test_fewer_than_five_terms_is_padded_with_zeros():
    corpus = {"d1": "alpha"}
    queries = {"q1": "alpha"}
    run = {"q1": [("d1", 1.0)]}
    rows, _ = F.extract(corpus, queries, run)
    vector = rows[0]["features"]
    assert vector[1] > 0
    assert vector[2:6] == [0.0, 0.0, 0.0, 0.0]


def test_tokenizer_keeps_biomedical_units():
    assert F.tokenize("HER2-positive") == ["her2-positive"]
    assert F.tokenize("CD4+") == ["cd4+"]
    assert F.tokenize("5mg/dL") == ["5mg/dl"]
    assert F.tokenize("non-small cell lung cancer") == ["non-small", "cell", "lung", "cancer"]


def test_porter_matches_the_engine_reference_examples():
    cases = {
        "caresses": "caress",
        "ponies": "poni",
        "cats": "cat",
        "happy": "happi",
        "relational": "relat",
        "conditional": "condit",
        "vietnamization": "vietnam",
        "hopping": "hop",
        "filing": "file",
    }
    for term, expected in cases.items():
        assert F.porter_stem(term) == expected, term


def test_bm25_idf_is_zero_for_unknown_terms():
    index = F.Bm25Index.build([("d1", "alpha beta")])
    assert index.idf("missing") == 0.0
    assert index.idf("alpha") > 0.0
    assert index.doc_lengths["d1"] == 2


# ---------------------------------------------------------------------------
# Labels and folds
# ---------------------------------------------------------------------------


def test_labels_cap_graded_relevance_at_two(tmp_path):
    qrels = tmp_path / "qrels.tsv"
    qrels.write_text(
        "query-id\tcorpus-id\tscore\nq1\td1\t2\nq1\td2\t1\nq1\td3\t0\n", encoding="utf-8"
    )
    rows = [
        {"qid": "q1", "docid": "d1", "rank": 1, "features": [0.0] * len(F.FEATURES)},
        {"qid": "q1", "docid": "d2", "rank": 2, "features": [0.0] * len(F.FEATURES)},
        {"qid": "q1", "docid": "d3", "rank": 3, "features": [0.0] * len(F.FEATURES)},
        {"qid": "unjudged", "docid": "d4", "rank": 1, "features": [0.0] * len(F.FEATURES)},
    ]
    features_path = tmp_path / "features.jsonl"
    features_path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    groups = train.load_collection("test", {"features": str(features_path), "qrels": str(qrels)})
    assert [group.qid for group in groups] == ["q1"]
    assert [pair.label for pair in groups[0].pairs] == [2, 1, 0]


def test_topic_folds_cover_every_topic_exactly_once():
    items = [("nfcorpus", f"q{i}") for i in range(23)] + [("scifact", f"s{i}") for i in range(17)]
    folds = train.topic_folds(items, 5, seed=42)
    assert len(folds) == 5
    flat = [item for fold in folds for item in fold]
    assert sorted(flat) == sorted(items)
    assert len(flat) == len(set(flat))


def test_fold_means_average_each_fold_of_both_collections():
    from ranker import experiments

    cv = {
        "per_query": [
            {"collection": "nfcorpus", "fold": 1, "reranker": 0.2},
            {"collection": "scifact", "fold": 1, "reranker": 0.4},
            {"collection": "nfcorpus", "fold": 2, "reranker": 0.6},
            {"collection": "scifact", "fold": 2, "reranker": 0.8},
        ]
    }
    assert experiments.fold_means(cv) == pytest.approx([0.3, 0.7])
    assert experiments.collection_fold_means(cv, "scifact") == pytest.approx([0.4, 0.8])


def test_compare_with_default_needs_consistent_paired_gains():
    from ranker import experiments

    def record(label, fold_means):
        return {
            "config": label,
            "overrides": {},
            "mean": sum(fold_means) / 5,
            "std": 0.0,
            "fold_means": fold_means,
            "per_collection": {},
            "best_iterations": [1] * 5,
        }

    default = record("default", [0.50] * 5)
    # +0.01 in every fold with no spread: clearly better than noise.
    consistent = record("a", [0.51] * 5)
    # +0.02 on average but loses a fold and varies a lot: not conclusive.
    noisy = record("b", [0.46, 0.48, 0.50, 0.56, 0.60])
    result = experiments.compare_with_default([default, consistent, noisy])
    assert result["best"] == "b"  # highest mean
    assert result["delta_mean"] == pytest.approx(0.02)
    assert result["positive_folds"] == 2
    assert not result["beats_noise"]

    result = experiments.compare_with_default([default, consistent])
    assert result["best"] == "a"
    assert result["positive_folds"] == 5
    assert result["beats_noise"]


# ---------------------------------------------------------------------------
# Cross-language parity
# ---------------------------------------------------------------------------


@pytest.fixture(scope="module")
def model():
    if not MODEL.exists():
        pytest.skip(f"{MODEL} missing; run python -m ranker.train first")
    return parity.parse_model(MODEL)


def test_python_tree_walker_matches_lightgbm(model):
    import lightgbm as lgb
    import numpy as np

    vectors = np.asarray(
        [
            [0.0] * len(model["feature_names"]),
            [1.0, 0.5, 0.4, 0.3, 0.2, 0.1, 100.0, 3.0, 4.0, 0.75, 0.5],
            [10.0, 2.0, 1.0, 0.5, 0.0, 0.0, 2.0, 1.0, 8.0, 0.125, 1.0],
        ],
        dtype=np.float64,
    )
    booster = lgb.Booster(model_file=str(MODEL))
    library = booster.predict(vectors)
    python = [parity.predict(model, list(vector)) for vector in vectors]
    assert max(abs(a - b) for a, b in zip(library, python, strict=True)) < 1e-9


def test_manifest_feature_order_matches_model(model):
    if not MANIFEST.exists():
        pytest.skip("manifest missing")
    parity.check_manifest(model, MANIFEST)
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    assert manifest["features"] == F.FEATURES


def test_rust_serving_matches_python(model, tmp_path):
    if not RUST_BINARY.exists():
        pytest.skip(f"{RUST_BINARY} missing; cargo build --release -p browspriv-tools")
    pairs = parity.select_pairs(20)
    features_path = tmp_path / "parity.jsonl"
    scores_path = tmp_path / "scores.jsonl"
    with open(features_path, "w", encoding="utf-8") as handle:
        for row in pairs:
            handle.write(json.dumps(row) + "\n")
    subprocess.run(
        [
            str(RUST_BINARY),
            "--model",
            str(MODEL),
            "--features",
            str(features_path),
            "--scores-out",
            str(scores_path),
        ],
        check=True,
    )
    rust_scores = [
        json.loads(line)["score"]
        for line in scores_path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    python_scores = [parity.predict(model, row["features"]) for row in pairs]
    assert max(abs(a - b) for a, b in zip(rust_scores, python_scores, strict=True)) < 1e-6


def test_ndcg_matches_the_eval_cli_formula():
    from eval.metrics import ndcg_at_k

    ranked = ["d2", "d1", "d3"]
    qrels = {"d1": 2, "d2": 1}
    expected = (1 / math.log2(2) + 2 / math.log2(3)) / (2 / math.log2(2) + 1 / math.log2(3))
    assert ndcg_at_k(ranked, qrels, 10) == pytest.approx(expected)
