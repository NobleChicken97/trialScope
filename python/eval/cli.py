"""Command line entry point for IR evaluation.

Usage::

    PYTHONPATH=python .venv/bin/python -m eval.cli \\
        --run data/lucene/runs/nfcorpus-bm25.run.tsv \\
        --qrels data/judged/beir/nfcorpus/qrels/test.tsv \\
        --metrics ndcg@10,mrr@10,recall@100

Prints one ``metric@k<TAB>value`` line per metric, then a query count
line. With ``-v`` it also prints every judged query's scores. With
``--significance --baseline B`` it adds a paired bootstrap confidence
interval, a bootstrap p-value and a sign-flip permutation p-value per metric;
with ``--significance`` alone it adds a query-bootstrap interval around each
mean. The default path (no ``--significance``) is stdlib-only; the
significance path imports numpy lazily, so a CI job without numpy can still
score runs (``--metrics ndcg@10``).
"""

from __future__ import annotations

import argparse
import sys

from eval.io import load_beir_qrels, load_qrels, load_trec_qrels, load_trec_run
from eval.metrics import evaluate


def _comparison_rows(
    run: dict[str, dict[str, float]],
    baseline: dict[str, dict[str, float]],
    qrels: dict[str, dict[str, int]],
    metrics: list[str],
    resamples: int,
    seed: int,
) -> list[dict[str, float | int | str]]:
    """One paired-bootstrap row per metric, with permutation p and effect size."""
    # Imported lazily: the significance path is the only one that needs numpy,
    # so the default evaluation path stays stdlib-only (CI installs no numpy).
    from eval.significance import effect_size, paired_bootstrap, per_query_deltas, permutation_test

    rows: list[dict[str, float | int | str]] = []
    for spec in metrics:
        result = paired_bootstrap(run, baseline, qrels, spec, n_resamples=resamples, seed=seed)
        row: dict[str, float | int | str] = {**result}
        row["metric"] = spec
        row["p_permutation"] = permutation_test(
            run, baseline, qrels, spec, n_permutations=resamples, seed=seed
        )
        deltas = per_query_deltas(run, baseline, qrels, spec)
        row["effect_size"] = effect_size(deltas.values())
        rows.append(row)
    return rows


def _single_system_rows(
    run: dict[str, dict[str, float]],
    qrels: dict[str, dict[str, int]],
    metrics: list[str],
    resamples: int,
    seed: int,
) -> list[dict[str, float | int | str]]:
    """One query-bootstrap interval row per metric for a single run."""
    from eval.significance import bootstrap_ci, per_query_scores

    rows: list[dict[str, float | int | str]] = []
    for spec in metrics:
        scores = per_query_scores(run, qrels, spec)
        result = bootstrap_ci(scores.values(), n_resamples=resamples, seed=seed)
        row: dict[str, float | int | str] = {**result}
        row["metric"] = spec
        rows.append(row)
    return rows


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="eval.cli",
        description="IR metrics for a TREC run file against TREC or BEIR qrels.",
    )
    parser.add_argument("--run", required=True, help="TREC run file")
    parser.add_argument("--qrels", required=True, help="TREC or BEIR qrels file")
    parser.add_argument(
        "--qrels-format",
        choices=["auto", "trec", "beir"],
        default="auto",
        help="qrels format (default: auto-detect)",
    )
    parser.add_argument(
        "--metrics",
        default="ndcg@10",
        help="comma-separated specs, e.g. ndcg@10,mrr@10,recall@100 (default: ndcg@10)",
    )
    parser.add_argument(
        "--baseline", help="TREC run file for the baseline system (with --significance)"
    )
    parser.add_argument(
        "--significance",
        action="store_true",
        help="add bootstrap confidence intervals and a paired comparison",
    )
    parser.add_argument(
        "--resamples",
        type=int,
        default=10_000,
        help="bootstrap and permutation resamples (default: 10000)",
    )
    parser.add_argument("--seed", type=int, default=42, help="RNG seed (default: 42)")
    parser.add_argument("-v", "--verbose", action="store_true", help="print per-query scores")
    args = parser.parse_args(argv)
    if args.baseline and not args.significance:
        parser.error("--baseline needs --significance")

    run = load_trec_run(args.run)
    if args.qrels_format == "trec":
        qrels = load_trec_qrels(args.qrels)
    elif args.qrels_format == "beir":
        qrels = load_beir_qrels(args.qrels)
    else:
        qrels = load_qrels(args.qrels)

    metrics = [spec.strip() for spec in args.metrics.split(",") if spec.strip()]
    if not metrics:
        parser.error("--metrics must name at least one metric")
    try:
        result = evaluate(run, qrels, metrics)
    except ValueError as exc:
        parser.error(str(exc))

    if args.verbose:
        for qid, scores in result.per_query.items():
            cells = "\t".join(f"{spec}={score:.4f}" for spec, score in scores.items())
            print(f"{qid}\t{cells}")
    for spec, mean in result.mean.items():
        print(f"{spec}\t{mean:.4f}")
    print(
        f"queries judged: {result.judged_queries}, "
        f"skipped (run only, no qrels): {len(result.skipped_queries)}"
    )
    if args.significance:
        try:
            from eval.significance import format_ci_table, format_comparison_table

            if args.baseline:
                baseline_run = load_trec_run(args.baseline)
                rows = _comparison_rows(
                    run, baseline_run, qrels, metrics, args.resamples, args.seed
                )
                table = format_comparison_table(rows)
            else:
                rows = _single_system_rows(run, qrels, metrics, args.resamples, args.seed)
                table = format_ci_table(rows)
        except ValueError as exc:
            parser.error(str(exc))
        print()
        print(
            f"# {args.resamples} resamples, seed={args.seed}, 95% confidence; "
            f"paired over {rows[0]['n_queries']} judged queries"
        )
        print(table)
        if args.baseline:
            sizes = ", ".join(f"{row['metric']} {float(row['effect_size']):.2f}" for row in rows)
            print(f"# effect size (Cohen's d_z): {sizes}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
