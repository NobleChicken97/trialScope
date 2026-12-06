"""Score the eligibility parser against the human labels.

Joins the label store (``labels.jsonl.zst``) with the parser output
(``rules.jsonl.zst``) and computes:

* segmentation accuracy (criterion boundaries, from the ``split`` /
  ``merge_prev`` / ``merge_next`` directives);
* criterion-type macro F1 per kind and overall accuracy;
* slot extraction precision/recall for conditions, drugs, lab and time window;
* negation accuracy;
* confidence calibration (accuracy per confidence bucket plus ECE).

Labels are pre-annotated corrections: a blank field means "the parser is
right", so the gold value is the parser value unless the human overrode it.
Disputed fields (two labelers disagree) are excluded from the matching metric
and counted in the report.

Usage::

    PYTHONPATH=python .venv/bin/python -m labeling.evaluate \\
        --labels data/labeling/v1/labels.jsonl.zst \\
        --rules data/eligibility/v1/rules.jsonl.zst --out data/labeling/v1
"""

from __future__ import annotations

import argparse
import csv
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from labeling.common import (
    EXPORT_FILE,
    KINDS,
    LABELS_FILE,
    REPORT_JSON,
    REPORT_MD,
    SEGMENTATION_DIRECTIVES,
    LabelingError,
    canonical_json,
    iter_jsonl_zst,
    normalise_slots,
    rules_path,
)

#: Sentinel for a field two labelers labeled differently.
DISPUTED = object()

#: Confidence bucket edges for calibration: [0, .5), [.5, .8), [.8, 1].
CONFIDENCE_BUCKETS = (
    ("low (<0.5)", 0.0, 0.5),
    ("medium (0.5-0.8)", 0.5, 0.8),
    ("high (>=0.8)", 0.8, 1.01),
)

#: Slot fields with criterion-level precision/recall.
UNIT_SLOTS = ("lab", "time_window")

#: Slot fields scored item by item (each extracted name is one item).
ITEM_SLOTS = ("conditions", "drugs")


def _normalise_name(value: str) -> str:
    return str(value).strip().casefold()


def _name_set(values: list[str]) -> set[str]:
    return {_normalise_name(value) for value in values}


def _lab_tuple(lab: dict[str, Any] | None) -> tuple[str, str, float, str] | None:
    if lab is None:
        return None
    return (
        _normalise_name(lab["name"]),
        str(lab["comparator"]).strip(),
        round(float(lab["threshold"]), 9),
        _normalise_name(lab["unit"]),
    )


def _time_window(value: str | None) -> str | None:
    if value is None:
        return None
    text = " ".join(str(value).split()).casefold()
    return text or None


def effective_label(parser: dict[str, Any], label: dict[str, Any]) -> dict[str, Any]:
    """Resolve one labeler's row against the parser output (blank = parser value)."""
    parser_slots = normalise_slots(parser["slots"])
    slots = dict(parser_slots)
    if label.get("slots") is not None:
        slots.update(label["slots"])
    negated = label.get("negated")
    if negated is not None:
        slots["negated"] = negated
    kind = label.get("kind")
    return {
        "kind": parser["kind"] if kind is None else kind,
        "polarity": parser["polarity"] if label.get("polarity") is None else label["polarity"],
        "slots": slots,
        "negated": slots["negated"],
    }


def _consensus(values: list[Any], key: Any = canonical_json) -> Any:
    """The shared value, or DISPUTED when labelers disagree."""
    distinct = {key(value) for value in values}
    return values[0] if len(distinct) == 1 else DISPUTED


def consensus_labels(
    parser: dict[str, Any], labels: list[dict[str, Any]]
) -> dict[str, Any]:
    """Per-field consensus of several labelers after resolving blanks against the parser."""
    effective = [effective_label(parser, label) for label in labels]
    return {
        "kind": _consensus([item["kind"] for item in effective]),
        "polarity": _consensus([item["polarity"] for item in effective]),
        "slots": _consensus([item["slots"] for item in effective]),
        "negated": _consensus([item["negated"] for item in effective]),
    }


