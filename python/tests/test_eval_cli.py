"""The default `eval.cli` path must work without numpy (the release-gate job
installs only zstandard). `--significance` imports numpy lazily; scoring a run
with `--metrics ndcg@10` is stdlib-only and is the only path CI uses.

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_eval_cli.py -q
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def _pythonpath() -> str:
    python_dir = str(ROOT / "python")
    existing = os.environ.get("PYTHONPATH", "")
    return f"{python_dir}{os.pathsep}{existing}" if existing else python_dir


def _run_without_numpy(code: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-c", code],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env={**os.environ, "PYTHONPATH": _pythonpath()},
    )


def test_default_cli_imports_without_numpy() -> None:
    code = "import sys; sys.modules['numpy'] = None; import eval.cli; print('ok')"
    result = _run_without_numpy(code)
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "ok"


def test_default_cli_scores_a_run_without_numpy(tmp_path: Path) -> None:
    run = tmp_path / "run.tsv"
    run.write_text(
        "q1 Q0 d1 1 1.0 test\nq1 Q0 d2 2 0.5 test\n",
        encoding="utf-8",
    )
    qrels = tmp_path / "qrels.tsv"
    qrels.write_text(
        "query-id\tcorpus-id\tscore\nq1\td1\t1\nq1\td2\t0\n",
        encoding="utf-8",
    )
    code = (
        "import runpy, sys; sys.modules['numpy'] = None; "
        f"sys.argv = ['eval.cli', '--run', {str(run)!r}, '--qrels', {str(qrels)!r}, "
        "'--qrels-format', 'beir', '--metrics', 'ndcg@10']; "
        "runpy.run_module('eval.cli', run_name='__main__')"
    )
    result = _run_without_numpy(code)
    assert result.returncode == 0, result.stderr
    assert result.stdout.splitlines()[0].startswith("ndcg@10\t"), result.stdout
