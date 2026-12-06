"""CP19-v2 experiments: hyperparameter sweep and cross-collection transfer.

Both reuse the exact topic-level 5-fold CV protocol of :mod:`ranker.train`
(``seed=42``, every judged query of both collections in exactly one fold), so
the numbers are comparable with the v1 log and ADR 013.

* **Sweep**: a small grid over ``num_leaves``, ``min_data_in_leaf`` and
  ``learning_rate``, capped at 200 boosting rounds with early stopping on the
  held-out fold (the same mildly optimistic protocol as v1). The default
  configuration is run under the same cap so "improvement over the default"
  is a paired per-fold comparison, not a comparison across protocols.
* **Transfer**: train on one collection and evaluate the other. Feature
  scales differ between collections (BM25 scores, document lengths), so this
  measures how much of the ranking signal transfers; it is a transfer result,
  not a quality claim about the target collection. The number of trees comes
  from a source-only CV, so no target label is ever used for training.

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m ranker.experiments --mode sweep
    PYTHONPATH=python .venv/bin/python -m ranker.experiments --mode transfer
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
from dataclasses import replace
from pathlib import Path

from eval.io import load_beir_qrels
from eval.metrics import ndcg_at_k
from ranker import train
from ranker.features import FEATURES
from ranker.train import (
    COLLECTIONS,
    N_FOLDS,
    PARAMS,
    SEED,
    QueryGroup,
    load_collection,
    rank_pairs,
    stack,
)

SWEEP_MAX_ROUNDS = 200
SWEEP_GRID: list[dict[str, object]] = [
    {"num_leaves": leaves, "min_data_in_leaf": min_data, "learning_rate": rate}
    for leaves in (7, 15, 31)
    for min_data in (5, 20)
    for rate in (0.05, 0.1)
]


def fold_means(cv: dict[str, object]) -> list[float]:
    """Mean nDCG@10 per fold over every held-out query of both collections."""
    by_fold: dict[int, list[float]] = {}
    for record in cv["per_query"]:  # type: ignore[union-attr]
        by_fold.setdefault(record["fold"], []).append(record["reranker"])
    return [statistics.fmean(values) for _, values in sorted(by_fold.items())]


def collection_fold_means(cv: dict[str, object], collection: str) -> list[float]:
    """Mean nDCG@10 per fold for one collection."""
    by_fold: dict[int, list[float]] = {}
    for record in cv["per_query"]:  # type: ignore[union-attr]
        if record["collection"] == collection:
            by_fold.setdefault(record["fold"], []).append(record["reranker"])
    return [statistics.fmean(values) for _, values in sorted(by_fold.items())]


def config_label(overrides: dict[str, object]) -> str:
    """Stable short label for one grid point."""
    if not overrides:
        return "default"
    return ",".join(f"{key}={value}" for key, value in sorted(overrides.items()))


def run_sweep(
    groups: list[QueryGroup],
    all_qrels: dict[str, dict[str, dict[str, int]]],
    folds: int,
    seed: int,
    out: Path,
) -> list[dict[str, object]]:
    """Evaluate the default plus every grid point; resumes from ``out``."""
    records: list[dict[str, object]] = []
    if out.exists():
        records = json.loads(out.read_text(encoding="utf-8"))
    done = {record["config"] for record in records}
    configs: list[dict[str, object]] = [{}] + SWEEP_GRID
    for index, overrides in enumerate(configs, start=1):
        label = config_label(overrides)
        if label in done:
            continue
        params = {**PARAMS, **overrides}
        cv = train.cross_validate(
            groups, all_qrels, folds, seed, params=params, max_rounds=SWEEP_MAX_ROUNDS
        )
        means = fold_means(cv)
        record: dict[str, object] = {
            "config": label,
            "overrides": overrides,
            "mean": statistics.fmean(means),
            "std": statistics.stdev(means) if len(means) > 1 else 0.0,
            "fold_means": means,
            "per_collection": {
                name: statistics.fmean(collection_fold_means(cv, name))
                for name in sorted(all_qrels)
            },
            "best_iterations": cv["best_iterations"],
        }
        records.append(record)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8", newline="\n")
        print(
            f"[{index}/{len(configs)}] {label}: mean {record['mean']:.4f} +/- {record['std']:.4f}",
            file=sys.stderr,
        )
    return records


def compare_with_default(records: list[dict[str, object]]) -> dict[str, object]:
    """Best grid point vs the default, paired per fold."""
    default = next(record for record in records if record["config"] == "default")
    candidates = [record for record in records if record["config"] != "default"]
    best = max(candidates, key=lambda record: record["mean"])
    paired = [
        best_mean - default_mean
        for best_mean, default_mean in zip(best["fold_means"], default["fold_means"], strict=True)
    ]
    delta_mean = statistics.fmean(paired)
    delta_std = statistics.stdev(paired) if len(paired) > 1 else 0.0
    t_statistic = delta_mean / (delta_std / len(paired) ** 0.5) if delta_std else float("inf")
    return {
        "best": best["config"],
        "best_overrides": best["overrides"],
        "best_mean": best["mean"],
        "best_std": best["std"],
        "default_mean": default["mean"],
        "default_std": default["std"],
        "delta_mean": delta_mean,
        "delta_std": delta_std,
        "t_statistic": t_statistic,
        "positive_folds": sum(1 for delta in paired if delta > 0),
        "folds": len(paired),
        "paired_deltas": paired,
        # Conservative rule stated in the log: consistently better only when
        # every fold improves and the paired t reaches p<0.05 (one-sided,
        # df=4, t=2.132); selecting the max of 12 configs inflates the latter.
        "beats_noise": all(delta > 0 for delta in paired) and t_statistic >= 2.132,
    }


def run_transfer(
    groups_by_collection: dict[str, list[QueryGroup]],
    qrels_by_collection: dict[str, dict[str, dict[str, int]]],
    folds: int,
    seed: int,
) -> list[dict[str, object]]:
    """Train on one collection, evaluate nDCG@10 on the other."""
    import lightgbm as lgb

    rows: list[dict[str, object]] = []
    for source, target in (("nfcorpus", "scifact"), ("scifact", "nfcorpus")):
        source_groups = groups_by_collection[source]
        source_cv = train.cross_validate(
            source_groups, {source: qrels_by_collection[source]}, folds, seed
        )
        rounds = max(1, round(statistics.fmean(i + 1 for i in source_cv["best_iterations"])))
        in_domain = source_cv["aggregate"][source]
        trainable = [group for group in source_groups if any(p.label > 0 for p in group.pairs)]
        train_x, train_y, sizes = stack(trainable, list(range(len(trainable))))
        dataset = lgb.Dataset(
            train_x, label=train_y, group=sizes, feature_name=FEATURES, free_raw_data=False
        )
        booster = lgb.train(PARAMS, dataset, num_boost_round=rounds)

        target_groups = {group.qid: group for group in groups_by_collection[target]}
        reranker_scores: list[float] = []
        bm25_scores: list[float] = []
        for qid, relevance in qrels_by_collection[target].items():
            group = target_groups.get(qid)
            if group is None:
                reranker = bm25 = 0.0
            else:
                matrix, _ = group.matrix()
                scores = booster.predict(matrix)
                reranker = ndcg_at_k(rank_pairs(group.pairs, scores), relevance, 10)
                bm25 = ndcg_at_k([pair.docid for pair in group.pairs], relevance, 10)
            reranker_scores.append(reranker)
            bm25_scores.append(bm25)
        deltas = [a - b for a, b in zip(reranker_scores, bm25_scores, strict=True)]
        row: dict[str, object] = {
            "source": source,
            "target": target,
            "rounds": rounds,
            "queries": len(reranker_scores),
            "bm25_mean": statistics.fmean(bm25_scores),
            "reranker_mean": statistics.fmean(reranker_scores),
            "delta_mean": statistics.fmean(deltas),
            "delta_std": statistics.stdev(deltas) if len(deltas) > 1 else 0.0,
            "in_domain_bm25": in_domain["bm25_mean"],
            "in_domain_reranker": in_domain["reranker_mean"],
        }
        rows.append(row)
        print(
            f"{source} -> {target}: bm25 {row['bm25_mean']:.4f}, "
            f"transfer {row['reranker_mean']:.4f}, delta {row['delta_mean']:+.4f}",
            file=sys.stderr,
        )
    return rows


def run_ablation(
    groups: list[QueryGroup],
    all_qrels: dict[str, dict[str, dict[str, int]]],
    folds: int,
    seed: int,
) -> list[dict[str, object]]:
    """CV on the v1 feature prefix vs the full v2 set, same protocol.

    ``FEATURES`` keeps the v1 order as its first nine entries, so truncating
    each vector measures exactly what the two new features add.
    """
    rows: list[dict[str, object]] = []
    for count in (9, len(FEATURES)):
        truncated = [
            replace(
                group,
                pairs=[replace(pair, features=pair.features[:count]) for pair in group.pairs],
            )
            for group in groups
        ]
        cv = train.cross_validate(
            truncated,
            all_qrels,
            folds,
            seed,
            max_rounds=SWEEP_MAX_ROUNDS,
            feature_names=FEATURES[:count],
        )
        means = fold_means(cv)
        rows.append(
            {
                "features": count,
                "names": FEATURES[:count],
                "mean": statistics.fmean(means),
                "std": statistics.stdev(means) if len(means) > 1 else 0.0,
                "fold_means": means,
                "per_collection": {
                    name: statistics.fmean(collection_fold_means(cv, name))
                    for name in sorted(all_qrels)
                },
            }
        )
        print(
            f"{count} features: mean {rows[-1]['mean']:.4f} +/- {rows[-1]['std']:.4f}",
            file=sys.stderr,
        )
    return rows


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="ranker.experiments",
        description="CP19-v2 sweep, transfer and feature-ablation experiments.",
    )
    parser.add_argument("--mode", choices=["sweep", "transfer", "ablation"], required=True)
    parser.add_argument("--folds", type=int, default=N_FOLDS)
    parser.add_argument("--seed", type=int, default=SEED)
    parser.add_argument("--out", default=None)
    args = parser.parse_args(argv)

    groups: list[QueryGroup] = []
    all_qrels: dict[str, dict[str, dict[str, int]]] = {}
    for name, paths in COLLECTIONS.items():
        all_qrels[name] = load_beir_qrels(paths["qrels"])
        groups.extend(load_collection(name, paths))

    out = Path(args.out or f"target/ranker/{args.mode}.json")
    if args.mode == "sweep":
        records = run_sweep(groups, all_qrels, args.folds, args.seed, out)
        result: dict[str, object] = {
            "records": records,
            "comparison": compare_with_default(records),
        }
    elif args.mode == "ablation":
        result = {"ablation": run_ablation(groups, all_qrels, args.folds, args.seed)}
    else:
        groups_by_collection: dict[str, list[QueryGroup]] = {}
        for group in groups:
            groups_by_collection.setdefault(group.collection, []).append(group)
        result = {"transfer": run_transfer(groups_by_collection, all_qrels, args.folds, args.seed)}
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps(next(iter(result.values())), indent=2), file=sys.stderr)
    print(f"results -> {out}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
