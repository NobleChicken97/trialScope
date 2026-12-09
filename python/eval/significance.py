"""Paired significance testing for IR evaluation.

The benchmark tables report a mean over queries. This module says whether the
gap between two runs is larger than query-sampling noise, and how wide the
interval around each number is.

The unit of resampling is the **query**, which is the correct unit for IR:
documents inside one query share a ranking and are not independent, so
resampling documents would understate the variance (Carterette 2012,
"Multiple testing in statistical analysis of systems-based information
retrieval evaluation"; Sakai 2016, "Statistical Reform in Information
Retrieval?"). Both runs are scored on the same queries, so the comparison is
on per-query *deltas*; that pairing removes between-query difficulty from the
variance and is why a paired test has far more power than comparing two
independent means.

Statistical assumptions, stated plainly:

* The judged queries are a sample from a population of queries we want to
  generalise to, and they are **exchangeable**: no query is special, and their
  order carries no information. The bootstrap and the sign-flip permutation
  test are only valid under that assumption. A handful of hand-picked queries,
  or a query set whose composition differs between the two runs, breaks it.
  Queries missing from a run score 0, which is the BEIR convention in
  :func:`eval.metrics.evaluate`; it means "this system returned nothing",
  not "no data".
* Per-query metric values are fixed measurements, not draws from a known
  parametric family. The confidence interval is the **percentile bootstrap**
  interval, so no normality assumption is made for the CI or the p-value.
  ``effect_size`` (Cohen's d_z) *is* a normal-theory quantity and is reported
  as a standardised gap, not as a test.
* Queries are independent of one another. This is the same assumption the
  per-query mean already relies on; it is not made worse here.
* The bootstrap p-value counts how often the resampled paired delta crosses
  zero. It is a Monte Carlo estimate with resolution about
  ``2 / (n_resamples + 1)`` and an add-one correction so it is never 0; it is
  not an exact test. The permutation test (sign flip of each delta) is exact
  under the sharp null that no query is affected by the system, and its
  resolution is ``1 / (n_permutations + 1)``.
* Multiplicity: ``holm_bonferroni`` controls the family-wise error rate under
  any dependence between the tests; ``benjamini_hochberg`` controls the false
  discovery rate under independence or positive dependence (PRDS). State which
  one a table used. Adjusted p-values are on the same scale as the inputs: a
  value below 0.05 means "significant after correction".

Everything is deterministic given ``seed``: the same inputs and seed produce
identical numbers.

Pure stdlib plus numpy. Runs and qrels use the same dictionaries as
:mod:`eval.metrics`.
"""

from __future__ import annotations

import math
from collections.abc import Iterable, Sequence

import numpy as np

from eval.metrics import Qrels, Run, evaluate, parse_metric

DEFAULT_RESAMPLES = 10_000
DEFAULT_SEED = 42
# Below this relative sd the paired deltas are indistinguishable from constant
# (floating-point noise), so Cohen's d_z is reported as 0 or infinite.
_ZERO_SD_TOLERANCE = 1e-12


def _as_array(values: Iterable[float]) -> np.ndarray:
    """One-dimensional float array; rejects empty and non-finite input."""
    data = np.asarray(list(values), dtype=float)
    if data.ndim != 1:
        raise ValueError("expected a one-dimensional sequence of numbers")
    if data.size == 0:
        raise ValueError("need at least one value")
    if not np.all(np.isfinite(data)):
        raise ValueError("values must be finite")
    return data


def _check_confidence(confidence: float) -> None:
    if not 0.0 < confidence < 1.0:
        raise ValueError("confidence must be between 0 and 1 (exclusive)")


def _percentile_interval(samples: np.ndarray, confidence: float) -> tuple[float, float]:
    """Two-sided percentile interval of ``samples``."""
    _check_confidence(confidence)
    alpha = 1.0 - confidence
    low, high = np.percentile(samples, [100.0 * alpha / 2.0, 100.0 * (1.0 - alpha / 2.0)])
    return float(low), float(high)


def _resample_means(data: np.ndarray, n_resamples: int, seed: int, chunk: int = 1000) -> np.ndarray:
    """Mean of ``n_resamples`` bootstrap resamples of ``data`` (with replacement).

    Resampling is chunked so a 10k-resample bootstrap over a few thousand
    queries does not allocate an n_resamples x n_queries index matrix.
    """
    if n_resamples < 1:
        raise ValueError("n_resamples must be at least 1")
    rng = np.random.default_rng(seed)
    n = data.size
    means = np.empty(n_resamples, dtype=float)
    for start in range(0, n_resamples, chunk):
        size = min(chunk, n_resamples - start)
        indices = rng.integers(0, n, size=(size, n))
        means[start : start + size] = data[indices].mean(axis=1)
    return means


