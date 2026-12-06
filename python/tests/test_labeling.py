"""Tests for the labeling tools (python/labeling).

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m pytest python/tests/test_labeling.py -q

Every metric expectation is computed by hand in a comment above it. The
fixtures are synthetic: a tiny rule store written with the same zstd JSONL
writer the parser CLI uses, and CSVs built from the export tool.
"""

from __future__ import annotations

import csv
import json

import pytest

from labeling import evaluate, export, import_labels
from labeling.common import (
    CSV_COLUMNS,
    LABELS_FILE,
    LabelingError,
    iter_jsonl_zst,
    write_jsonl_zst,
)

TRIAL = "NCT00000001"


def criterion(
    cid: int = 0,
    kind: str = "other",
    polarity: str = "inclusion",
    conditions: tuple[str, ...] = (),
    drugs: tuple[str, ...] = (),
    lab: dict | None = None,
    time_window: str | None = None,
    negated: bool = False,
    confidence: float = 1.0,
    text: str | None = None,
) -> dict:
    """One criterion in the Rust ``Criterion`` shape."""
    text = text if text is not None else f"criterion {cid}"
    return {
        "id": cid,
        "polarity": polarity,
        "kind": kind,
        "slots": {
            "conditions": list(conditions),
            "drugs": list(drugs),
            "lab": lab,
            "time_window": time_window,
            "negated": negated,
        },
        "confidence": confidence,
        "span": [0, len(text)],
        "text": text,
    }


def write_rules(tmp_path, rule_sets: list[dict]):
    """Write a rule store and return its directory."""
    store = tmp_path / "store"
    write_jsonl_zst(store / "rules.jsonl.zst", rule_sets)
    return store


def make_store(tmp_path, trials: int = 12, criteria_per_trial: int = 3):
    """A deterministic rule store: ``trials`` trials with alternating kinds."""
    rule_sets = []
    for trial in range(trials):
        nct = f"NCT{trial:08d}"
        criteria = [
            criterion(
                cid=index,
                kind="age" if index == 0 else "condition",
                text=f"criterion {index} of {nct}",
            )
            for index in range(criteria_per_trial)
        ]
        rule_sets.append({"trial_nct": nct, "criteria": criteria})
    return write_rules(tmp_path, rule_sets)


def read_csv(path) -> list[dict[str, str]]:
    with open(path, encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle))


