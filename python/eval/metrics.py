"""IR evaluation metrics over run and qrels dictionaries.

Pure stdlib. A run maps query id -> {doc id: score}; qrels map query id ->
{doc id: relevance grade}.

Conventions (the BEIR / trec_eval practice used elsewhere in this repo):

* A document is relevant when its grade is greater than 0.
* Queries that appear in the run but not in the qrels are skipped and
  counted; queries in the qrels but missing from the run score 0.
* Documents are ranked by score descending, then doc id ascending, so
  results never depend on dictionary insertion order.
"""

from __future__ import annotations

import math
from collections.abc import Mapping, Sequence
from dataclasses import dataclass

Qrels = Mapping[str, Mapping[str, int | float]]
Run = Mapping[str, Mapping[str, float]]


def _top_k(ranked_docs: Sequence[str], k: int) -> list[str]:
    """First k unique doc ids, preserving order."""
    seen: set[str] = set()
    top: list[str] = []
    for doc_id in ranked_docs:
        if doc_id in seen:
            continue
        seen.add(doc_id)
        top.append(doc_id)
        if len(top) == k:
            break
    return top


def ndcg_at_k(ranked_docs: Sequence[str], qrels: Mapping[str, int | float], k: int) -> float:
    """Normalized discounted cumulative gain at k.

    Gain is the raw relevance grade and the discount is log2(rank + 1)
    with rank starting at 1, the same formula as scripts/eval_ndcg.py.
    """
    if k <= 0:
        return 0.0
    dcg = 0.0
    for rank, doc_id in enumerate(_top_k(ranked_docs, k), start=1):
        dcg += qrels.get(doc_id, 0) / math.log2(rank + 1)
    ideal = sorted(qrels.values(), reverse=True)[:k]
    idcg = sum(grade / math.log2(rank + 1) for rank, grade in enumerate(ideal, start=1))
    return dcg / idcg if idcg > 0 else 0.0


def mrr_at_k(ranked_docs: Sequence[str], qrels: Mapping[str, int | float], k: int) -> float:
    """Mean reciprocal rank at k (reciprocal rank of the first relevant doc)."""
    if k <= 0:
        return 0.0
    for rank, doc_id in enumerate(_top_k(ranked_docs, k), start=1):
        if qrels.get(doc_id, 0) > 0:
            return 1.0 / rank
    return 0.0


def recall_at_k(ranked_docs: Sequence[str], qrels: Mapping[str, int | float], k: int) -> float:
    """Fraction of the qrels' relevant documents found in the top k."""
    relevant = {doc_id for doc_id, grade in qrels.items() if grade > 0}
    if not relevant or k <= 0:
        return 0.0
    retrieved = relevant.intersection(_top_k(ranked_docs, k))
    return len(retrieved) / len(relevant)


METRICS = {
    "ndcg": ndcg_at_k,
    "mrr": mrr_at_k,
    "recall": recall_at_k,
}


def parse_metric(spec: str) -> tuple[str, int]:
    """Split "ndcg@10" into ("ndcg", 10)."""
    name, sep, k_text = spec.strip().partition("@")
    name = name.lower()
    if name not in METRICS:
        raise ValueError(f"unknown metric {name!r}; expected one of {sorted(METRICS)}")
    if not sep:
        raise ValueError(f"metric {spec!r} needs a cutoff, e.g. {name}@10")
    try:
        k = int(k_text)
    except ValueError as exc:
        raise ValueError(f"invalid cutoff in metric {spec!r}; expected {name}@K") from exc
    if k <= 0:
        raise ValueError(f"metric cutoff must be positive in {spec!r}")
    return name, k


@dataclass(frozen=True)
class EvalResult:
    """Per-query scores, their mean over judged queries, and what was skipped."""

    per_query: dict[str, dict[str, float]]
    mean: dict[str, float]
    judged_queries: int
    skipped_queries: tuple[str, ...]


def _rank_docs(scored: Mapping[str, float]) -> list[str]:
    """Doc ids ordered by score descending, then doc id ascending."""
    return [doc_id for doc_id, _ in sorted(scored.items(), key=lambda item: (-item[1], item[0]))]


def evaluate(run: Run, qrels: Qrels, metrics: Sequence[str]) -> EvalResult:
    """Score every judged query and average each metric over the qrels.

    ``metrics`` is a sequence of specs such as ``["ndcg@10", "mrr@10"]``.
    The mean is over every query in the qrels; a judged query with no run
    results contributes 0, which is the BEIR convention. Run queries with
    no judgments are skipped and reported in ``skipped_queries``.
    """
    if isinstance(metrics, str):  # tolerate a single spec
        metrics = [metrics]
    specs = list(metrics)
    parsed = [(spec, parse_metric(spec)) for spec in specs]  # validate before scoring

    skipped = tuple(sorted(qid for qid in run if qid not in qrels))
    per_query: dict[str, dict[str, float]] = {}
    for qid in sorted(qrels):
        ranked = _rank_docs(run.get(qid, {}))
        per_query[qid] = {
            spec: METRICS[name](ranked, qrels[qid], k) for spec, (name, k) in parsed
        }

    judged = len(qrels)
    # Built-in sum() (not a running total) matches scripts/eval_ndcg.py bit for bit.
    mean = {
        spec: (sum(scores[spec] for scores in per_query.values()) / judged if judged else 0.0)
        for spec in dict.fromkeys(specs)
    }
    return EvalResult(
        per_query=per_query,
        mean=mean,
        judged_queries=judged,
        skipped_queries=skipped,
    )
