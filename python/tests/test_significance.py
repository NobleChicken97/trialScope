"""Unit tests for paired significance testing (python/eval/significance.py).

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m pytest python/tests/test_significance.py -q

Every hand-computed expectation is written out in the comment above it. The
bootstrap is Monte Carlo, so where a value is not exact under every resample the
test asserts a property (sign, containment, ordering) rather than a hard number.
"""

from __future__ import annotations

import math
from pathlib import Path

import numpy as np
import pytest

from eval import significance
from eval.cli import main

# Small enough to keep the suite fast; the 10k default is for real runs.
RESAMPLES = 2_000


def constant_gap_runs(n_queries: int = 40) -> tuple[dict, dict, dict]:
    """A ranks the relevant doc first; B puts an irrelevant doc ahead of it.

    Per-query nDCG@10 is 1.0 for A and 1/log2(3) for B on *every* query, so the
    paired delta is the same constant for all queries.
    """
    qrels = {f"q{i:03d}": {"d1": 1} for i in range(n_queries)}
    run_a = {qid: {"d1": 1.0} for qid in qrels}
    run_b = {qid: {"x1": 2.0, "d1": 1.0} for qid in qrels}
    return run_a, run_b, qrels


def _ranking(position: int, doc: str = "d1", width: int = 6) -> dict[str, float]:
    """Doc ids at descending scores with ``doc`` at ``position`` (0-based)."""
    docs = [f"f{j}" for j in range(width - 1)]
    docs.insert(position, doc)
    return {name: float(width - rank) for rank, name in enumerate(docs)}


def noisy_runs(n_queries: int = 80) -> tuple[dict, dict, dict]:
    """Two runs whose per-query nDCG@10 varies query by query."""
    qrels: dict[str, dict[str, int]] = {}
    run_a: dict[str, dict[str, float]] = {}
    run_b: dict[str, dict[str, float]] = {}
    for i in range(n_queries):
        qid = f"q{i:03d}"
        qrels[qid] = {"d1": 1, "d2": 1}
        run_a[qid] = _ranking(i % 6)
        run_b[qid] = _ranking((i * 5) % 6)
    return run_a, run_b, qrels


def symmetric_runs(n_queries: int = 40) -> tuple[dict, dict, dict]:
    """A wins half the queries by the same margin B wins the other half.

    The mean delta is exactly 0 while the per-query deltas are not all 0, so
    the interval must contain 0 and the test must not reject.
    """
    qrels = {f"q{i:03d}": {"d1": 1} for i in range(n_queries)}
    run_a: dict[str, dict[str, float]] = {}
    run_b: dict[str, dict[str, float]] = {}
    for i, qid in enumerate(qrels):
        first, second = ("d1", "f2") if i % 2 == 0 else ("f2", "d1")
        run_a[qid] = {first: 2.0, second: 1.0}
        run_b[qid] = {second: 2.0, first: 1.0}
    return run_a, run_b, qrels


# ---------------------------------------------------------------------------
# paired bootstrap
# ---------------------------------------------------------------------------


def test_paired_bootstrap_constant_gap_excludes_zero():
    run_a, run_b, qrels = constant_gap_runs()
    result = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=42
    )
    gap = 1.0 - 1.0 / math.log2(3)  # 0.36907
    assert result["mean_a"] == pytest.approx(1.0)
    assert result["mean_b"] == pytest.approx(1.0 / math.log2(3))
    assert result["delta"] == pytest.approx(gap)
    # The delta is identical on every query, so every resample repeats it.
    assert result["ci_low"] == pytest.approx(gap)
    assert result["ci_high"] == pytest.approx(gap)
    assert result["ci_low"] > 0.0
    # Add-one correction: the smallest attainable two-sided p is 2/(B+1).
    assert result["p_value"] == pytest.approx(2.0 / (RESAMPLES + 1))
    assert result["n_queries"] == 40


def test_paired_bootstrap_result_keys():
    run_a, run_b, qrels = noisy_runs(20)
    result = significance.paired_bootstrap(run_a, run_b, qrels, "ndcg@10", n_resamples=200, seed=1)
    required = {"mean_a", "mean_b", "delta", "ci_low", "ci_high", "p_value", "n_queries"}
    assert required <= set(result)
    assert result["delta"] == pytest.approx(result["mean_a"] - result["mean_b"])
    assert result["ci_low"] <= result["delta"] <= result["ci_high"]


def test_paired_bootstrap_identical_runs_is_null():
    run_a, _, qrels = constant_gap_runs()
    result = significance.paired_bootstrap(
        run_a, run_a, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=42
    )
    assert result["delta"] == 0.0
    assert result["ci_low"] == 0.0
    assert result["ci_high"] == 0.0
    assert result["ci_low"] <= 0.0 <= result["ci_high"]
    assert result["p_value"] == 1.0


