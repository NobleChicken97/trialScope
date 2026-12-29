"""Unit tests for scripts/claims_check.py (per-row attribution rules).

The checker is a script rather than a package module, so it is loaded from its
path with importlib. Fixtures live in tmp_path and never touch the real README
or docs/benchmarks/summary.md.

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_claims_check.py -q
"""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "claims_check.py"


def _load_checker():
    spec = importlib.util.spec_from_file_location("claims_check_under_test", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


claims_check = _load_checker()

SUMMARY = """# Measured numbers (authoritative summary)

## Retrieval quality

| Metric | Value | Source |
|---|---|---|
| nDCG@10, CT 2021, ours shipped | 0.4349 | docs/benchmarks/trec-collections.md |
| nDCG@10, CT 2021, Lucene BM25 | 0.3644 | docs/benchmarks/trec-collections.md |
"""

TREC_LABEL = "**nDCG@10 on TREC Clinical Trials 2021**"


def _trec_row(ours: str = "0.4349", lucene: str = "0.3644") -> str:
    return f"| {TREC_LABEL} | **{ours} vs Lucene {lucene} at matched k1/b** ({ours} vs {lucene}) |"


def _readme(*rows: str) -> str:
    table = "\n".join(rows)
    return f"# Demo\n\n## Headline numbers\n\n| Metric | Value |\n|---|---|\n{table}\n\n## Next\n"


def _write_fixture(tmp_path: Path, readme: str, summary: str) -> tuple[Path, Path]:
    readme_path = tmp_path / "README.md"
    readme_path.write_text(readme, encoding="utf-8")
    summary_path = tmp_path / "summary.md"
    summary_path.write_text(summary, encoding="utf-8")
    return readme_path, summary_path


def test_correct_attribution_passes() -> None:
    report = claims_check.run_check(_readme(_trec_row()), [SUMMARY])
    assert report.error is None
    assert report.failures == []
    # 0.4349 (ours) and 0.3644 (Lucene) are separate attribution roles under
    # the same row, plus the year 2021; all three trace.
    assert report.checked == 3


def test_correct_attribution_cli_exits_zero(tmp_path: Path, capsys) -> None:
    readme_path, summary_path = _write_fixture(tmp_path, _readme(_trec_row()), SUMMARY)
    code = claims_check.main(["--readme", str(readme_path), "--summary", str(summary_path)])
    assert code == 0
    assert "unattributed: 0" in capsys.readouterr().out


def test_swapped_number_from_same_row_fails() -> None:
    # The audit's example: put Lucene's 0.3644 where ours 0.4349 belongs.
    # 0.3644 still appears in the README row and in the same summary section.
    report = claims_check.run_check(_readme(_trec_row(ours="0.3644")), [SUMMARY])
    assert [failure.token for failure in report.failures] == ["0.3644"]
    failure = report.failures[0]
    assert "ours" in failure.roles
    assert "attribution role" in failure.reason


def test_swapped_number_cli_exits_one(tmp_path: Path, capsys) -> None:
    readme_path, summary_path = _write_fixture(tmp_path, _readme(_trec_row(ours="0.3644")), SUMMARY)
    code = claims_check.main(["--readme", str(readme_path), "--summary", str(summary_path)])
    out = capsys.readouterr().out
    assert code == 1
    assert "0.3644" in out
    assert "roles=other,ours" in out


def test_ours_value_in_lucene_position_fails() -> None:
    # Replacing Lucene's 0.3644 with our 0.4349 leaves a Lucene-attributed
    # claim with no Lucene-baseline line in the evidence.
    report = claims_check.run_check(_readme(_trec_row(lucene="0.4349")), [SUMMARY])
    assert [failure.token for failure in report.failures] == ["0.4349"]
    assert "other" in report.failures[0].roles


def test_number_only_in_unrelated_evidence_line_fails() -> None:
    summary = "# Measured numbers\n\n## Retrieval quality\n\n| Other metric | 777 |\n"
    report = claims_check.run_check(_readme("| Server memory | 777 MB RSS |"), [summary])
    assert [failure.token for failure in report.failures] == ["777"]


def test_number_only_in_an_unrelated_log_file_fails(tmp_path: Path, capsys) -> None:
    # Evidence is canonical summary.md only. A token that exists only in a log
    # file under docs/logs/ is not attributed, by design.
    logs = tmp_path / "docs" / "logs"
    logs.mkdir(parents=True)
    (logs / "unrelated.md").write_text(
        "## Latency\n\n| Search latency | 777 ms |\n", encoding="utf-8"
    )
    summary = "# Measured numbers\n\n## Latency\n\n| Search latency | 12.3 ms |\n"
    readme_path, summary_path = _write_fixture(
        tmp_path, _readme("| Search latency | 777 ms |"), summary
    )
    code = claims_check.main(["--readme", str(readme_path), "--summary", str(summary_path)])
    assert code == 1
    assert "777" in capsys.readouterr().out


def test_structural_numbers_remain_ignored() -> None:
    readme = _readme(
        "| Trials indexed | 9,000 (2026-12-06 snapshot, v1, 615 docs, 100 per batch) |",
        "| Sample shorthand | 9k trials |",
    )
    report = claims_check.run_check(readme, ["# Measured numbers\n"])
    assert report.error is None
    assert report.checked == 0
    assert report.failures == []


def test_rounded_evidence_value_traces_claim() -> None:
    summary = (
        "# Measured numbers\n\n"
        "## Full registry at scale (measured 2026-12-09)\n\n"
        "| Build peak RSS | 260.8 MiB |\n"
    )
    report = claims_check.run_check(
        _readme("| Full registry, measured | 261 MB peak RSS |"), [summary]
    )
    assert report.failures == []


def test_missing_headline_section_fails(tmp_path: Path, capsys) -> None:
    readme_path, summary_path = _write_fixture(
        tmp_path, "# Demo\n\n## Other\n\nValue 0.4349\n", SUMMARY
    )
    report = claims_check.run_check(readme_path.read_text(encoding="utf-8"), [SUMMARY])
    assert report.error is not None
    assert "Headline numbers" in report.error
    assert claims_check.main(["--readme", str(readme_path), "--summary", str(summary_path)]) == 1
    assert "no '## Headline numbers' section found" in capsys.readouterr().out
