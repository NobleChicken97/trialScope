#!/usr/bin/env python3
"""Turn a labeling evaluation report into the eligibility gate metrics.

``python -m labeling.evaluate`` writes ``report.json`` with per-kind and
per-slot precision/recall/F1. The release gate consumes the two headline
numbers named in ``fixtures/judged/thresholds.json``:

* ``type_f1`` - criterion-type macro-F1 (``report["kind"]["macro_f1"]``).
* ``slot_f1`` - mean of the per-slot F1 values over the four extracted slots
  (conditions, drugs, lab, time_window), the same averaging rule the gate
  thresholds were registered with (``docs/checkpoints.md``: "slot F1").

Usage::

    eligibility_gate_metrics.py --report report.json --out eligibility.json

Exit status: 0 on success, 2 when the report is missing a required metric.
"""

from __future__ import annotations

import argparse
import json
import sys

#: Slots the eligibility gate averages over, in report order.
SLOTS = ("conditions", "drugs", "lab", "time_window")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--report", required=True, help="labeling report.json")
    parser.add_argument("--out", required=True, help="eligibility metrics JSON")
    args = parser.parse_args(argv)

    try:
        with open(args.report, encoding="utf-8") as handle:
            report = json.load(handle)
    except OSError as exc:
        sys.exit(f"eligibility_gate_metrics: cannot read {args.report}: {exc}")
    except json.JSONDecodeError as exc:
        sys.exit(f"eligibility_gate_metrics: {args.report} is not JSON: {exc}")

    try:
        type_f1 = float(report["kind"]["macro_f1"])
        slot_f1 = sum(float(report["slots"][slot]["f1"]) for slot in SLOTS) / len(SLOTS)
    except (KeyError, TypeError, ZeroDivisionError) as exc:
        sys.exit(
            f"eligibility_gate_metrics: {args.report} lacks a required metric: {exc}"
        )

    metrics = {
        "type_f1": round(type_f1, 6),
        "slot_f1": round(slot_f1, 6),
        "definition": {
            "type_f1": "criterion-type macro-F1 over the labeled fixture",
            "slot_f1": "mean of the per-slot F1 over conditions, drugs, lab, time_window",
        },
        "labeled_criteria": report.get("labeled_criteria"),
        "source": args.report,
    }
    with open(args.out, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(metrics, handle, indent=2, sort_keys=True)
        handle.write("\n")
    print(
        f"eligibility metrics: type_f1 {type_f1:.4f} (floor 0.60), "
        f"slot_f1 {slot_f1:.4f} (floor 0.50) -> {args.out}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