def test_paired_bootstrap_symmetric_gap_contains_zero():
    run_a, run_b, qrels = symmetric_runs()
    result = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=42
    )
    assert result["delta"] == pytest.approx(0.0, abs=1e-12)
    assert result["ci_low"] < 0.0 < result["ci_high"]
    assert result["p_value"] > 0.5


def test_paired_bootstrap_same_seed_is_exact():
    run_a, run_b, qrels = noisy_runs()
    first = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=7
    )
    second = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=7
    )
    assert first == second


def test_paired_bootstrap_different_seed_is_stable():
    run_a, run_b, qrels = noisy_runs()
    first = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=7
    )
    second = significance.paired_bootstrap(
        run_a, run_b, qrels, "ndcg@10", n_resamples=RESAMPLES, seed=8
    )
    # The point estimate is seed-free; only the Monte Carlo interval moves.
    assert first["delta"] == second["delta"]
    assert abs(first["ci_low"] - second["ci_low"]) < 0.02
    assert abs(first["ci_high"] - second["ci_high"]) < 0.02
    assert abs(first["p_value"] - second["p_value"]) < 0.02


def test_bootstrap_ci_coverage_on_synthetic_normal():
    """A 95% query bootstrap interval should cover the true mean ~95% of the time."""
    rng = np.random.default_rng(2024)
    trials, n, resamples = 300, 100, 500
    covered = 0
    for trial in range(trials):
        sample = rng.normal(loc=0.0, scale=1.0, size=n)
        interval = significance.bootstrap_ci(sample, n_resamples=resamples, seed=trial)
        assert interval["mean"] == pytest.approx(sample.mean())
        assert interval["n_queries"] == n
        covered += interval["ci_low"] <= 0.0 <= interval["ci_high"]
    coverage = covered / trials
    # 300 trials: binomial sd is ~1.3%, so this band is ~4 sd wide. The seed is
    # fixed, so the assertion is deterministic.
    assert 0.90 <= coverage <= 0.98, f"coverage {coverage:.3f} outside [0.90, 0.98]"


def test_bootstrap_ci_rejects_empty_and_non_finite():
    with pytest.raises(ValueError):
        significance.bootstrap_ci([])
    with pytest.raises(ValueError):
        significance.bootstrap_ci([0.1, float("nan")])
    with pytest.raises(ValueError):
        significance.bootstrap_ci([0.1, 0.2], confidence=1.5)


# ---------------------------------------------------------------------------
# permutation test
# ---------------------------------------------------------------------------


def test_permutation_test_constant_gap_is_significant():
    run_a, run_b, qrels = constant_gap_runs()
    p_value = significance.permutation_test(
        run_a, run_b, qrels, "ndcg@10", n_permutations=RESAMPLES, seed=42
    )
    # Every query moves the same way: only the all-plus sign pattern of 2^40
    # reaches the observed mean, which no permutation of 2000 finds.
    assert p_value == pytest.approx(1.0 / (RESAMPLES + 1))


def test_permutation_test_identical_runs_is_one():
    run_a, _, qrels = constant_gap_runs()
    assert (
        significance.permutation_test(run_a, run_a, qrels, "ndcg@10", n_permutations=500, seed=42)
        == 1.0
    )


def test_permutation_test_symmetric_gap_does_not_reject():
    run_a, run_b, qrels = symmetric_runs()
    p_value = significance.permutation_test(
        run_a, run_b, qrels, "ndcg@10", n_permutations=RESAMPLES, seed=42
    )
    assert 0.5 < p_value <= 1.0


def test_permutation_test_deterministic():
    run_a, run_b, qrels = noisy_runs()
    first = significance.permutation_test(
        run_a, run_b, qrels, "ndcg@10", n_permutations=500, seed=3
    )
    second = significance.permutation_test(
        run_a, run_b, qrels, "ndcg@10", n_permutations=500, seed=3
    )
    assert first == second


# ---------------------------------------------------------------------------
# multiplicity correction
# ---------------------------------------------------------------------------


def test_holm_bonferroni_hand_computed():
    # m = 5. Ascending: 0.01, 0.02, 0.03, 0.04, 0.05.
    # adjusted = max so far of (5, 4, 3, 2, 1) * p:
    #   0.05, 0.08, 0.09, max(0.09, 0.08), max(0.09, 0.05) = 0.05, 0.08, 0.09, 0.09, 0.09
    assert significance.holm_bonferroni([0.01, 0.02, 0.03, 0.04, 0.05]) == pytest.approx(
        [0.05, 0.08, 0.09, 0.09, 0.09]
    )


