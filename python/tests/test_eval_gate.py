"""Tests for the release gate (scripts/eval_gate.py).

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_eval_gate.py -q
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "eval_gate.py"
spec = importlib.util.spec_from_file_location("eval_gate", SCRIPT)
assert spec is not None and spec.loader is not None
eval_gate = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = eval_gate
spec.loader.exec_module(eval_gate)

BASELINE = {"nfcorpus": {"ndcg@10": 0.3470}, "scifact": {"ndcg@10": 0.9324}}
THRESHOLDS = {
    "relevance": {"metric": "ndcg@10", "max_relative_drop": 0.02},
    "eligibility": {"type_f1_min": 0.6, "slot_f1_min": 0.5},
}
PASSING_METRICS = {
    "nfcorpus": {"ndcg@10": 0.3470},
    "scifact": {"ndcg@10": 0.9324},
}
PASSING_ELIGIBILITY = {"type_f1": 0.7, "slot_f1": 0.6}


def write_json(path: Path, value: object) -> Path:
    path.write_text(json.dumps(value), encoding="utf-8")
    return path


def run_gate(
    tmp_path: Path,
    metrics: Path,
    *,
    eligibility: Path | None = None,
) -> int:
    baseline_path = write_json(tmp_path / "baseline.json", BASELINE)
    thresholds_path = write_json(tmp_path / "thresholds.json", THRESHOLDS)
    argv = [
        "--metrics",
        str(metrics),
        "--baseline",
        str(baseline_path),
        "--thresholds",
        str(thresholds_path),
    ]
    if eligibility is not None:
        argv += ["--eligibility", str(eligibility)]
    return eval_gate.main(argv)


def test_complete_metrics_and_eligibility_pass(tmp_path):
    metrics = write_json(tmp_path / "metrics.json", PASSING_METRICS)
    eligibility = write_json(tmp_path / "eligibility.json", PASSING_ELIGIBILITY)
    assert run_gate(tmp_path, metrics, eligibility=eligibility) == 0


def test_metrics_directory_with_auto_eligibility_passes(tmp_path):
    metrics_dir = tmp_path / "metrics"
    metrics_dir.mkdir()
    (metrics_dir / "nfcorpus.txt").write_text("ndcg@10\t0.3470\n", encoding="utf-8")
    (metrics_dir / "scifact.txt").write_text("ndcg@10\t0.9324\n", encoding="utf-8")
    (metrics_dir / "eligibility.json").write_text(json.dumps(PASSING_ELIGIBILITY), encoding="utf-8")
    assert run_gate(tmp_path, metrics_dir) == 0


def test_omitted_eligibility_still_skips(tmp_path):
    metrics = write_json(tmp_path / "metrics.json", PASSING_METRICS)
    assert run_gate(tmp_path, metrics) == 0


def test_empty_metrics_directory_fails(tmp_path):
    metrics_dir = tmp_path / "metrics"
    metrics_dir.mkdir()
    eligibility = write_json(tmp_path / "eligibility.json", PASSING_ELIGIBILITY)
    assert run_gate(tmp_path, metrics_dir, eligibility=eligibility) == 1


def test_empty_metrics_json_fails(tmp_path):
    metrics = write_json(tmp_path / "metrics.json", {})
    eligibility = write_json(tmp_path / "eligibility.json", PASSING_ELIGIBILITY)
    assert run_gate(tmp_path, metrics, eligibility=eligibility) == 1


def test_renamed_collection_fails(tmp_path):
    metrics_dir = tmp_path / "metrics"
    metrics_dir.mkdir()
    (metrics_dir / "nfcorpus2.txt").write_text("ndcg@10\t0.3470\n", encoding="utf-8")
    (metrics_dir / "scifact.txt").write_text("ndcg@10\t0.9324\n", encoding="utf-8")
    eligibility = write_json(tmp_path / "eligibility.json", PASSING_ELIGIBILITY)
    assert run_gate(tmp_path, metrics_dir, eligibility=eligibility) == 1


def test_missing_ndcg_fails(tmp_path):
    metrics = write_json(
        tmp_path / "metrics.json",
        {
            "nfcorpus": {"map@10": 0.30},
            "scifact": {"ndcg@10": 0.9324},
        },
    )
    eligibility = write_json(tmp_path / "eligibility.json", PASSING_ELIGIBILITY)
    assert run_gate(tmp_path, metrics, eligibility=eligibility) == 1


@pytest.mark.parametrize(
    "payload",
    [
        {"type_f1": 0.7},
        {"slot_f1": 0.6},
        {},
    ],
)
def test_eligibility_missing_metric_fails(tmp_path, payload):
    metrics = write_json(tmp_path / "metrics.json", PASSING_METRICS)
    eligibility = write_json(tmp_path / "eligibility.json", payload)
    assert run_gate(tmp_path, metrics, eligibility=eligibility) == 1


def test_eligibility_below_floor_still_fails(tmp_path):
    metrics = write_json(tmp_path / "metrics.json", PASSING_METRICS)
    eligibility = write_json(tmp_path / "eligibility.json", {"type_f1": 0.7, "slot_f1": 0.1})
    assert run_gate(tmp_path, metrics, eligibility=eligibility) == 1