def _ratio(numerator: float, denominator: float) -> float:
    return numerator / denominator if denominator else 0.0


def _prf(tp: int, fp: int, fn: int) -> dict[str, Any]:
    precision = _ratio(tp, tp + fp)
    recall = _ratio(tp, tp + fn)
    f1 = _ratio(2 * precision * recall, precision + recall)
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": precision,
        "recall": recall,
        "f1": f1,
    }


def confidence_bucket(confidence: float) -> str:
    """Bucket name for one parser confidence value."""
    for name, low, high in CONFIDENCE_BUCKETS:
        if low <= confidence < high:
            return name
    return CONFIDENCE_BUCKETS[-1][0]


def compute_report(
    rules: dict[tuple[str, int], dict[str, Any]],
    labels: list[dict[str, Any]],
    exported_rows: int | None = None,
) -> dict[str, Any]:
    """All metrics as one plain dictionary (serialized to JSON and Markdown)."""
    by_key: dict[tuple[str, int], list[dict[str, Any]]] = defaultdict(list)
    for record in labels:
        by_key[(record["trial_nct"], int(record["criterion_id"]))].append(record)

    kind_counts: dict[str, Counter[str]] = defaultdict(Counter)  # gold -> predicted
    kind_tp: Counter[str] = Counter()
    kind_fp: Counter[str] = Counter()
    kind_fn: Counter[str] = Counter()
    slot_counts: dict[str, Counter[str]] = {
        slot: Counter() for slot in ITEM_SLOTS + UNIT_SLOTS
    }
    lab_field_hits: Counter[str] = Counter()
    lab_field_total: Counter[str] = Counter()
    negation_evaluated = 0
    negation_correct = 0
    segmentation_evaluated = 0
    segmentation_correct = 0
    segmentation_errors: list[dict[str, Any]] = []
    calibration: dict[str, dict[str, float]] = defaultdict(
        lambda: {"n": 0.0, "correct": 0.0, "confidence_sum": 0.0}
    )
    disputed = Counter({"kind": 0, "polarity": 0, "slots": 0, "negated": 0})
    missing_in_rules = 0
    rows_with_multiple_labelers = sum(1 for rows in by_key.values() if len(rows) > 1)

    for key, rows in by_key.items():
        parser = rules.get(key)
        if parser is None:
            missing_in_rules += 1
            continue
        gold = consensus_labels(parser, rows)

        segmentation_value = gold["kind"]
        if segmentation_value is not DISPUTED:
            segmentation_evaluated += 1
            if segmentation_value in SEGMENTATION_DIRECTIVES:
                segmentation_errors.append(
                    {
                        "trial_nct": key[0],
                        "criterion_id": key[1],
                        "directive": segmentation_value,
                        "text": parser.get("text", ""),
                    }
                )
            else:
                segmentation_correct += 1

        kind_ok = slots_ok = negated_ok = True
        scorable = True
        gold_kind = gold["kind"]
        if gold_kind is DISPUTED:
            disputed["kind"] += 1
            kind_ok = False
            scorable = False
        elif gold_kind in SEGMENTATION_DIRECTIVES:
            kind_ok = False
        else:
            predicted = parser["kind"]
            kind_counts[gold_kind][predicted] += 1
            if predicted == gold_kind:
                kind_tp[gold_kind] += 1
            else:
                kind_fp[predicted] += 1
                kind_fn[gold_kind] += 1
                kind_ok = False

        gold_slots = gold["slots"]
        if gold_slots is DISPUTED:
            disputed["slots"] += 1
            slots_ok = False
            scorable = False
        else:
            slots_ok = True
            parser_slots = normalise_slots(parser["slots"])
            for slot in ITEM_SLOTS:
                predicted_items = _name_set(parser_slots[slot])
                gold_items = _name_set(gold_slots[slot])
                slot_counts[slot]["tp"] += len(predicted_items & gold_items)
                slot_counts[slot]["fp"] += len(predicted_items - gold_items)
                slot_counts[slot]["fn"] += len(gold_items - predicted_items)
                if predicted_items != gold_items:
                    slots_ok = False
            predicted_lab = _lab_tuple(parser_slots["lab"])
            gold_lab = _lab_tuple(gold_slots["lab"])
            if predicted_lab is not None and gold_lab is not None:
                for name, left, right in zip(
                    ("name", "comparator", "threshold", "unit"),
                    predicted_lab,
                    gold_lab,
                    strict=True,
                ):
                    lab_field_total[name] += 1
                    lab_field_hits[name] += int(left == right)
            if predicted_lab == gold_lab:
                if predicted_lab is not None:
                    slot_counts["lab"]["tp"] += 1
            else:
                slots_ok = False
                if predicted_lab is not None:
                    slot_counts["lab"]["fp"] += 1
                if gold_lab is not None:
                    slot_counts["lab"]["fn"] += 1
            predicted_window = _time_window(parser_slots["time_window"])
            gold_window = _time_window(gold_slots["time_window"])
            if predicted_window == gold_window:
                if predicted_window is not None:
                    slot_counts["time_window"]["tp"] += 1
            else:
                slots_ok = False
                if predicted_window is not None:
                    slot_counts["time_window"]["fp"] += 1
                if gold_window is not None:
                    slot_counts["time_window"]["fn"] += 1

        if gold["negated"] is DISPUTED:
            disputed["negated"] += 1
            negated_ok = False
            scorable = False
        else:
            negation_evaluated += 1
            predicted_negated = bool(normalise_slots(parser["slots"])["negated"])
            if predicted_negated == gold["negated"]:
                negation_correct += 1
            else:
                negated_ok = False

        if (
            scorable
            and segmentation_value is not DISPUTED
            and segmentation_value not in SEGMENTATION_DIRECTIVES
        ):
            confidence = float(parser.get("confidence", 0.0))
            bucket = confidence_bucket(confidence)
            calibration[bucket]["n"] += 1
            calibration[bucket]["confidence_sum"] += confidence
            if kind_ok and slots_ok and negated_ok:
                calibration[bucket]["correct"] += 1

    per_kind: dict[str, dict[str, Any]] = {}
    for kind in KINDS:
        support = kind_tp[kind] + kind_fn[kind]
        predicted = kind_tp[kind] + kind_fp[kind]
        if not support and not predicted:
            continue
        per_kind[kind] = _prf(kind_tp[kind], kind_fp[kind], kind_fn[kind]) | {
            "support": support,
            "predicted": predicted,
        }
    supported = [stats for stats in per_kind.values() if stats["support"]]
    macro_f1 = sum(stats["f1"] for stats in supported) / len(supported) if supported else 0.0
    kind_evaluated_total = sum(sum(counts.values()) for counts in kind_counts.values())
    kind_correct = sum(kind_tp.values())

    slots_report = {
        slot: _prf(counts["tp"], counts["fp"], counts["fn"])
        for slot, counts in slot_counts.items()
    }
    slots_report["lab"]["subfield_accuracy"] = {
        name: _ratio(lab_field_hits[name], lab_field_total[name]) for name in lab_field_total
    }

    calibration_rows = []
    total_rows = sum(bucket["n"] for bucket in calibration.values())
    ece = 0.0
    for name, _, _ in CONFIDENCE_BUCKETS:
        bucket = calibration.get(name)
        if not bucket or not bucket["n"]:
            continue
        accuracy = bucket["correct"] / bucket["n"]
        mean_confidence = bucket["confidence_sum"] / bucket["n"]
        if total_rows:
            ece += bucket["n"] / total_rows * abs(accuracy - mean_confidence)
        calibration_rows.append(
            {
                "bucket": name,
                "n": int(bucket["n"]),
                "correct": int(bucket["correct"]),
                "accuracy": accuracy,
                "mean_confidence": mean_confidence,
            }
        )

    confusions = [
        {"gold": gold, "predicted": predicted, "count": count}
        for gold, predicted_counts in kind_counts.items()
        for predicted, count in predicted_counts.items()
        if gold != predicted
    ]
    confusions.sort(key=lambda item: (-item["count"], item["gold"], item["predicted"]))

    return {
        "labels": len(labels),
        "labeled_criteria": len(by_key),
        "rows_with_multiple_labelers": rows_with_multiple_labelers,
        "exported_rows": exported_rows,
        "coverage": None
        if exported_rows is None
        else _ratio(len(by_key), exported_rows),
        "missing_in_rules": missing_in_rules,
        "disputed": dict(disputed),
        "segmentation": {
            "evaluated": segmentation_evaluated,
            "correct": segmentation_correct,
            "accuracy": _ratio(segmentation_correct, segmentation_evaluated),
            "errors": segmentation_errors,
        },
        "kind": {
            "evaluated": kind_evaluated_total,
            "correct": kind_correct,
            "accuracy": _ratio(kind_correct, kind_evaluated_total),
            "macro_f1": macro_f1,
            "per_kind": per_kind,
            "confusions": confusions,
        },
        "slots": slots_report,
        "negation": {
            "evaluated": negation_evaluated,
            "correct": negation_correct,
            "accuracy": _ratio(negation_correct, negation_evaluated),
        },
        "calibration": {"buckets": calibration_rows, "ece": ece},
    }