def test_holm_bonferroni_preserves_input_order():
    # Same five p-values shuffled; each keeps its own adjusted value.
    assert significance.holm_bonferroni([0.04, 0.01, 0.03, 0.02, 0.05]) == pytest.approx(
        [0.09, 0.05, 0.09, 0.08, 0.09]
    )


def test_holm_bonferroni_properties():
    p_values = [0.001, 0.02, 0.02, 0.3, 0.9]
    adjusted = significance.holm_bonferroni(p_values)
    assert adjusted == sorted(adjusted) or all(
        a >= p for a, p in zip(sorted(adjusted), sorted(p_values), strict=True)
    )
    assert all(p <= a <= 1.0 for p, a in zip(p_values, adjusted, strict=True))
    # Holm is never less conservative than plain Bonferroni on the smallest p.
    assert adjusted[0] == pytest.approx(5 * 0.001)


def test_benjamini_hochberg_hand_computed():
    # First five p-values of the Benjamini-Hochberg (1995) example, m = 5.
    # q_i = min_{j >= i} (m/j) p_j over ascending p:
    #   i=1: 5*0.001=0.005; i=2: 2.5*0.008=0.02; i>=3: <= 0.042 capped by the
    #   largest 1*0.042=0.042.
    assert significance.benjamini_hochberg([0.001, 0.008, 0.039, 0.041, 0.042]) == pytest.approx(
        [0.005, 0.02, 0.042, 0.042, 0.042]
    )


def test_benjamini_hochberg_flat_example():
    # All five reject at 0.05 with BH: adjusted values are exactly 5p/rank set
    # by the last step, 1 * 0.05 = 0.05.
    assert significance.benjamini_hochberg([0.01, 0.02, 0.03, 0.04, 0.05]) == pytest.approx(
        [0.05, 0.05, 0.05, 0.05, 0.05]
    )


def test_benjamini_hochberg_preserves_input_order():
    assert significance.benjamini_hochberg([0.04, 0.001, 0.042, 0.008, 0.039]) == pytest.approx(
        [0.042, 0.005, 0.042, 0.02, 0.042]
    )


def test_multiplicity_validates_and_handles_empty():
    assert significance.holm_bonferroni([]) == []
    assert significance.benjamini_hochberg([]) == []
    for bad in ([-0.01], [1.2], [float("nan")], [float("inf")]):
        with pytest.raises(ValueError):
            significance.holm_bonferroni(bad)
        with pytest.raises(ValueError):
            significance.benjamini_hochberg(bad)


# ---------------------------------------------------------------------------
# effect size
# ---------------------------------------------------------------------------


def test_effect_size_hand_computed():
    # deltas 0.1, 0.2, 0.3, 0.4: mean 0.25, deviations +/-0.05, +/-0.15,
    # sum of squares 0.05, sample variance 0.05/3 = 0.0166667, sd 0.129099.
    # d_z = 0.25 / 0.129099 = 1.93649.
    expected = 0.25 / math.sqrt(0.05 / 3)
    assert significance.effect_size([0.1, 0.2, 0.3, 0.4]) == pytest.approx(expected)
    assert expected == pytest.approx(1.9365, abs=1e-4)


def test_effect_size_negative_and_degenerate():
    # Flipping every sign flips d_z and leaves its magnitude alone.
    assert significance.effect_size([-0.1, -0.2, -0.3, -0.4]) == pytest.approx(-1.9365, abs=1e-4)
    assert significance.effect_size([0.0, 0.0, 0.0]) == 0.0
    assert significance.effect_size([0.2, 0.2, 0.2]) == math.inf
    with pytest.raises(ValueError):
        significance.effect_size([0.5])


# ---------------------------------------------------------------------------
# formatting
# ---------------------------------------------------------------------------


def test_format_estimate_matches_documented_shape():
    assert (
        significance.format_estimate(0.3091, 0.295, 0.323, 0.04) == "0.3091 [0.295, 0.323] (p=0.04)"
    )
    assert significance.format_estimate(0.3091) == "0.3091"
    assert (
        significance.format_estimate(-0.0127, -0.021, -0.004, 0.0002)
        == "-0.0127 [-0.021, -0.004] (p<0.001)"
    )


