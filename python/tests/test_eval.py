"""Unit tests for the IR evaluation module (python/eval).

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m pytest python/tests/test_eval.py -q

Every metric expectation below is computed by hand in the comment above it.
"""

from __future__ import annotations

import math
from pathlib import Path

import pytest

from eval import io, metrics
from eval.cli import main


def write(path: Path, text: str) -> Path:
    path.write_text(text, encoding="utf-8")
    return path


# ---------------------------------------------------------------------------
# nDCG
# ---------------------------------------------------------------------------


def test_ndcg_perfect_ranking_is_one():
    qrels = {"d1": 3, "d2": 2, "d3": 1}
    # DCG  = 3/log2(2) + 2/log2(3) + 1/log2(4) = 3 + 1.2619 + 0.5 = 4.7619
    # IDCG = the same grades in the same order -> 1.0
    assert metrics.ndcg_at_k(["d1", "d2", "d3"], qrels, 10) == pytest.approx(1.0)


def test_ndcg_truncates_at_k():
    qrels = {"d1": 3, "d2": 2, "d3": 1}
    # ranked d3, d2 with k=2:
    # DCG  = 1/log2(2) + 2/log2(3) = 1 + 1.2619 = 2.2619
    # IDCG = 3/log2(2) + 2/log2(3) = 3 + 1.2619 = 4.2619
    # nDCG = 2.2619 / 4.2619 = 0.5307
    expected = (1 + 2 / math.log2(3)) / (3 + 2 / math.log2(3))
    assert metrics.ndcg_at_k(["d3", "d2", "d1"], qrels, 2) == pytest.approx(expected)
    assert expected == pytest.approx(0.5307, abs=1e-4)


def test_ndcg_non_relevant_at_top():
    qrels = {"a": 1}
    # k=1: DCG = 0, IDCG = 1 -> 0
    assert metrics.ndcg_at_k(["x", "a"], qrels, 1) == 0.0
    # k=2: DCG = 1/log2(3) = 0.6309, IDCG = 1
    assert metrics.ndcg_at_k(["x", "a"], qrels, 2) == pytest.approx(1 / math.log2(3))


def test_ndcg_uses_graded_relevance():
    qrels = {"a": 1, "b": 2}
    # ideal order b, a: DCG = 2 + 1/log2(3); same IDCG -> 1.0
    assert metrics.ndcg_at_k(["b", "a"], qrels, 2) == pytest.approx(1.0)
    # a, b: DCG = 1 + 2/log2(3), IDCG = 2 + 1/log2(3) -> 0.8597
    expected = (1 + 2 / math.log2(3)) / (2 + 1 / math.log2(3))
    assert metrics.ndcg_at_k(["a", "b"], qrels, 2) == pytest.approx(expected)
    # binary qrels: order among relevant docs does not matter
    assert metrics.ndcg_at_k(["a", "b"], {"a": 1, "b": 1}, 2) == pytest.approx(1.0)
    assert metrics.ndcg_at_k(["b", "a"], {"a": 1, "b": 1}, 2) == pytest.approx(1.0)


def test_ndcg_edges():
    # no judgments at all -> IDCG 0 -> 0.0
    assert metrics.ndcg_at_k(["a"], {}, 10) == 0.0
    # only non-relevant judgments -> 0.0
    assert metrics.ndcg_at_k(["a"], {"a": 0}, 10) == 0.0
    # empty ranking -> 0.0
    assert metrics.ndcg_at_k([], {"a": 1}, 10) == 0.0
    # k <= 0 -> 0.0
    assert metrics.ndcg_at_k(["a"], {"a": 1}, 0) == 0.0
    # a repeated doc id is only counted once
    assert metrics.ndcg_at_k(["a", "a", "b"], {"a": 1, "b": 1}, 2) == pytest.approx(1.0)


# ---------------------------------------------------------------------------
# MRR
# ---------------------------------------------------------------------------


def test_mrr():
    qrels = {"a": 1}
    # first relevant doc at rank 2 -> 1/2
    assert metrics.mrr_at_k(["x", "a", "b"], qrels, 10) == pytest.approx(0.5)
    # at rank 1 -> 1
    assert metrics.mrr_at_k(["a", "b"], qrels, 10) == pytest.approx(1.0)
    # relevant doc at rank 3, cutoff 2 -> 0
    assert metrics.mrr_at_k(["x", "y", "a"], qrels, 2) == 0.0
    # graded qrels count as relevant when grade > 0
    assert metrics.mrr_at_k(["a"], {"a": 2}, 10) == pytest.approx(1.0)
    # no relevant judgments -> 0
    assert metrics.mrr_at_k(["a"], {"a": 0}, 10) == 0.0