def bootstrap_ci(
    values: Iterable[float],
    n_resamples: int = DEFAULT_RESAMPLES,
    seed: int = DEFAULT_SEED,
    confidence: float = 0.95,
) -> dict[str, float | int]:
    """Percentile bootstrap confidence interval for the mean of ``values``.

    Used for a single system's metric: the sample is its per-query scores.
    Deterministic given ``seed``.
    """
    data = _as_array(values)
    means = _resample_means(data, n_resamples, seed)
    low, high = _percentile_interval(means, confidence)
    return {
        "mean": float(data.mean()),
        "ci_low": low,
        "ci_high": high,
        "n_queries": int(data.size),
        "n_resamples": int(n_resamples),
        "confidence": confidence,
    }


def _aligned_scores(
    run_a: Run, run_b: Run, qrels: Qrels, metric: str
) -> tuple[list[str], np.ndarray, np.ndarray]:
    """Per-query scores for both runs on the same judged queries, in order.

    Both runs are scored against the whole qrels by ``evaluate``, which walks
    ``sorted(qrels)``, so the two arrays are paired query by query and a query
    that one run misses scores 0 for that run.
    """
    parse_metric(metric)  # validate the spec before doing any work
    qids = sorted(qrels)
    if not qids:
        raise ValueError("qrels has no judged queries to compare")
    scores_a = per_query_scores(run_a, qrels, metric)
    scores_b = per_query_scores(run_b, qrels, metric)
    a = np.array([scores_a[qid] for qid in qids], dtype=float)
    b = np.array([scores_b[qid] for qid in qids], dtype=float)
    return qids, a, b


def per_query_scores(run: Run, qrels: Qrels, metric: str = "ndcg@10") -> dict[str, float]:
    """``{query_id: score}`` for every judged query; a missing query scores 0.

    The same convention as :func:`eval.metrics.evaluate`: the mean of these
    values is the reported mean.
    """
    parse_metric(metric)
    return {
        qid: float(scores[metric])
        for qid, scores in evaluate(run, qrels, [metric]).per_query.items()
    }


def per_query_deltas(
    run_a: Run, run_b: Run, qrels: Qrels, metric: str = "ndcg@10"
) -> dict[str, float]:
    """``{query_id: score_a - score_b}`` over every judged query."""
    qids, scores_a, scores_b = _aligned_scores(run_a, run_b, qrels, metric)
    return {qid: float(a - b) for qid, a, b in zip(qids, scores_a, scores_b, strict=True)}


def paired_bootstrap(
    run_a: Run,
    run_b: Run,
    qrels: Qrels,
    metric: str = "ndcg@10",
    n_resamples: int = DEFAULT_RESAMPLES,
    seed: int = DEFAULT_SEED,
    confidence: float = 0.95,
) -> dict[str, float | int]:
    """Paired bootstrap over queries: CI and p-value for ``mean_a - mean_b``.

    Each resample draws judged queries with replacement, recomputes both means
    on that resample, and records the difference. The interval is the
    percentile interval of that delta distribution; two-sided p is twice the
    smaller tail mass at zero, with an add-one correction so a 10k bootstrap
    cannot report p = 0. The two systems are scored on the same resample every
    time, so between-query difficulty cancels out of the delta.

    Returns ``mean_a``, ``mean_b``, ``delta`` (on the full query set), the
    delta interval ``ci_low``/``ci_high``, ``p_value`` and ``n_queries``, plus
    the marginal intervals ``ci_a_low``/``ci_a_high``/``ci_b_low``/``ci_b_high``
    from the same resamples.
    """
    if n_resamples < 1:
        raise ValueError("n_resamples must be at least 1")
    _check_confidence(confidence)
    _, scores_a, scores_b = _aligned_scores(run_a, run_b, qrels, metric)
    deltas = scores_a - scores_b

    # One pass of index draws shared by both systems: that sharing is what
    # makes the comparison paired.
    rng = np.random.default_rng(seed)
    n = deltas.size
    boot_a = np.empty(n_resamples, dtype=float)
    boot_b = np.empty(n_resamples, dtype=float)
    boot_delta = np.empty(n_resamples, dtype=float)
    chunk = 1000
    for start in range(0, n_resamples, chunk):
        size = min(chunk, n_resamples - start)
        indices = rng.integers(0, n, size=(size, n))
        mean_a = scores_a[indices].mean(axis=1)
        mean_b = scores_b[indices].mean(axis=1)
        boot_a[start : start + size] = mean_a
        boot_b[start : start + size] = mean_b
        boot_delta[start : start + size] = mean_a - mean_b

    ci_low, ci_high = _percentile_interval(boot_delta, confidence)
    ci_a_low, ci_a_high = _percentile_interval(boot_a, confidence)
    ci_b_low, ci_b_high = _percentile_interval(boot_b, confidence)

    below = int(np.count_nonzero(boot_delta <= 0.0))
    above = int(np.count_nonzero(boot_delta >= 0.0))
    p_value = min(1.0, 2.0 * min(below + 1, above + 1) / (n_resamples + 1))

    return {
        "mean_a": float(scores_a.mean()),
        "mean_b": float(scores_b.mean()),
        "delta": float(deltas.mean()),
        "ci_low": ci_low,
        "ci_high": ci_high,
        "ci_a_low": ci_a_low,
        "ci_a_high": ci_a_high,
        "ci_b_low": ci_b_low,
        "ci_b_high": ci_b_high,
        "p_value": float(p_value),
        "n_queries": int(n),
        "n_resamples": int(n_resamples),
        "confidence": confidence,
    }


