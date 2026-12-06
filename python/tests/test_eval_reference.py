"""Property tests for the IR metrics against a brute-force reference.

The reference implementations below are written straight from the metric
definitions in the test, independent of ``eval.metrics``: rank the run by
score descending then doc id, deduplicate, cut at k, and score.
"""

from __future__ import annotations

import math
import random

import pytest

from eval.metrics import evaluate, mrr_at_k, ndcg_at_k, parse_metric, recall_at_k


def reference_top_k(ranked: list[str], k: int) -> list[str]:
    if k <= 0:
        return []
    top: list[str] = []
    for doc in ranked:
        if doc not in top:
            top.append(doc)
        if len(top) == k:
            break
    return top


def reference_ndcg(ranked: list[str], qrels: dict[str, int | float], k: int) -> float:
    if k <= 0:
        return 0.0
    dcg = 0.0
    for rank, doc in enumerate(reference_top_k(ranked, k), start=1):
        dcg += qrels.get(doc, 0) / math.log2(rank + 1)
    gains = sorted(qrels.values(), reverse=True)[:k]
    idcg = sum(gain / math.log2(rank + 1) for rank, gain in enumerate(gains, start=1))
    return dcg / idcg if idcg > 0 else 0.0


def reference_mrr(ranked: list[str], qrels: dict[str, int | float], k: int) -> float:
    if k <= 0:
        return 0.0
    for rank, doc in enumerate(reference_top_k(ranked, k), start=1):
        if qrels.get(doc, 0) > 0:
            return 1.0 / rank
    return 0.0


def reference_recall(ranked: list[str], qrels: dict[str, int | float], k: int) -> float:
    relevant = {doc for doc, grade in qrels.items() if grade > 0}
    if not relevant or k <= 0:
        return 0.0
    return len(relevant & set(reference_top_k(ranked, k))) / len(relevant)


REFERENCE = {
    "ndcg": reference_ndcg,
    "mrr": reference_mrr,
    "recall": reference_recall,
}


def random_ranked_run(rng: random.Random, docs: list[str]) -> list[str]:
    scored = {
        doc: rng.choice([0.0, 0.0, 0.5, 1.0, 2.0, rng.random()])
        for doc in docs
        if rng.random() < 0.8
    }
    ranked = [doc for doc, _ in sorted(scored.items(), key=lambda item: (-item[1], item[0]))]
    if ranked and rng.random() < 0.3:  # duplicate docs must not be double counted
        ranked = ranked + rng.sample(ranked, rng.randint(1, len(ranked)))
    return ranked


@pytest.mark.parametrize("seed", range(20))
def test_metrics_match_the_brute_force_reference(seed: int) -> None:
    rng = random.Random(seed)
    for _ in range(50):
        docs = [f"d{index}" for index in range(rng.randint(0, 9))]
        qrels = {doc: rng.choice([0, 0, 0, 1, 2, 3]) for doc in docs if rng.random() < 0.7}
        ranked = random_ranked_run(rng, docs)
        k = rng.choice([0, 1, 2, 3, 5, 10])
        assert ndcg_at_k(ranked, qrels, k) == pytest.approx(
            reference_ndcg(ranked, qrels, k), abs=1e-12
        )
        assert mrr_at_k(ranked, qrels, k) == pytest.approx(
            reference_mrr(ranked, qrels, k), abs=1e-12
        )
        assert recall_at_k(ranked, qrels, k) == pytest.approx(
            reference_recall(ranked, qrels, k), abs=1e-12
        )


@pytest.mark.parametrize("seed", range(10))
def test_evaluate_matches_the_brute_force_reference(seed: int) -> None:
    rng = random.Random(100 + seed)
    for _ in range(20):
        qrels: dict[str, dict[str, int]] = {}
        run: dict[str, dict[str, float]] = {}
        for query in range(rng.randint(0, 4)):
            qid = f"q{query}"
            docs = [f"d{index}" for index in range(rng.randint(0, 6))]
            qrels[qid] = {doc: rng.choice([0, 1, 2, 3]) for doc in docs if rng.random() < 0.7}
            run[qid] = {
                doc: rng.choice([0.0, 0.5, 1.0, rng.random()])
                for doc in docs
                if rng.random() < 0.8
            }
        if rng.random() < 0.5:  # a run query with no judgments is skipped
            run["q-extra"] = {"d0": 1.0}
        specs = rng.sample(["ndcg@3", "mrr@5", "recall@2", "ndcg@10"], rng.randint(1, 3))

        result = evaluate(run, qrels, specs)
        assert result.judged_queries == len(qrels)
        assert set(result.skipped_queries) == {qid for qid in run if qid not in qrels}

        for qid in qrels:
            ranked = [
                doc
                for doc, _ in sorted(
                    run.get(qid, {}).items(), key=lambda item: (-item[1], item[0])
                )
            ]
            for spec in dict.fromkeys(specs):
                name, k = parse_metric(spec)
                expected = REFERENCE[name](ranked, qrels[qid], k)
                assert result.per_query[qid][spec] == pytest.approx(expected, abs=1e-12)

        for spec in dict.fromkeys(specs):
            expected_mean = (
                sum(result.per_query[qid][spec] for qid in qrels) / len(qrels)
                if qrels
                else 0.0
            )
            assert result.mean[spec] == pytest.approx(expected_mean, abs=1e-12)


def test_zero_and_negative_cutoffs_score_zero() -> None:
    ranked = ["a", "b"]
    qrels = {"a": 3, "b": 1}
    for k in (0, -1):
        assert ndcg_at_k(ranked, qrels, k) == 0.0
        assert mrr_at_k(ranked, qrels, k) == 0.0
        assert recall_at_k(ranked, qrels, k) == 0.0