# ---------------------------------------------------------------------------
# Recall
# ---------------------------------------------------------------------------


def test_recall():
    qrels = {"a": 1, "b": 1, "c": 0}
    # 2 of the 2 relevant docs retrieved in the top 3
    assert metrics.recall_at_k(["a", "x", "b"], qrels, 3) == pytest.approx(1.0)
    # top 1 finds 1 of 2
    assert metrics.recall_at_k(["a", "x", "b"], qrels, 1) == pytest.approx(0.5)
    # relevant doc beyond the cutoff is not counted
    assert metrics.recall_at_k(["x", "a"], {"a": 1}, 1) == 0.0
    # cutoff beyond the ranking length is fine
    assert metrics.recall_at_k(["a"], {"a": 1, "b": 1}, 10) == pytest.approx(0.5)
    # no relevant docs in qrels -> 0
    assert metrics.recall_at_k(["c"], {"c": 0}, 10) == 0.0


# ---------------------------------------------------------------------------
# evaluate
# ---------------------------------------------------------------------------


def test_evaluate_per_query_and_mean():
    run = {
        "q1": {"d1": 2.0, "d2": 1.0},
        "q2": {"d1": 9.0},  # d1 is not judged for q2
        "q3": {"d9": 1.0},  # no qrels for q3 -> skipped
    }
    qrels = {"q1": {"d1": 1, "d2": 1}, "q2": {"d2": 1}}

    result = metrics.evaluate(run, qrels, ["ndcg@2", "mrr@10", "recall@10"])

    # q1: both relevant docs at the top -> 1.0 for every metric
    # q2: no relevant doc retrieved -> 0.0 for every metric
    # mean = (1.0 + 0.0) / 2 = 0.5
    assert set(result.per_query) == {"q1", "q2"}
    assert result.per_query["q1"]["ndcg@2"] == pytest.approx(1.0)
    assert result.per_query["q1"]["mrr@10"] == pytest.approx(1.0)
    assert result.per_query["q1"]["recall@10"] == pytest.approx(1.0)
    assert result.per_query["q2"] == {"ndcg@2": 0.0, "mrr@10": 0.0, "recall@10": 0.0}
    assert result.mean == {
        "ndcg@2": pytest.approx(0.5),
        "mrr@10": pytest.approx(0.5),
        "recall@10": pytest.approx(0.5),
    }
    assert result.judged_queries == 2
    assert result.skipped_queries == ("q3",)


def test_evaluate_tie_breaks_by_score_then_doc_id():
    # equal scores -> doc id ascending, so "a" is ranked first
    run = {"q": {"b": 1.0, "a": 1.0}}
    qrels = {"q": {"a": 1}}
    result = metrics.evaluate(run, qrels, ["mrr@1", "recall@1"])
    assert result.mean["mrr@1"] == pytest.approx(1.0)
    assert result.mean["recall@1"] == pytest.approx(1.0)


def test_evaluate_empty_run_and_empty_qrels():
    # judged query with no run results counts as 0
    result = metrics.evaluate({}, {"q": {"d": 1}}, ["ndcg@10", "mrr@10", "recall@10"])
    assert result.mean == {"ndcg@10": 0.0, "mrr@10": 0.0, "recall@10": 0.0}
    assert result.judged_queries == 1
    assert result.skipped_queries == ()
    # no judgments at all: nothing to average, run query is skipped
    result = metrics.evaluate({"q": {"d": 1.0}}, {}, ["ndcg@10"])
    assert result.mean == {"ndcg@10": 0.0}
    assert result.judged_queries == 0
    assert result.skipped_queries == ("q",)


def test_parse_metric():
    assert metrics.parse_metric("ndcg@10") == ("ndcg", 10)
    assert metrics.parse_metric(" NDCG@5 ") == ("ndcg", 5)
    with pytest.raises(ValueError):
        metrics.parse_metric("map@10")  # unknown metric
    with pytest.raises(ValueError):
        metrics.parse_metric("ndcg")  # missing cutoff
    with pytest.raises(ValueError):
        metrics.parse_metric("ndcg@0")  # non-positive cutoff
    with pytest.raises(ValueError):
        metrics.parse_metric("ndcg@ten")  # non-numeric cutoff