def _percent(value: float | None) -> str:
    return "n/a" if value is None else f"{value:.1%}"


def render_markdown(report: dict[str, Any]) -> str:
    """Human-readable report."""
    lines = [
        "# Eligibility parser labeling report",
        "",
        "Generated by `labeling.evaluate` from the human labels in "
        "`data/labeling/v1/labels.jsonl.zst`.",
        "",
        "## Coverage",
        "",
        f"- Labels: {report['labels']} ({report['labeled_criteria']} distinct criteria, "
        f"{report['rows_with_multiple_labelers']} double-labeled)",
        f"- Exported rows: "
        f"{report['exported_rows'] if report['exported_rows'] is not None else 'n/a'}",
        f"- Coverage: {_percent(report['coverage'])}",
        f"- Labeled criteria missing from the rule store: {report['missing_in_rules']}",
        f"- Disputed fields (labelers disagree): {report['disputed']}",
        "",
        "## Segmentation",
        "",
        f"Accuracy {_percent(report['segmentation']['accuracy'])} "
        f"({report['segmentation']['correct']}/{report['segmentation']['evaluated']} criteria "
        "with a usable boundary label).",
        "",
    ]
    if report["segmentation"]["errors"]:
        lines += ["| trial | criterion | directive | text |", "|---|---|---|---|"]
        for error in report["segmentation"]["errors"][:20]:
            text = error["text"].replace("|", "\\|")[:80]
            lines.append(
                f"| {error['trial_nct']} | {error['criterion_id']} | "
                f"{error['directive']} | {text} |"
            )
        lines.append("")
    lines += [
        "## Criterion type",
        "",
        f"Macro F1 **{report['kind']['macro_f1']:.3f}**, accuracy "
        f"{_percent(report['kind']['accuracy'])} over {report['kind']['evaluated']} criteria.",
        "",
        "| kind | precision | recall | F1 | support |",
        "|---|---:|---:|---:|---:|",
    ]
    for kind, stats in report["kind"]["per_kind"].items():
        lines.append(
            f"| {kind} | {stats['precision']:.3f} | {stats['recall']:.3f} | "
            f"{stats['f1']:.3f} | {stats['support']} |"
        )
    lines += [
        "",
        "## Slot extraction",
        "",
        "| slot | precision | recall | F1 | tp | fp | fn |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for slot in ITEM_SLOTS + UNIT_SLOTS:
        stats = report["slots"][slot]
        lines.append(
            f"| {slot} | {stats['precision']:.3f} | {stats['recall']:.3f} | "
            f"{stats['f1']:.3f} | {stats['tp']} | {stats['fp']} | {stats['fn']} |"
        )
    subfields = report["slots"]["lab"].get("subfield_accuracy") or {}
    if subfields:
        lines += ["", "Lab subfield accuracy when both sides extracted a check: "]
        lines.append(", ".join(f"{name} {_percent(value)}" for name, value in subfields.items()))
    lines += [
        "",
        "## Negation",
        "",
        f"Accuracy {_percent(report['negation']['accuracy'])} "
        f"({report['negation']['correct']}/{report['negation']['evaluated']}).",
        "",
        "## Confidence calibration",
        "",
        "| bucket | n | accuracy | mean confidence |",
        "|---|---:|---:|---:|",
    ]
    for bucket in report["calibration"]["buckets"]:
        lines.append(
            f"| {bucket['bucket']} | {bucket['n']} | {_percent(bucket['accuracy'])} | "
            f"{bucket['mean_confidence']:.2f} |"
        )
    lines += [
        "",
        f"Expected calibration error (ECE): **{report['calibration']['ece']:.3f}**.",
        "",
        "A row counts as correct for calibration when segmentation, kind, all slots "
        "and negation match.",
        "",
    ]
    if report["kind"]["confusions"]:
        lines += ["## Top kind confusions", "", "| gold | predicted | count |", "|---|---|---:|"]
        for item in report["kind"]["confusions"][:15]:
            lines.append(f"| {item['gold']} | {item['predicted']} | {item['count']} |")
        lines.append("")
    return "\n".join(lines)


def load_rules(
    path: str | Path, wanted: set[tuple[str, int]]
) -> dict[tuple[str, int], dict[str, Any]]:
    """Second pass over the rule store: keep only the labeled criteria."""
    rules: dict[tuple[str, int], dict[str, Any]] = {}
    for rule_set in iter_jsonl_zst(path):
        nct = rule_set.get("trial_nct")
        for criterion in rule_set.get("criteria") or []:
            key = (nct, int(criterion["id"]))
            if key in wanted:
                rules[key] = criterion
    return rules


def _exported_rows(out_dir: str | Path) -> int | None:
    path = Path(out_dir) / EXPORT_FILE
    if not path.is_file():
        return None
    with open(path, encoding="utf-8-sig", newline="") as handle:
        return sum(1 for _ in csv.DictReader(handle))


def run(labels_path: str | Path, rules_path_arg: str | Path, out_dir: str | Path) -> dict[str, Any]:
    """Compute the report from files and write ``report.md`` plus ``report.json``."""
    labels = list(iter_jsonl_zst(labels_path)) if Path(labels_path).is_file() else []
    if not labels:
        raise LabelingError(
            f"no labels at {labels_path}: label export.csv and run import_labels first"
        )
    wanted = {(record["trial_nct"], int(record["criterion_id"])) for record in labels}
    rules = load_rules(rules_path(rules_path_arg), wanted)
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    report = compute_report(rules, labels, _exported_rows(out))
    (out / REPORT_JSON).write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (out / REPORT_MD).write_text(render_markdown(report), encoding="utf-8")
    return report


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    parser = argparse.ArgumentParser(
        description="Score the eligibility parser against human labels."
    )
    parser.add_argument("--labels", default=f"data/labeling/v1/{LABELS_FILE}")
    parser.add_argument("--rules", default="data/eligibility/v1/rules.jsonl.zst")
    parser.add_argument("--out", default="data/labeling/v1")
    args = parser.parse_args(argv)
    try:
        report = run(args.labels, args.rules, args.out)
    except (LabelingError, FileNotFoundError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    print(
        f"segmentation {_percent(report['segmentation']['accuracy'])}, "
        f"kind macro F1 {report['kind']['macro_f1']:.3f}, "
        f"negation {_percent(report['negation']['accuracy'])}, "
        f"ECE {report['calibration']['ece']:.3f} -> {args.out}/report.md"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
