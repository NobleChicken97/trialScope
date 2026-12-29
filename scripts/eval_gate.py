#!/usr/bin/env python3
"""Release gates for browsPriv CI (checkpoint CP20, PRD section 15.5).

Reads the metrics produced by the eval CLI alongside the pre-registered
thresholds in ``fixtures/judged/thresholds.json`` and the committed relevance
baseline in ``fixtures/judged/baseline.json``, then checks four gates:

* relevance   - nDCG@10 no more than ``max_relative_drop`` below the baseline
                (each baseline collection is checked separately; a collection
                missing from the metrics or lacking the metric is a failure),
* eligibility - criterion-type macro-F1 and slot F1 at or above their floors;
                skipped with a SKIP line only while no eligibility run is
                supplied, and a supplied file lacking either metric fails,
* latency     - wall time of the fixture run no more than ``max_ratio`` times
                the recorded baseline (a gross-regression check, not a
                benchmark: shared runners are noisy),
* size        - fixture index growth no more than ``max_growth`` over the
                recorded baseline bytes; skipped when no index was built.

Usage::

    eval_gate.py --metrics DIR [--baseline FILE] [--thresholds FILE]
                 [--latency-ms MS] [--index-bytes BYTES] [--eligibility FILE]

``--metrics`` is a directory of ``<collection>.txt`` files holding the eval CLI
output (``metric@k<TAB>value`` lines), or a JSON file mapping
``collection -> {metric: value}``. ``--eligibility`` is a JSON file such as
``{"type_f1": 0.62, "slot_f1": 0.55}``; when omitted, the gate looks for
``eligibility.json`` next to the metrics and SKIPs if it is absent.

Exit status: 0 when every gate passes or skips, 1 on any breach, 2 on a usage
or input error. Every line is printed as PASS / FAIL / SKIP with the numbers.
"""

from __future__ import annotations

import argparse
import json
import os
import sys

DEFAULT_BASELINE = "fixtures/judged/baseline.json"
DEFAULT_THRESHOLDS = "fixtures/judged/thresholds.json"


def load_json(path: str, what: str) -> dict:
    """Load a JSON object, exiting 2 with a clear message on failure."""
    try:
        with open(path, encoding="utf-8") as handle:
            value = json.load(handle)
    except OSError as exc:
        sys.exit(f"eval_gate: cannot read {what} {path}: {exc}")
    except json.JSONDecodeError as exc:
        sys.exit(f"eval_gate: {what} {path} is not valid JSON: {exc}")
    if not isinstance(value, dict):
        sys.exit(f"eval_gate: {what} {path} must contain a JSON object")
    return value


def parse_eval_cli(path: str) -> dict[str, float]:
    """Parse ``metric@k<TAB>value`` lines from the eval CLI output."""
    metrics: dict[str, float] = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            key, sep, value = line.strip().partition("\t")
            if not sep or "@" not in key:
                continue
            try:
                metrics[key] = float(value)
            except ValueError:
                continue
    return metrics


def load_metrics(path: str) -> dict[str, dict[str, float]]:
    """Load metrics per collection from a directory or a JSON file."""
    if os.path.isdir(path):
        collections: dict[str, dict[str, float]] = {}
        for name in sorted(os.listdir(path)):
            stem, ext = os.path.splitext(name)
            full = os.path.join(path, name)
            if ext == ".txt":
                collections[stem] = parse_eval_cli(full)
            elif ext == ".json" and stem != "eligibility":
                collections[stem] = {
                    key: float(value)
                    for key, value in load_json(full, "metrics").items()
                }
        return collections
    if path.endswith(".json"):
        raw = load_json(path, "metrics")
        return {
            collection: {key: float(value) for key, value in values.items()}
            for collection, values in raw.items()
        }
    sys.exit(
        f"eval_gate: --metrics {path} must be a directory of <collection>.txt "
        "files or a JSON file"
    )


def check_relevance(
    metrics: dict[str, dict[str, float]], baseline: dict, thresholds: dict
) -> list[str]:
    """Return failure lines for the relevance gate.

    Every collection in the baseline must appear in ``metrics`` with the
    configured metric: an empty metrics directory or a renamed collection is a
    failure, not a silent SKIP, so a broken eval run cannot pass the gate.
    """
    config = thresholds.get("relevance", {})
    metric = config.get("metric", "ndcg@10")
    max_drop = float(config.get("max_relative_drop", 0.02))
    failures: list[str] = []
    if not baseline:
        print("SKIP relevance: baseline lists no collections")
        return failures
    for collection in sorted(baseline):
        reference = (baseline.get(collection) or {}).get(metric)
        if reference is None or reference <= 0:
            print(f"SKIP relevance {collection}: no baseline for {metric}")
            continue
        if collection not in metrics:
            failures.append(
                f"FAIL relevance {collection}: collection missing from the metrics "
                f"(expected {metric})"
            )
            continue
        actual = metrics[collection].get(metric)
        if actual is None:
            failures.append(f"FAIL relevance {collection}: metrics missing {metric}")
            continue
        drop = (reference - actual) / reference
        if drop > max_drop:
            failures.append(
                f"FAIL relevance {collection}: {metric} {actual:.4f} vs baseline "
                f"{reference:.4f} (relative drop {drop:.2%} > {max_drop:.2%})"
            )
        else:
            print(
                f"PASS relevance {collection}: {metric} {actual:.4f} vs baseline "
                f"{reference:.4f} (relative drop {drop:.2%} <= {max_drop:.2%})"
            )
    for collection in sorted(set(metrics) - set(baseline)):
        print(f"SKIP relevance {collection}: no baseline entry")
    return failures