# ---------------------------------------------------------------------------
# io
# ---------------------------------------------------------------------------


def test_load_trec_run(tmp_path):
    path = write(
        tmp_path / "run.txt",
        "q1 Q0 d1 1 2.5 tag\n"
        "q1 Q0 d2 2 1.5 tag\n"
        "q2 Q0 d1 1 7.0 tag\n"
        "too short\n"
        "q1 Q0 d1 3 4.0 tag\n",  # duplicate doc, higher score wins
    )
    assert io.load_trec_run(path) == {
        "q1": {"d1": 4.0, "d2": 1.5},
        "q2": {"d1": 7.0},
    }


def test_load_trec_qrels(tmp_path):
    path = write(tmp_path / "qrels.txt", "q1 0 d1 1\nq1 0 d2 2\nq2 0 d1 0\n")
    assert io.load_trec_qrels(path) == {"q1": {"d1": 1, "d2": 2}, "q2": {"d1": 0}}


def test_load_beir_qrels(tmp_path):
    path = write(
        tmp_path / "test.tsv",
        "query-id\tcorpus-id\tscore\nq1\td1\t1\nq1\td2\t2\nq2\td1\t0\n",
    )
    assert io.load_beir_qrels(path) == {"q1": {"d1": 1, "d2": 2}, "q2": {"d1": 0}}


def test_load_qrels_auto_detects_format(tmp_path):
    trec = write(tmp_path / "qrels.trec", "q1 0 d1 2\n")
    beir = write(tmp_path / "qrels.tsv", "query-id\tcorpus-id\tscore\nq1\td1\t2\n")
    assert io.load_qrels(trec) == io.load_trec_qrels(trec) == {"q1": {"d1": 2}}
    assert io.load_qrels(beir) == io.load_beir_qrels(beir) == {"q1": {"d1": 2}}


def test_io_round_trips(tmp_path):
    run = {"q1": {"d1": 2.5, "d2": 1.5}, "q2": {"d1": 7.0}}
    lines = [
        f"{qid} Q0 {doc_id} {rank} {score} tag"
        for qid, docs in run.items()
        for rank, (doc_id, score) in enumerate(docs.items(), start=1)
    ]
    run_path = write(tmp_path / "run.txt", "\n".join(lines) + "\n")
    assert io.load_trec_run(run_path) == run

    qrels = {"q1": {"d1": 1, "d2": 2}, "q2": {"d1": 0}}
    trec_lines = [
        f"{qid} 0 {doc_id} {grade}" for qid, docs in qrels.items() for doc_id, grade in docs.items()
    ]
    trec_path = write(tmp_path / "qrels.trec", "\n".join(trec_lines) + "\n")
    assert io.load_trec_qrels(trec_path) == qrels

    beir_lines = ["query-id\tcorpus-id\tscore"] + [
        f"{qid}\t{doc_id}\t{grade}" for qid, docs in qrels.items() for doc_id, grade in docs.items()
    ]
    beir_path = write(tmp_path / "qrels.tsv", "\n".join(beir_lines) + "\n")
    assert io.load_beir_qrels(beir_path) == qrels

    empty = write(tmp_path / "empty.txt", "")
    assert io.load_trec_run(empty) == {}
    assert io.load_qrels(empty) == {}


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def test_cli_end_to_end(tmp_path, capsys):
    run = write(tmp_path / "run.tsv", "q1 Q0 d1 1 1.0 tag\n")
    # BEIR qrels, exercised through the auto-detect path
    qrels = write(tmp_path / "qrels.tsv", "query-id\tcorpus-id\tscore\nq1\td1\t1\n")
    argv = ["--run", str(run), "--qrels", str(qrels), "--metrics", "ndcg@2,mrr@2,recall@2"]
    assert main(argv) == 0
    out = capsys.readouterr().out
    assert "ndcg@2\t1.0000" in out
    assert "mrr@2\t1.0000" in out
    assert "recall@2\t1.0000" in out
    assert "queries judged: 1" in out


def test_cli_rejects_unknown_metric(tmp_path):
    run = write(tmp_path / "run.tsv", "q1 Q0 d1 1 1.0 tag\n")
    qrels = write(tmp_path / "qrels.tsv", "q1 0 d1 1\n")
    with pytest.raises(SystemExit):
        main(["--run", str(run), "--qrels", str(qrels), "--metrics", "map@10"])