def test_format_comparison_table():
    row = {
        "metric": "ndcg@10",
        "mean_a": 0.3091,
        "mean_b": 0.3218,
        "delta": -0.0127,
        "ci_low": -0.021,
        "ci_high": -0.004,
        "ci_a_low": 0.295,
        "ci_a_high": 0.323,
        "ci_b_low": 0.306,
        "ci_b_high": 0.337,
        "p_value": 0.04,
        "p_permutation": 0.041,
    }
    table = significance.format_comparison_table([row])
    lines = table.splitlines()
    assert lines[0].startswith("| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] |")
    assert "p permutation" in lines[0]
    assert lines[1] == "| --- | --- | --- | --- | --- |"
    assert "| ndcg@10 | 0.3091 [0.295, 0.323] | 0.3218 [0.306, 0.337] |" in lines[2]
    assert "-0.0127 [-0.021, -0.004] (p=0.04)" in lines[2]
    assert lines[2].rstrip().endswith("| 0.041 |")


def test_format_comparison_table_without_marginal_intervals():
    row = {
        "metric": "mrr@10",
        "mean_a": 0.5,
        "mean_b": 0.4,
        "delta": 0.1,
        "ci_low": 0.05,
        "ci_high": 0.15,
        "p_value": 0.01,
    }
    table = significance.format_comparison_table([row])
    assert "| mrr@10 | 0.5000 | 0.4000 | 0.1000 [0.050, 0.150] (p=0.01) |" in table
    assert "p permutation" not in table


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def write_run(path: Path, run: dict[str, dict[str, float]]) -> Path:
    lines = []
    for qid, docs in run.items():
        for rank, (doc_id, score) in enumerate(docs.items(), start=1):
            lines.append(f"{qid} Q0 {doc_id} {rank} {score:.6f} test")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def write_qrels(path: Path, qrels: dict[str, dict[str, int]]) -> Path:
    lines = []
    for qid, docs in qrels.items():
        for doc_id, grade in docs.items():
            lines.append(f"{qid} 0 {doc_id} {grade}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def test_cli_significance_produces_table(tmp_path, capsys):
    run_a, run_b, qrels = constant_gap_runs(n_queries=12)
    run_path = write_run(tmp_path / "a.run", run_a)
    baseline_path = write_run(tmp_path / "b.run", run_b)
    qrels_path = write_qrels(tmp_path / "qrels.trec", qrels)
    exit_code = main(
        [
            "--run",
            str(run_path),
            "--baseline",
            str(baseline_path),
            "--qrels",
            str(qrels_path),
            "--metrics",
            "ndcg@10",
            "--significance",
        ]
    )
    assert exit_code == 0
    out = capsys.readouterr().out
    # The old output is still there, followed by the markdown table.
    assert "ndcg@10\t1.0000" in out
    assert "queries judged: 12" in out
    assert "| Metric | A (95% CI) | B (95% CI) | Delta (A-B) [95% CI] |" in out
    assert "| ndcg@10 | 1.0000 [1.000, 1.000] | 0.6309 [0.631, 0.631] |" in out
    assert "(p<0.001)" in out
    assert "# effect size (Cohen's d_z): ndcg@10 inf" in out


def test_cli_without_significance_is_unchanged(tmp_path, capsys):
    run_a, run_b, qrels = constant_gap_runs(n_queries=12)
    run_path = write_run(tmp_path / "a.run", run_a)
    qrels_path = write_qrels(tmp_path / "qrels.trec", qrels)
    exit_code = main(["--run", str(run_path), "--qrels", str(qrels_path)])
    assert exit_code == 0
    out = capsys.readouterr().out
    assert out == "ndcg@10\t1.0000\nqueries judged: 12, skipped (run only, no qrels): 0\n"


def test_cli_single_run_significance(tmp_path, capsys):
    run_a, _, qrels = constant_gap_runs(n_queries=12)
    run_path = write_run(tmp_path / "a.run", run_a)
    qrels_path = write_qrels(tmp_path / "qrels.trec", qrels)
    assert main(["--run", str(run_path), "--qrels", str(qrels_path), "--significance"]) == 0
    out = capsys.readouterr().out
    assert "| Metric | Mean (95% CI) | Judged queries |" in out
    assert "| ndcg@10 | 1.0000 [1.000, 1.000] | 12 |" in out


def test_cli_baseline_requires_significance(tmp_path):
    with pytest.raises(SystemExit):
        main(
            [
                "--run",
                str(tmp_path / "a.run"),
                "--baseline",
                str(tmp_path / "b.run"),
                "--qrels",
                str(tmp_path / "qrels.trec"),
            ]
        )


def test_cli_rejects_unknown_metric_with_significance(tmp_path):
    run_a, _, qrels = constant_gap_runs(n_queries=5)
    run_path = write_run(tmp_path / "a.run", run_a)
    qrels_path = write_qrels(tmp_path / "qrels.trec", qrels)
    with pytest.raises(SystemExit):
        main(
            [
                "--run",
                str(run_path),
                "--qrels",
                str(qrels_path),
                "--metrics",
                "ndcg",
                "--significance",
            ]
        )