def permutation_test(
    run_a: Run,
    run_b: Run,
    qrels: Qrels,
    metric: str = "ndcg@10",
    n_permutations: int = DEFAULT_RESAMPLES,
    seed: int = DEFAULT_SEED,
) -> float:
    """Two-sided sign-flip permutation test on the per-query deltas.

    Under the null that the systems are interchangeable for every query, the
    sign of each paired delta is exchangeable. Each permutation flips a random
    subset of signs and recomputes the mean delta; p is the share of
    permutations whose absolute mean is at least the observed one, with an
    add-one correction. Swapping the two systems per query is the same
    operation on the difference, so this is the paired swap test. Exact under
    the sharp null; resolution ``1 / (n_permutations + 1)``.
    """
    _, scores_a, scores_b = _aligned_scores(run_a, run_b, qrels, metric)
    deltas = scores_a - scores_b
    if n_permutations < 1:
        raise ValueError("n_permutations must be at least 1")
    observed = abs(float(deltas.mean()))
    rng = np.random.default_rng(seed)
    n = deltas.size
    extreme = 0
    chunk = 1000
    tolerance = 1e-12
    for start in range(0, n_permutations, chunk):
        size = min(chunk, n_permutations - start)
        signs = rng.integers(0, 2, size=(size, n)) * 2 - 1  # -1 or +1 per query
        stats = np.abs((signs * deltas).mean(axis=1))
        extreme += int(np.count_nonzero(stats >= observed - tolerance))
    return float((extreme + 1) / (n_permutations + 1))


def effect_size(deltas: Iterable[float]) -> float:
    """Cohen's d_z for paired data: ``mean(delta) / sd(delta, ddof=1)``.

    Standardised gap, not a test: it says how large the per-query difference
    is in units of its own spread. When every delta is identical the standard
    deviation is 0; the function returns 0 for an all-zero difference and an
    infinity with the sign of the mean otherwise.
    """
    data = _as_array(deltas)
    if data.size < 2:
        raise ValueError("effect_size needs at least two paired deltas")
    mean = float(data.mean())
    sd = float(data.std(ddof=1))
    # Identical deltas leave a rounding-level sd (0.2 is not exactly
    # representable), so treat sd as 0 below a tolerance relative to the mean.
    if sd <= _ZERO_SD_TOLERANCE * max(1.0, abs(mean)):
        return 0.0 if mean == 0.0 else math.copysign(math.inf, mean)
    return mean / sd


def _validate_p_values(p_values: Sequence[float]) -> list[float]:
    values = [float(p) for p in p_values]
    for p in values:
        if not math.isfinite(p) or not 0.0 <= p <= 1.0:
            raise ValueError(f"p-values must be finite and in [0, 1]; got {p!r}")
    return values


def holm_bonferroni(p_values: Sequence[float]) -> list[float]:
    """Holm step-down adjusted p-values, in the input order.

    ``p_adj_(i) = max_{j <= i} min(1, (m - j + 1) * p_(j))`` over the ascending
    p-values, which controls the family-wise error rate under any dependence
    and is uniformly at least as powerful as plain Bonferroni.
    """
    values = _validate_p_values(p_values)
    m = len(values)
    if m == 0:
        return []
    order = np.argsort(values, kind="stable")
    adjusted = np.empty(m, dtype=float)
    running = 0.0
    for rank, index in enumerate(order, start=1):
        running = max(running, min(1.0, (m - rank + 1) * values[index]))
        adjusted[index] = running
    return [float(value) for value in adjusted]


