"""Train and cross-validate the learned reranker (CP19).

Builds LambdaMART training data from BM25 top-100 candidates (features from
``ranker.features``), runs topic-level k-fold cross-validation, trains the
final model on every topic and exports it as LightGBM text plus a manifest.

Label policy (also recorded in ADR 013): the BEIR qrels grade is capped at 2,
so nfcorpus keeps its graded 1/2 judgments as labels 1/2 and scifact's binary
judgments become 0/1. Queries are the unit of the split: a query's whole
candidate list is in exactly one fold, never split across train and test.

Early stopping uses the held-out fold as the validation set, as the CP19
brief specifies, so each fold's reported nDCG@10 is mildly optimistic (the
number of trees was chosen while looking at it). The ADR states this.
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

from eval.io import load_beir_qrels
from eval.metrics import ndcg_at_k
from ranker.features import FEATURES

# Repository-relative inputs. Run files and features are build artifacts
# under target/; the qrels are committed.
COLLECTIONS: dict[str, dict[str, str]] = {
    "nfcorpus": {
        "features": "target/ranker/features/nfcorpus.jsonl",
        "qrels": "data/judged/beir/nfcorpus/qrels/test.tsv",
    },
    "scifact": {
        "features": "target/ranker/features/scifact.jsonl",
        "qrels": "data/judged/beir/scifact/qrels/test.tsv",
    },
}

MAX_LABEL = 2
N_FOLDS = 5
SEED = 42
EARLY_STOPPING_ROUNDS = 50
MAX_ROUNDS = 500

PARAMS: dict[str, object] = {
    "objective": "lambdarank",
    "metric": "ndcg",
    "ndcg_eval_at": [10],
    "boosting_type": "gbdt",
    "num_leaves": 15,
    "learning_rate": 0.05,
    "min_data_in_leaf": 50,
    "feature_fraction": 0.9,
    "bagging_fraction": 0.9,
    "bagging_freq": 1,
    "lambdarank_truncation_level": 30,
    "verbosity": -1,
    "num_threads": 4,
    "seed": SEED,
    "deterministic": True,
}


@dataclass
class Pair:
    """One (query, doc) training example."""

    qid: str
    docid: str
    rank: int
    label: int
    features: list[float]


@dataclass
class QueryGroup:
    """All candidate pairs of one query, in BM25 rank order."""

    qid: str
    collection: str
    pairs: list[Pair] = field(default_factory=list)

    def matrix(self) -> tuple[np.ndarray, np.ndarray]:
        rows = [pair.features for pair in self.pairs]
        labels = [pair.label for pair in self.pairs]
        return np.asarray(rows, dtype=np.float64), np.asarray(labels, dtype=np.float32)


def load_collection(name: str, paths: dict[str, str]) -> list[QueryGroup]:
    """Read features JSONL + BEIR qrels into labeled query groups."""
    qrels = load_beir_qrels(paths["qrels"])
    groups: dict[str, QueryGroup] = {}
    with open(paths["features"], encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue
            row = json.loads(line)
            qid = row["qid"]
            if qid not in qrels:
                continue  # only judged queries carry labels
            group = groups.setdefault(qid, QueryGroup(qid=qid, collection=name))
            grade = int(qrels[qid].get(row["docid"], 0))
            group.pairs.append(
                Pair(
                    qid=qid,
                    docid=row["docid"],
                    rank=int(row["rank"]),
                    label=min(grade, MAX_LABEL),
                    features=[float(v) for v in row["features"]],
                )
            )
    for group in groups.values():
        group.pairs.sort(key=lambda pair: pair.rank)
    return [groups[qid] for qid in sorted(groups)]


def rank_pairs(pairs: Sequence[Pair], scores: Sequence[float]) -> list[str]:
    """Doc ids by score descending, ties by original BM25 rank."""
    order = sorted(range(len(pairs)), key=lambda i: (-scores[i], pairs[i].rank))
    return [pairs[i].docid for i in order]


def stack(
    groups: Sequence[QueryGroup], indexes: Sequence[int]
) -> tuple[np.ndarray, np.ndarray, list[int]]:
    """Stack query groups into a LightGBM matrix with group sizes."""
    matrices: list[np.ndarray] = []
    labels: list[np.ndarray] = []
    sizes: list[int] = []
    for index in indexes:
        matrix, label = groups[index].matrix()
        matrices.append(matrix)
        labels.append(label)
        sizes.append(len(label))
    return np.vstack(matrices), np.concatenate(labels), sizes


def topic_folds(
    items: Sequence[tuple[str, str]], folds: int, seed: int
) -> list[list[tuple[str, str]]]:
    """Split ``(collection, qid)`` topics into folds; a topic is never split."""
    order = np.random.default_rng(seed).permutation(len(items))
    return [[items[int(i)] for i in chunk] for chunk in np.array_split(order, folds)]


def summarize(values: Sequence[float]) -> tuple[float, float]:
    """Mean and sample standard deviation (0 for one value)."""
    if len(values) <= 1:
        return (float(values[0]) if values else 0.0, 0.0)
    return statistics.fmean(values), statistics.stdev(values)


def cross_validate(
    groups: Sequence[QueryGroup],
    all_qrels: dict[str, dict[str, dict[str, int]]],
    folds: int,
    seed: int,
    params: dict[str, object] | None = None,
    max_rounds: int = MAX_ROUNDS,
    feature_names: Sequence[str] | None = None,
) -> dict[str, object]:
    """Topic-level CV; returns per-fold and aggregate numbers.

    Every judged query of both collections is assigned to exactly one fold
    and is evaluated in it, so the BM25 means reproduce the official
    evaluator's numbers (a query with no candidates scores 0). Only groups
    with at least one positive label are used for training.

    ``params`` overrides :data:`PARAMS` (the sweep passes grid points) and
    ``max_rounds`` caps the boosting rounds; both use the same early-stopping
    protocol on the held-out fold. ``feature_names`` defaults to
    :data:`FEATURES` and exists so the ablation can train on a prefix.
    """
    import lightgbm as lgb

    params = dict(PARAMS if params is None else params)
    names = list(FEATURES if feature_names is None else feature_names)
    collection_qids: dict[str, list[str]] = {
        collection: sorted(qrels) for collection, qrels in all_qrels.items()
    }
    group_by_qid = {group.qid: group for group in groups}
    all_qids = [(collection, qid) for collection, qids in collection_qids.items() for qid in qids]
    splits = topic_folds(all_qids, folds, seed)

    trainable = [group for group in groups if any(pair.label > 0 for pair in group.pairs)]
    fold_records: list[dict[str, object]] = []
    all_per_query: list[dict[str, object]] = []
    best_iterations: list[int] = []
    for number, held_out in enumerate(splits, start=1):
        held_out_qids = {qid for _, qid in held_out}
        train_groups = [group for group in trainable if group.qid not in held_out_qids]
        valid_groups = [group for group in groups if group.qid in held_out_qids]
        train_rows = [groups.index(group) for group in train_groups]
        valid_rows = [groups.index(group) for group in valid_groups]
        train_x, train_y, train_group_sizes = stack(groups, train_rows)
        train_data = lgb.Dataset(
            train_x,
            label=train_y,
            group=train_group_sizes,
            feature_name=names,
            free_raw_data=False,
        )
        booster: object | None = None
        if valid_rows:
            valid_x, valid_y, valid_group_sizes = stack(groups, valid_rows)
            valid_data = lgb.Dataset(
                valid_x,
                label=valid_y,
                group=valid_group_sizes,
                reference=train_data,
                free_raw_data=False,
            )
            booster = lgb.train(
                params,
                train_data,
                num_boost_round=max_rounds,
                valid_sets=[valid_data],
                valid_names=["held-out"],
                callbacks=[
                    lgb.early_stopping(EARLY_STOPPING_ROUNDS, verbose=False),
                    lgb.log_evaluation(0),
                ],
            )
        else:
            booster = lgb.train(params, train_data, num_boost_round=max_rounds)
        best_iterations.append(booster.best_iteration if booster.best_iteration else max_rounds)

        scores: dict[str, list[float]] = {}
        if valid_rows:
            predicted = booster.predict(valid_x)
            offset = 0
            for index in valid_rows:
                size = len(groups[index].pairs)
                scores[groups[index].qid] = [float(v) for v in predicted[offset : offset + size]]
                offset += size

        per_query: list[dict[str, object]] = []
        for collection, qid in held_out:
            relevance = all_qrels[collection][qid]
            group = group_by_qid.get(qid)
            if group is None:
                reranker = bm25 = 0.0
            else:
                reranker = ndcg_at_k(rank_pairs(group.pairs, scores[qid]), relevance, 10)
                bm25 = ndcg_at_k([pair.docid for pair in group.pairs], relevance, 10)
            per_query.append(
                {
                    "collection": collection,
                    "qid": qid,
                    "fold": number,
                    "reranker": reranker,
                    "bm25": bm25,
                }
            )
        all_per_query.extend(per_query)
        for collection in sorted(collection_qids):
            subset = [record for record in per_query if record["collection"] == collection]
            reranker_stats = summarize([record["reranker"] for record in subset])
            bm25_stats = summarize([record["bm25"] for record in subset])
            fold_records.append(
                {
                    "fold": number,
                    "collection": collection,
                    "queries": len(subset),
                    "reranker": reranker_stats,
                    "bm25": bm25_stats,
                    "delta": (reranker_stats[0] - bm25_stats[0]),
                    "best_iteration": best_iterations[-1],
                }
            )
        print(
            f"fold {number}: best_iteration {best_iterations[-1]}, "
            f"reranker {summarize([r['reranker'] for r in per_query])[0]:.4f}, "
            f"bm25 {summarize([r['bm25'] for r in per_query])[0]:.4f}",
            file=sys.stderr,
        )

    aggregate: dict[str, dict[str, float]] = {}
    for collection in sorted(all_qrels):
        records = [record for record in fold_records if record["collection"] == collection]
        reranker_means = [record["reranker"][0] for record in records]
        bm25_means = [record["bm25"][0] for record in records]
        pooled = [record for record in all_per_query if record["collection"] == collection]
        deltas = [record["delta"] for record in records]
        aggregate[collection] = {
            "reranker_mean": summarize(reranker_means)[0],
            "reranker_std": summarize(reranker_means)[1],
            "bm25_mean": summarize(bm25_means)[0],
            "bm25_std": summarize(bm25_means)[1],
            "delta_mean": summarize(deltas)[0],
            "delta_std": summarize(deltas)[1],
            "reranker_pooled": summarize([record["reranker"] for record in pooled])[0],
            "bm25_pooled": summarize([record["bm25"] for record in pooled])[0],
            "queries": len(pooled),
            "folds": len(records),
        }
    return {
        "folds": fold_records,
        "aggregate": aggregate,
        "best_iterations": best_iterations,
        "per_query": all_per_query,
    }


def train_final(
    groups: Sequence[QueryGroup],
    rounds: int,
    model_path: Path,
    manifest_path: Path,
    cv: dict[str, object],
    extra: dict[str, object],
) -> None:
    """Train on every topic and export the text model plus its manifest."""
    import lightgbm as lgb

    train_x, train_y, train_groups = stack(groups, list(range(len(groups))))
    train_data = lgb.Dataset(
        train_x, label=train_y, group=train_groups, feature_name=FEATURES, free_raw_data=False
    )
    booster = lgb.train(PARAMS, train_data, num_boost_round=rounds)
    model_path.parent.mkdir(parents=True, exist_ok=True)
    model_text = booster.model_to_string()
    model_path.write_text(model_text, encoding="utf-8", newline="\n")
    manifest = {
        "model": model_path.name,
        "features": FEATURES,
        "label_policy": "label = min(qrels grade, 2); nfcorpus keeps 1/2, scifact is 0/1",
        "label_gain": "LightGBM default 2^label - 1",
        "objective": "lambdarank",
        "params": PARAMS,
        "rounds": rounds,
        "folds": N_FOLDS,
        "seed": SEED,
        "cv": cv,
        **extra,
    }
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")


def write_predictions(
    groups: Sequence[QueryGroup], booster: object, out_dir: Path
) -> dict[str, Path]:
    """Score every pair of every judged query with the final model."""
    paths: dict[str, Path] = {}
    by_collection: dict[str, list[QueryGroup]] = {}
    for group in groups:
        by_collection.setdefault(group.collection, []).append(group)
    for collection, collection_groups in sorted(by_collection.items()):
        path = out_dir / f"{collection}-reranker.jsonl"
        path.parent.mkdir(parents=True, exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as handle:
            for group in collection_groups:
                matrix, _ = group.matrix()
                scores = booster.predict(matrix)
                for pair, score in zip(group.pairs, scores, strict=True):
                    handle.write(
                        json.dumps(
                            {
                                "qid": pair.qid,
                                "docid": pair.docid,
                                "rank": pair.rank,
                                "score": float(score),
                            },
                            sort_keys=True,
                        )
                        + "\n"
                    )
        paths[collection] = path
    return paths


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="ranker.train",
        description="Train and cross-validate the LightGBM LambdaMART reranker.",
    )
    parser.add_argument("--folds", type=int, default=N_FOLDS)
    parser.add_argument("--seed", type=int, default=SEED)
    parser.add_argument("--model", default="data/models/reranker-v2.txt")
    parser.add_argument("--manifest", default="data/models/reranker-v2.manifest.json")
    parser.add_argument("--predictions-dir", default="target/ranker/predictions")
    parser.add_argument("--cv-out", default="target/ranker/cv.json")
    args = parser.parse_args(argv)

    groups: list[QueryGroup] = []
    all_qrels: dict[str, dict[str, dict[str, int]]] = {}
    for name, paths in COLLECTIONS.items():
        all_qrels[name] = load_beir_qrels(paths["qrels"])
        collection_groups = load_collection(name, paths)
        groups.extend(collection_groups)
        labelled = sum(
            1 for group in collection_groups if any(pair.label > 0 for pair in group.pairs)
        )
        pairs = sum(len(group.pairs) for group in collection_groups)
        print(
            f"{name}: {len(collection_groups)} judged queries with candidates, "
            f"{labelled} with at least one relevant candidate, {pairs} pairs",
            file=sys.stderr,
        )

    # A lambdarank group without any positive label has no gradient; it is
    # excluded from training but still evaluated (it scores 0 for BM25 and
    # reranker alike when no relevant doc is in the candidate list).
    trainable = [group for group in groups if any(pair.label > 0 for pair in group.pairs)]
    cv = cross_validate(groups, all_qrels, args.folds, args.seed)
    cv_record = {key: value for key, value in cv.items() if key != "per_query"}
    print(json.dumps(cv["aggregate"], indent=2), file=sys.stderr)

    rounds = max(1, round(statistics.fmean(i + 1 for i in cv["best_iterations"])))
    print(f"final model: {rounds} trees (mean best iteration across folds + 1)", file=sys.stderr)
    train_final(
        trainable,
        rounds,
        Path(args.model),
        Path(args.manifest),
        cv_record,
        {"trained_queries": len(trainable), "trained_pairs": sum(len(g.pairs) for g in trainable)},
    )

    import lightgbm as lgb

    booster = lgb.Booster(model_file=args.model)
    predictions = write_predictions(groups, booster, Path(args.predictions_dir))
    cv_path = Path(args.cv_out)
    cv_path.parent.mkdir(parents=True, exist_ok=True)
    cv_path.write_text(json.dumps(cv_record, indent=2) + "\n", encoding="utf-8", newline="\n")
    for collection, path in predictions.items():
        print(f"{collection}: predictions -> {path}", file=sys.stderr)
    print(f"model -> {args.model}, manifest -> {args.manifest}, cv -> {cv_path}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