def check_eligibility(path: str | None, thresholds: dict) -> list[str]:
    """Return failure lines for the eligibility gate.

    An omitted ``--eligibility`` still SKIPs for local runs, but a path that
    was supplied and does not exist is a failure: CI always supplies the
    committed fixture, so the gate is fail-closed there.
    """
    if path is None:
        print("SKIP eligibility: no eligibility run supplied")
        return []
    if not os.path.exists(path):
        return [f"FAIL eligibility: metrics file {path} does not exist"]
    measured = load_json(path, "eligibility metrics")
    config = thresholds.get("eligibility", {})
    type_min = float(config.get("type_f1_min", 0.6))
    slot_min = float(config.get("slot_f1_min", 0.5))
    failures: list[str] = []
    for key, floor, label in (
        ("type_f1", type_min, "criterion-type macro-F1"),
        ("slot_f1", slot_min, "slot F1"),
    ):
        value = measured.get(key)
        if value is None:
            failures.append(f"FAIL eligibility: {key} missing from {path}")
            continue
        try:
            value = float(value)
        except (TypeError, ValueError):
            failures.append(
                f"FAIL eligibility: {key} in {path} is not a number: {value!r}"
            )
            continue
        if value < floor:
            failures.append(
                f"FAIL eligibility: {label} {value:.3f} < floor {floor:.2f}"
            )
        else:
            print(f"PASS eligibility: {label} {value:.3f} >= floor {floor:.2f}")
    return failures


def check_latency(latency_ms: float | None, thresholds: dict) -> list[str]:
    """Return failure lines for the latency gate; SKIP when not measured."""
    config = thresholds.get("latency", {})
    baseline = float(config.get("baseline_ms", 0))
    max_ratio = float(config.get("max_ratio", 3.0))
    if latency_ms is None:
        print("SKIP latency: no measurement supplied")
        return []
    if baseline <= 0:
        print("SKIP latency: no baseline_ms recorded")
        return []
    limit = baseline * max_ratio
    ratio = latency_ms / baseline
    line = (
        f"{latency_ms:.0f} ms vs baseline {baseline:.0f} ms "
        f"(ratio {ratio:.2f}x, limit {max_ratio:.1f}x = {limit:.0f} ms)"
    )
    if latency_ms > limit:
        return [f"FAIL latency: {line}"]
    print(f"PASS latency: {line}")
    return []


def check_size(index_bytes: int | None, thresholds: dict) -> list[str]:
    """Return failure lines for the index-size gate; SKIP when not measured."""
    config = thresholds.get("size", {})
    baseline = int(config.get("baseline_bytes", 0))
    max_growth = float(config.get("max_growth", 0.05))
    if index_bytes is None:
        print("SKIP size: no index was built")
        return []
    if baseline <= 0:
        print("SKIP size: no baseline_bytes recorded")
        return []
    growth = (index_bytes - baseline) / baseline
    limit = int(baseline * (1 + max_growth))
    line = (
        f"{index_bytes} bytes vs baseline {baseline} bytes "
        f"(growth {growth:+.2%}, limit {max_growth:.2%} = {limit} bytes)"
    )
    if growth > max_growth:
        return [f"FAIL size: {line}"]
    print(f"PASS size: {line}")
    return []


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="eval_gate.py",
        description="Check eval metrics against the pre-registered release gates.",
    )
    parser.add_argument(
        "--metrics", required=True, help="metrics directory or JSON file"
    )
    parser.add_argument(
        "--baseline", default=DEFAULT_BASELINE, help="relevance baseline JSON"
    )
    parser.add_argument(
        "--thresholds", default=DEFAULT_THRESHOLDS, help="thresholds JSON"
    )
    parser.add_argument(
        "--latency-ms", type=float, default=None, help="measured fixture run time"
    )
    parser.add_argument(
        "--index-bytes", type=int, default=None, help="built fixture index bytes"
    )
    parser.add_argument("--eligibility", default=None, help="eligibility metrics JSON")
    args = parser.parse_args(argv)

    thresholds = load_json(args.thresholds, "thresholds")
    baseline = load_json(args.baseline, "baseline")
    metrics = load_metrics(args.metrics)

    eligibility_path = args.eligibility
    if eligibility_path is None and os.path.isdir(args.metrics):
        candidate = os.path.join(args.metrics, "eligibility.json")
        eligibility_path = candidate if os.path.exists(candidate) else None

    print(f"eval_gate: {len(metrics)} collection(s) from {args.metrics}")
    failures: list[str] = []
    failures += check_relevance(metrics, baseline, thresholds)
    failures += check_eligibility(eligibility_path, thresholds)
    failures += check_latency(args.latency_ms, thresholds)
    failures += check_size(args.index_bytes, thresholds)

    if failures:
        print()
        for line in failures:
            print(line)
        print(f"\nGATE FAILED: {len(failures)} breach(es)")
        return 1
    print("\nGATE PASSED: every measured gate is within its pre-registered threshold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
