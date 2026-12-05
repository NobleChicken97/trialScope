"""Command line entry point for IR evaluation.

Usage::

    PYTHONPATH=python .venv/bin/python -m eval.cli \\
        --run data/lucene/runs/nfcorpus-bm25.run.tsv \\
        --qrels data/judged/beir/nfcorpus/qrels/test.tsv \\
        --metrics ndcg@10,mrr@10,recall@100

Prints one ``metric@k<TAB>value`` line per metric, then a query count
line. With ``-v`` it also prints every judged query's scores.
"""

from __future__ import annotations

import argparse
import sys

from eval.io import load_beir_qrels, load_qrels, load_trec_qrels, load_trec_run
from eval.metrics import evaluate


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
    parser.add_argument("-v", "--verbose", action="store_true", help="print per-query scores")
    args = parser.parse_args(argv)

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
    return 0


if __name__ == "__main__":
    sys.exit(main())