def write_csv(path, rows: list[dict[str, str]], columns=CSV_COLUMNS) -> None:
    with open(path, "w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=columns, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def labeled_export(tmp_path):
    """An export whose first row is labeled by alice; returns (out_dir, rows)."""
    store = make_store(tmp_path, trials=6)
    out = tmp_path / "out"
    export.write_export(store, out, trials=2, seed=1)
    rows = read_csv(out / "export.csv")
    rows[0]["labeler"] = "alice"
    return out, rows


# ---------------------------------------------------------------------------
# Export
# ---------------------------------------------------------------------------


def test_export_is_deterministic(tmp_path):
    store = make_store(tmp_path)
    first = export.write_export(store, tmp_path / "a", trials=5, seed=7)
    second = export.write_export(store, tmp_path / "b", trials=5, seed=7)
    assert first["kind_counts"] == second["kind_counts"]
    assert (tmp_path / "a" / "export.csv").read_bytes() == (
        tmp_path / "b" / "export.csv"
    ).read_bytes()
    assert (tmp_path / "a" / "export_relabel.csv").read_bytes() == (
        tmp_path / "b" / "export_relabel.csv"
    ).read_bytes()


def test_export_different_seed_changes_the_sample(tmp_path):
    store = make_store(tmp_path, trials=50)
    export.write_export(store, tmp_path / "a", trials=5, seed=1)
    export.write_export(store, tmp_path / "b", trials=5, seed=2)
    rows_a = read_csv(tmp_path / "a" / "export.csv")
    rows_b = read_csv(tmp_path / "b" / "export.csv")
    assert [row["trial_nct"] for row in rows_a] != [row["trial_nct"] for row in rows_b]


def test_export_samples_requested_trials_and_all_their_criteria(tmp_path):
    store = make_store(tmp_path, trials=12, criteria_per_trial=3)
    manifest = export.write_export(store, tmp_path / "out", trials=5, seed=7)
    rows = read_csv(tmp_path / "out" / "export.csv")
    assert manifest["trials_sampled"] == 5
    assert len({row["trial_nct"] for row in rows}) == 5
    # 5 trials x 3 criteria, every criterion of a sampled trial is exported.
    assert len(rows) == 15
    assert manifest["rows"] == 15


def test_export_clamps_to_available_trials(tmp_path):
    store = make_store(tmp_path, trials=3)
    manifest = export.write_export(store, tmp_path / "out", trials=99, seed=1)
    assert manifest["trials_sampled"] == 3


def test_export_rows_are_preannotated_and_sorted(tmp_path):
    rule_sets = [
        {
            "trial_nct": "NCT00000002",
            "criteria": [
                criterion(
                    cid=0,
                    kind="lab_value",
                    lab={
                        "name": "creatinine",
                        "comparator": "<",
                        "threshold": 1.5,
                        "unit": "mg/dL",
                    },
                    conditions=("psoriasis",),
                    negated=True,
                )
            ],
        },
        {"trial_nct": "NCT00000001", "criteria": [criterion(cid=3, kind="age")]},
    ]
    store = write_rules(tmp_path, rule_sets)
    export.write_export(store, tmp_path / "out", trials=2, seed=1)
    rows = read_csv(tmp_path / "out" / "export.csv")
    assert [(row["trial_nct"], row["criterion_id"]) for row in rows] == [
        ("NCT00000001", "3"),
        ("NCT00000002", "0"),
    ]
    first = rows[1]
    assert first["parser_kind"] == "lab_value"
    assert first["parser_polarity"] == "inclusion"
    assert json.loads(first["parser_slots_json"]) == {
        "conditions": ["psoriasis"],
        "lab": {"name": "creatinine", "comparator": "<", "threshold": 1.5, "unit": "mg/dL"},
        "negated": True,
    }
    assert first["confidence"] == "1"
    for row in rows:
        assert [row[column] for column in CSV_COLUMNS[8:]] == [""] * 6


def test_export_relabel_is_the_ten_percent_subset(tmp_path):
    store = make_store(tmp_path, trials=20, criteria_per_trial=5)
    manifest = export.write_export(store, tmp_path / "out", trials=10, seed=3)
    rows = read_csv(tmp_path / "out" / "export.csv")
    relabel = read_csv(tmp_path / "out" / "export_relabel.csv")
    assert len(relabel) == max(1, round(len(rows) * 0.1))
    assert len(relabel) == manifest["relabel_rows"]
    row_keys = {(row["trial_nct"], row["criterion_id"]) for row in rows}
    relabel_keys = {(row["trial_nct"], row["criterion_id"]) for row in relabel}
    assert relabel_keys <= row_keys


def test_export_text_with_newline_round_trips(tmp_path):
    rule_sets = [
        {"trial_nct": TRIAL, "criteria": [criterion(cid=0, text="first line\nsecond line")]}
    ]
    store = write_rules(tmp_path, rule_sets)
    export.write_export(store, tmp_path / "out", trials=1, seed=1)
    rows = read_csv(tmp_path / "out" / "export.csv")
    assert rows[0]["text"] == "first line\nsecond line"


def test_export_writes_readme_and_manifest(tmp_path):
    store = make_store(tmp_path)
    export.write_export(store, tmp_path / "out", trials=3, seed=1)
    readme = (tmp_path / "out" / "README.md").read_text(encoding="utf-8")
    assert "blank field" in readme
    assert "merge_prev" in readme
    manifest = json.loads((tmp_path / "out" / "export_manifest.json").read_text())
    assert manifest["seed"] == 1
    assert manifest["source"]["sha256"]


def test_export_rejects_a_store_without_criteria(tmp_path):
    store = write_rules(tmp_path, [{"trial_nct": TRIAL, "criteria": []}])
    with pytest.raises(LabelingError, match="no trials with criteria"):
        export.write_export(store, tmp_path / "out")


# ---------------------------------------------------------------------------
# Import
# ---------------------------------------------------------------------------


def test_import_round_trip(tmp_path):
    out, rows = labeled_export(tmp_path)
    rows[0].update(
        {
            "label_kind": "age",
            "label_polarity": "exclusion",
            "label_slots_json": '{"conditions": ["psoriasis"]}',
            "label_negated": "true",
            "notes": "looks wrong",
        }
    )
    write_csv(out / "export.csv", rows)
    summary = import_labels.import_csv(out / "export.csv", out)
    assert summary["imported"] == 1
    labels = list(iter_jsonl_zst(out / LABELS_FILE))
    assert labels == [
        {
            "trial_nct": rows[0]["trial_nct"],
            "criterion_id": int(rows[0]["criterion_id"]),
            "labeler": "alice",
            "kind": "age",
            "polarity": "exclusion",
            "slots": {"conditions": ["psoriasis"]},
            "negated": True,
            "notes": "looks wrong",
        }
    ]
    assert summary["coverage"] == pytest.approx(1 / len(rows))
    assert summary["exported_rows"] == len(rows)


def test_import_blank_label_fields_mean_parser_was_right(tmp_path):
    out, rows = labeled_export(tmp_path)
    write_csv(out / "export.csv", rows)
    summary = import_labels.import_csv(out / "export.csv", out)
    assert summary["imported"] == 1
    label = list(iter_jsonl_zst(out / LABELS_FILE))[0]
    assert label["kind"] is None
    assert label["slots"] is None
    assert label["negated"] is None


def test_import_reimport_replaces_the_same_labeler(tmp_path):
    out, rows = labeled_export(tmp_path)
    rows[0]["label_kind"] = "age"
    write_csv(out / "export.csv", rows)
    import_labels.import_csv(out / "export.csv", out)
    rows[0]["label_kind"] = "condition"
    write_csv(out / "export.csv", rows)
    import_labels.import_csv(out / "export.csv", out)
    labels = list(iter_jsonl_zst(out / LABELS_FILE))
    assert len(labels) == 1
    assert labels[0]["kind"] == "condition"


def test_import_keeps_two_labelers_of_the_same_row(tmp_path):
    out, rows = labeled_export(tmp_path)
    rows[0]["label_kind"] = "age"
    write_csv(out / "export.csv", rows)
    import_labels.import_csv(out / "export.csv", out)
    rows[0]["labeler"] = "bob"
    rows[0]["label_kind"] = "age"
    write_csv(out / "export.csv", rows)
    summary = import_labels.import_csv(out / "export.csv", out)
    assert summary["labels_total"] == 2
    assert summary["double_labeled_rows"] == 1


def test_import_rejects_a_csv_without_labeled_rows(tmp_path):
    out, rows = labeled_export(tmp_path)
    for row in rows:
        row["labeler"] = ""
    write_csv(out / "export.csv", rows)
    with pytest.raises(LabelingError, match="no labeled rows"):
        import_labels.import_csv(out / "export.csv", out)


@pytest.mark.parametrize(
    ("column", "value", "match"),
    [
        ("label_kind", "diagnosis", "unknown label_kind"),
        ("label_kind", "MERGE_UP", "unknown label_kind"),
        ("label_polarity", "maybe", "unknown label_polarity"),
        ("label_slots_json", "{oops", "not valid JSON"),
        ("label_slots_json", '{"meds": []}', "unknown slot keys"),
        ("label_slots_json", '{"conditions": "psoriasis"}', "list of strings"),
        ("label_slots_json", '{"lab": {"name": "x"}}', "lab must be null"),
        (
            "label_slots_json",
            '{"lab": {"name": "x", "comparator": "~", "threshold": 1, "unit": "u"}}',
            "comparator",
        ),
        ("label_negated", "perhaps", "expected true/false"),
        ("labeler", "", "without a labeler"),
        ("trial_nct", "NCT99999999", "was not exported"),
    ],
)
def test_import_rejects_invalid_rows(tmp_path, column, value, match):
    out, rows = labeled_export(tmp_path)
    rows[0]["label_kind"] = "age"
    rows[0][column] = value
    write_csv(out / "export.csv", rows)
    with pytest.raises(LabelingError, match=match):
        import_labels.import_csv(out / "export.csv", out)


def test_import_rejects_duplicate_label_rows(tmp_path):
    out, rows = labeled_export(tmp_path)
    rows.append(dict(rows[0]))
    write_csv(out / "export.csv", rows)
    with pytest.raises(LabelingError, match="duplicate label"):
        import_labels.import_csv(out / "export.csv", out)


def test_import_reports_every_bad_row_at_once(tmp_path):
    out, rows = labeled_export(tmp_path)
    rows[0]["label_kind"] = "nonsense"
    rows[1]["labeler"] = "bob"
    rows[1]["label_polarity"] = "sideways"
    write_csv(out / "export.csv", rows)
    with pytest.raises(LabelingError) as raised:
        import_labels.import_csv(out / "export.csv", out)
    assert "unknown label_kind" in str(raised.value)
    assert "unknown label_polarity" in str(raised.value)


# ---------------------------------------------------------------------------
# Cohen's kappa
# ---------------------------------------------------------------------------


def test_kappa_perfect_agreement_is_one():
    assert import_labels.cohens_kappa(["a", "b", "a", "b"], ["a", "b", "a", "b"]) == 1.0


def test_kappa_chance_agreement_is_zero():
    # po = 2/4 = .5; both raters use a and b half the time -> pe = .5; kappa = 0.
    assert import_labels.cohens_kappa(["a", "a", "b", "b"], ["a", "b", "a", "b"]) == 0.0


def test_kappa_hand_computed():
    # po = 3/4 = .75; left = (.75 a, .25 b), right = (.5 a, .5 b)
    # pe = .75*.5 + .25*.5 = .5; kappa = (.75 - .5) / .5 = .5
    assert import_labels.cohens_kappa(["a", "a", "a", "b"], ["a", "a", "b", "b"]) == 0.5


def test_kappa_systematic_disagreement_is_negative():
    # po = 0; pe = .5; kappa = -1
    assert import_labels.cohens_kappa(["a", "a", "b", "b"], ["b", "b", "a", "a"]) == -1.0


def test_kappa_single_category_convention():
    # pe = 1 makes kappa undefined; both raters said the same thing -> 1.0
    assert import_labels.cohens_kappa(["a", "a"], ["a", "a"]) == 1.0


def test_kappa_empty_is_none():
    assert import_labels.cohens_kappa([], []) is None


def test_kappa_of_merged_labels_per_field(tmp_path):
    out, rows = labeled_export(tmp_path)
    for row in rows[:2]:
        row["labeler"] = "alice"
        row["label_kind"] = "age"
    write_csv(out / "export.csv", rows)
    import_labels.import_csv(out / "export.csv", out)
    # The second labeler re-labels the same two rows with the same kind.
    for row in rows[:2]:
        row["labeler"] = "bob"
    write_csv(out / "export.csv", rows)
    summary = import_labels.import_csv(out / "export.csv", out)
    assert summary["double_labeled_rows"] == 2
    assert summary["kappa"]["kind"]["pairs"] == 2
    assert summary["kappa"]["kind"]["kappa"] == 1.0
    # No polarity corrections at all: one category, perfect agreement by convention.
    assert summary["kappa"]["polarity"]["kappa"] == 1.0


# ---------------------------------------------------------------------------
# Evaluate: hand-computed metrics
# ---------------------------------------------------------------------------


def rule(cid: int, **kwargs) -> dict:
    return criterion(cid=cid, **kwargs)


def label(cid: int, labeler: str = "alice", **kwargs) -> dict:
    record = {
        "trial_nct": TRIAL,
        "criterion_id": cid,
        "labeler": labeler,
        "kind": None,
        "polarity": None,
        "slots": None,
        "negated": None,
        "notes": "",
    }
    record.update(kwargs)
    return record


def test_evaluate_kind_f1_hand_computed():
    rules = {
        (TRIAL, 0): rule(0, kind="age"),
        (TRIAL, 1): rule(1, kind="age"),
        (TRIAL, 2): rule(2, kind="lab_value"),
        (TRIAL, 3): rule(3, kind="other"),
    }
    labels = [
        label(0, kind="age"),  # age: tp
        label(1, kind="condition"),  # age: fp, condition: fn
        label(2),  # lab_value: tp (blank = parser)
        label(3, kind="lab_value"),  # other: fp, lab_value: fn
    ]
    report = evaluate.compute_report(rules, labels)
    kind = report["kind"]
    # age: tp 1, fp 1, fn 0 -> P .5, R 1, F1 2*.5*1/1.5 = 2/3
    assert kind["per_kind"]["age"]["precision"] == pytest.approx(0.5)
    assert kind["per_kind"]["age"]["recall"] == pytest.approx(1.0)
    assert kind["per_kind"]["age"]["f1"] == pytest.approx(2 / 3)
    # condition: tp 0, fp 0, fn 1 -> all zero
    assert kind["per_kind"]["condition"]["f1"] == 0.0
    # lab_value: tp 1, fp 0, fn 1 -> P 1, R .5, F1 2/3
    assert kind["per_kind"]["lab_value"]["f1"] == pytest.approx(2 / 3)
    # other has no gold support -> not in the macro average
    assert "other" not in {name for name, stats in kind["per_kind"].items() if stats["support"]}
    # macro over age, condition, lab_value = (2/3 + 0 + 2/3) / 3
    assert kind["macro_f1"] == pytest.approx((2 / 3 + 0 + 2 / 3) / 3)
    assert kind["accuracy"] == pytest.approx(0.5)
    assert kind["evaluated"] == 4


def test_evaluate_segmentation_accuracy_hand_computed():
    rules = {(TRIAL, cid): rule(cid, kind="age") for cid in range(3)}
    labels = [
        label(0),  # ok
        label(1, kind="split"),  # segmentation error
        label(2, kind="age"),  # ok (explicitly the parser kind)
    ]
    report = evaluate.compute_report(rules, labels)
    # 2 of 3 boundaries are correct.
    assert report["segmentation"]["accuracy"] == pytest.approx(2 / 3)
    assert report["segmentation"]["errors"][0]["criterion_id"] == 1
    # The split row is skipped by the type metric.
    assert report["kind"]["evaluated"] == 2


def test_evaluate_condition_and_drug_precision_recall_hand_computed():
    rules = {
        (TRIAL, 0): rule(0, conditions=("psoriasis",)),
        (TRIAL, 1): rule(1, conditions=("psoriasis", "eczema")),
        (TRIAL, 2): rule(2),
    }
    labels = [
        label(0),  # tp 1
        label(1, slots={"conditions": ["psoriasis"]}),  # tp 1, fp 1
        label(2, slots={"conditions": ["lupus"]}),  # fn 1
    ]
    report = evaluate.compute_report(rules, labels)
    conditions = report["slots"]["conditions"]
    assert (conditions["tp"], conditions["fp"], conditions["fn"]) == (2, 1, 1)
    assert conditions["precision"] == pytest.approx(2 / 3)
    assert conditions["recall"] == pytest.approx(2 / 3)


def test_evaluate_lab_mismatch_counts_fp_and_fn():
    lab = {"name": "hemoglobin", "comparator": "<", "threshold": 10.0, "unit": "g/dL"}
    rules = {
        (TRIAL, 0): rule(0, kind="lab_value", lab=lab),
        (TRIAL, 1): rule(1, kind="lab_value", lab=lab),
    }
    labels = [
        label(0, slots={"lab": {**lab, "threshold": 12.0}}),
        label(1),
    ]
    report = evaluate.compute_report(rules, labels)
    stats = report["slots"]["lab"]
    assert (stats["tp"], stats["fp"], stats["fn"]) == (1, 1, 1)
    # c0: name/comparator/unit matched, threshold did not; c1: every field matched.
    assert stats["subfield_accuracy"] == {
        "name": 1.0,
        "comparator": 1.0,
        "threshold": 0.5,
        "unit": 1.0,
    }


def test_evaluate_time_window_missed_is_a_false_negative():
    rules = {(TRIAL, 0): rule(0), (TRIAL, 1): rule(1, time_window="within 6 months")}
    labels = [label(0, slots={"time_window": "within 6 months"}), label(1)]
    report = evaluate.compute_report(rules, labels)
    stats = report["slots"]["time_window"]
    assert (stats["tp"], stats["fp"], stats["fn"]) == (1, 0, 1)
    assert stats["recall"] == pytest.approx(0.5)


def test_evaluate_negation_accuracy_hand_computed():
    rules = {(TRIAL, 0): rule(0, negated=True), (TRIAL, 1): rule(1)}
    labels = [label(0, negated=False), label(1)]
    report = evaluate.compute_report(rules, labels)
    assert report["negation"] == {"evaluated": 2, "correct": 1, "accuracy": 0.5}


def test_evaluate_calibration_buckets_and_ece_hand_computed():
    rules = {
        (TRIAL, 0): rule(0, kind="age", confidence=1.0),
        (TRIAL, 1): rule(1, kind="age", confidence=1.0),
        (TRIAL, 2): rule(2, kind="age", confidence=1.0),
        (TRIAL, 3): rule(3, confidence=0.3),
    }
    labels = [label(0), label(1), label(2, kind="condition"), label(3, kind="age")]
    report = evaluate.compute_report(rules, labels)
    buckets = {bucket["bucket"]: bucket for bucket in report["calibration"]["buckets"]}
    # high: 3 rows, 2 correct, mean confidence 1.0 -> |2/3 - 1| * 3/4
    assert buckets["high (>=0.8)"]["n"] == 3
    assert buckets["high (>=0.8)"]["accuracy"] == pytest.approx(2 / 3)
    # low: 1 row, 0 correct, mean confidence 0.3 -> |0 - .3| * 1/4
    assert buckets["low (<0.5)"]["accuracy"] == 0.0
    assert report["calibration"]["ece"] == pytest.approx(0.25 + 0.075)


def test_evaluate_disputed_field_is_excluded_and_counted():
    rules = {(TRIAL, 0): rule(0, kind="age")}
    labels = [
        label(0, labeler="alice", kind="condition"),
        label(0, labeler="bob", kind="pregnancy"),
    ]
    report = evaluate.compute_report(rules, labels)
    assert report["disputed"]["kind"] == 1
    assert report["kind"]["evaluated"] == 0
    assert report["segmentation"]["evaluated"] == 0


def test_evaluate_blank_and_explicit_parser_value_agree():
    rules = {(TRIAL, 0): rule(0, kind="age")}
    labels = [
        label(0, labeler="alice"),  # blank = accept the parser
        label(0, labeler="bob", kind="age"),  # same value written out
    ]
    report = evaluate.compute_report(rules, labels)
    assert report["disputed"]["kind"] == 0
    assert report["kind"]["evaluated"] == 1


def test_evaluate_reports_a_criterion_missing_from_the_rules():
    report = evaluate.compute_report({}, [label(0)])
    assert report["missing_in_rules"] == 1
    assert report["labeled_criteria"] == 1


def test_evaluate_writes_markdown_and_json(tmp_path):
    store = make_store(tmp_path, trials=4)
    out = tmp_path / "out"
    export.write_export(store, out, trials=2, seed=1)
    rows = read_csv(out / "export.csv")
    rows[0]["labeler"] = "alice"
    rows[0]["label_kind"] = "age"
    write_csv(out / "export.csv", rows)
    import_labels.import_csv(out / "export.csv", out)
    report = evaluate.run(out / LABELS_FILE, store / "rules.jsonl.zst", out)
    assert (out / "report.md").is_file()
    stored = json.loads((out / "report.json").read_text(encoding="utf-8"))
    assert stored["kind"]["evaluated"] == 1
    assert stored["exported_rows"] == len(rows)
    assert report["coverage"] == pytest.approx(1 / len(rows))
    markdown = (out / "report.md").read_text(encoding="utf-8")
    assert "## Segmentation" in markdown
    assert "## Confidence calibration" in markdown


def test_evaluate_without_labels_raises(tmp_path):
    with pytest.raises(LabelingError, match="no labels"):
        evaluate.run(tmp_path / "missing.jsonl.zst", tmp_path / "rules.jsonl.zst", tmp_path)