def benjamini_hochberg(p_values: Sequence[float]) -> list[float]:
    """Benjamini-Hochberg step-up adjusted p-values (q-values), input order.

    ``q_(i) = min_{j >= i} min(1, m / j * p_(j))`` over the ascending p-values.
    Controls the false discovery rate under independence or positive
    dependence (PRDS).
    """
    values = _validate_p_values(p_values)
    m = len(values)
    if m == 0:
        return []
    order = np.argsort(values, kind="stable")
    adjusted = np.empty(m, dtype=float)
    running = 1.0
    for rank in range(m, 0, -1):
        index = order[rank - 1]
        running = min(running, min(1.0, m / rank * values[index]))
        adjusted[index] = running
    return [float(value) for value in adjusted]


def _format_p(p_value: float) -> str:
    """p to three significant digits, never rounding a small p to 0.000."""
    if p_value < 0.001:
        return "<0.001"
    return f"{p_value:.3g}"


def format_estimate(
    value: float,
    ci_low: float | None = None,
    ci_high: float | None = None,
    p_value: float | None = None,
    *,
    digits: int = 4,
    ci_digits: int = 3,
) -> str:
    """One metric cell: ``0.3091 [0.295, 0.323] (p=0.04)``.

    The interval and the p-value are both optional, so the same helper formats
    a single-system estimate and a paired delta. The interval is printed to
    ``ci_digits`` (3 by default) because a bootstrap interval does not deserve
    the precision of the point estimate.
    """
    text = f"{value:.{digits}f}"
    if ci_low is not None and ci_high is not None:
        text += f" [{ci_low:.{ci_digits}f}, {ci_high:.{ci_digits}f}]"
    if p_value is not None:
        formatted = _format_p(p_value)
        text += f" (p{formatted})" if formatted.startswith("<") else f" (p={formatted})"
    return text


def _as_int(value: float | int) -> int:
    # n_queries/n_resamples come back as int; keep the type narrowing local.
    return int(value)


def format_comparison_table(
    rows: Sequence[dict[str, float | int | str]],
    *,
    confidence: float = 0.95,
) -> str:
    """Markdown table for docs/benchmarks from ``paired_bootstrap`` results.

    Each row needs ``metric``, ``mean_a``, ``mean_b``, ``delta``, ``ci_low``,
    ``ci_high`` and ``p_value``; the marginal intervals and ``p_permutation``
    are used when present. Every row must have the same keys. The delta cell
    carries its interval and p-value in the documented
    ``-0.0127 [-0.021, -0.004] (p=0.004)`` shape.
    """
    label = f"{confidence * 100:.0f}%"
    has_permutation = all("p_permutation" in row for row in rows)
    header = f"| Metric | A ({label} CI) | B ({label} CI) | Delta (A-B) [{label} CI] |"
    rule = "| --- | --- | --- | --- |"
    if has_permutation:
        header += " p permutation |"
        rule += " --- |"
    lines = [header, rule]
    for row in rows:
        mean_a = float(row["mean_a"])
        mean_b = float(row["mean_b"])
        delta = float(row["delta"])
        cell_a = format_estimate(
            mean_a,
            float(row["ci_a_low"]) if "ci_a_low" in row else None,
            float(row["ci_a_high"]) if "ci_a_high" in row else None,
        )
        cell_b = format_estimate(
            mean_b,
            float(row["ci_b_low"]) if "ci_b_low" in row else None,
            float(row["ci_b_high"]) if "ci_b_high" in row else None,
        )
        cell_delta = format_estimate(
            delta, float(row["ci_low"]), float(row["ci_high"]), float(row["p_value"])
        )
        line = f"| {row['metric']} | {cell_a} | {cell_b} | {cell_delta} |"
        if has_permutation:
            line += f" {_format_p(float(row['p_permutation']))} |"
        lines.append(line)
    return "\n".join(lines)


def format_ci_table(
    rows: Sequence[dict[str, float | int | str]],
    *,
    confidence: float = 0.95,
) -> str:
    """Markdown table of single-system means with bootstrap intervals.

    Each row needs ``metric``, ``mean``, ``ci_low``, ``ci_high`` and
    ``n_queries``; this is what the CLI prints for ``--significance`` without
    ``--baseline``.
    """
    label = f"{confidence * 100:.0f}%"
    lines = [
        f"| Metric | Mean ({label} CI) | Judged queries |",
        "| --- | --- | --- |",
    ]
    for row in rows:
        cell = format_estimate(float(row["mean"]), float(row["ci_low"]), float(row["ci_high"]))
        lines.append(f"| {row['metric']} | {cell} | {_as_int(row['n_queries'])} |")
    return "\n".join(lines)
