"""Unit tests for scripts/make_typo_queries.py (seeded typo injector).

The injector is a script rather than a package module, so it is loaded
from its path with importlib, like test_claims_check.py does.

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_make_typo_queries.py -q
"""

from __future__ import annotations

import importlib.util
import json
import random
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "make_typo_queries.py"


def _load_injector():
    spec = importlib.util.spec_from_file_location("make_typo_queries_under_test", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


injector = _load_injector()

VOCAB = {"cholesterol", "statin", "drugs", "cause", "breast", "cancer", "patients", "study"}


def _tokens(text: str) -> list[str]:
    return re.findall(r"[A-Za-z]+", text)


def test_same_seed_is_deterministic() -> None:
    text = "Do Cholesterol Statin Drugs Cause Breast Cancer?"
    first, first_token = injector.typo_query(text, VOCAB, random.Random(42))
    second, second_token = injector.typo_query(text, VOCAB, random.Random(42))
    assert first == second
    assert first_token == second_token
    assert first_token is not None
    assert first != text


def test_typo_changes_exactly_one_token_by_one_edit() -> None:
    text = "Do Cholesterol Statin Drugs Cause Breast Cancer?"
    typoed, original = injector.typo_query(text, VOCAB, random.Random(7))
    assert original is not None
    assert original in VOCAB
    assert len(original) >= 5
    before = _tokens(text)
    after = _tokens(typoed)
    assert len(before) == len(after)
    differing = [(a, b) for a, b in zip(before, after, strict=True) if a.lower() != b.lower()]
    assert len(differing) == 1
    chosen, replacement = differing[0]
    assert chosen.lower() == original
    assert replacement.lower() not in VOCAB
    # One edit only: same length (transpose/vowel) or one shorter (delete).
    assert len(replacement) in (len(chosen), len(chosen) - 1)


def test_tokens_outside_vocab_and_short_tokens_are_never_picked() -> None:
    # `zebra` is not in the vocabulary and `cats` is shorter than 5, so
    # nothing qualifies and the query is written unchanged.
    text = "Zebra cats everywhere"
    typoed, original = injector.typo_query(text, VOCAB, random.Random(42))
    assert typoed == text
    assert original is None


def test_vocab_file_loading_strips_and_lowercases(tmp_path: Path) -> None:
    vocab_path = tmp_path / "vocab.txt"
    vocab_path.write_text("Cholesterol\n\nSTATIN \n breast\n", encoding="utf-8")
    assert injector.load_vocab(vocab_path) == {"cholesterol", "statin", "breast"}


def test_corpus_loading_reads_title_and_text(tmp_path: Path) -> None:
    corpus = tmp_path / "corpus.jsonl"
    corpus.write_text(
        json.dumps({"_id": "d1", "title": "Breast Cancer", "text": "A statin study."})
        + "\n"
        + json.dumps({"_id": "d2", "title": "", "text": "Cholesterol drugs"})
        + "\n",
        encoding="utf-8",
    )
    assert injector.load_vocab_from_corpus(corpus) == {
        "breast",
        "cancer",
        "a",
        "statin",
        "study",
        "cholesterol",
        "drugs",
    }


def test_cli_writes_same_ids_and_is_byte_deterministic(tmp_path: Path) -> None:
    queries = tmp_path / "queries.jsonl"
    rows = [
        {"_id": "1", "text": "Do Cholesterol Statin Drugs Cause Breast Cancer?"},
        {"_id": "2", "text": "How do patients respond to therapy?"},
        {"_id": "3", "text": "zebra cats"},
    ]
    queries.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    vocab_file = tmp_path / "vocab.txt"
    vocab_file.write_text(
        "cholesterol\nstatin\ndrugs\ncause\nbreast\ncancer\npatients\nrespond\ntherapy\n",
        encoding="utf-8",
    )
    out_a = tmp_path / "queries_typo_a.jsonl"
    out_b = tmp_path / "queries_typo_b.jsonl"
    for out in (out_a, out_b):
        code = injector.main(
            [
                "--queries",
                str(queries),
                "--out",
                str(out),
                "--vocab",
                str(vocab_file),
                "--seed",
                "123",
            ]
        )
        assert code == 0
    assert out_a.read_text(encoding="utf-8") == out_b.read_text(encoding="utf-8")

    written = [json.loads(line) for line in out_a.read_text(encoding="utf-8").splitlines()]
    assert [row["_id"] for row in written] == ["1", "2", "3"]
    # The third query has no eligible token and passes through unchanged.
    assert written[2]["text"] == "zebra cats"
    # The first two each differ from the original by exactly one token.
    for original_row, typo_row in zip(rows, written, strict=True):
        if original_row["_id"] == "3":
            continue
        before = _tokens(original_row["text"])
        after = _tokens(typo_row["text"])
        assert _tokens(typo_row["text"]) != _tokens(original_row["text"])
        assert len(before) == len(after)
        assert sum(1 for a, b in zip(before, after, strict=True) if a != b) == 1
