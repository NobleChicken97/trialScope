"""CSV round-trip and Cohen's kappa edge cases for the labeling tools."""

from __future__ import annotations

import random

import pytest

from labeling import export, import_labels
from labeling.common import CSV_COLUMNS


def make_row(text: str) -> dict[str, str]:
    row = {column: "" for column in CSV_COLUMNS}
    row.update(
        {
            "trial_nct": "NCT00000001",
            "criterion_id": "0",
            "text": text,
            "span": "0:10",
            "parser_kind": "condition",
            "parser_polarity": "inclusion",
            "parser_slots_json": '{"conditions":["x"],"negated":false}',
            "confidence": "1",
            "labeler": "alice",
        }
    )
    return row


TRICKY_TEXTS = [
    'He said "hello", then left',
    "line one\nline two",
    'comma, semicolon; quote " and unicode é😀',
    "  leading and trailing  ",
    'json-ish {"a": [1, 2]}',
    "",
]


def test_csv_round_trip_preserves_quotes_newlines_and_commas(tmp_path) -> None:
    rows = [make_row(text) for text in TRICKY_TEXTS]
    path = tmp_path / "export.csv"
    export.write_csv(path, rows)

    raw = path.read_bytes()
    assert b"\r\n" not in raw  # LF endings

    back = import_labels.read_csv_rows(path)
    assert [item["text"] for item in back] == TRICKY_TEXTS


def test_csv_reader_tolerates_a_utf8_bom(tmp_path) -> None:
    path = tmp_path / "bom.csv"
    export.write_csv(path, [make_row("x")])
    path.write_bytes(b"\xef\xbb\xbf" + path.read_bytes())

    rows = import_labels.read_csv_rows(path)
    assert rows[0]["trial_nct"] == "NCT00000001"


def test_kappa_empty_is_none() -> None:
    assert import_labels.cohens_kappa([], []) is None


def test_kappa_all_same_labels_is_one_by_convention() -> None:
    assert import_labels.cohens_kappa(["x"] * 5, ["x"] * 5) == 1.0


def test_kappa_length_mismatch_raises() -> None:
    with pytest.raises(ValueError):
        import_labels.cohens_kappa(["a"], ["a", "b"])


def test_kappa_chance_agreement_is_zero() -> None:
    # Observed agreement 0.5 equals expected agreement 0.5 for these ratings.
    assert import_labels.cohens_kappa(["a", "b", "a", "b"], ["a", "b", "b", "a"]) == pytest.approx(
        0.0
    )


def test_kappa_one_annotator_only_has_no_pairs() -> None:
    labels = [
        {
            "trial_nct": "NCT00000001",
            "criterion_id": 0,
            "labeler": "alice",
            "kind": "age",
            "polarity": "inclusion",
            "slots": None,
            "negated": None,
        }
    ]
    result = import_labels.agreement(labels)
    assert set(result) == {"kind", "polarity", "negated", "slots"}
    for field in result.values():
        assert field == {"pairs": 0, "agreement": None, "kappa": None}


def test_agreement_pairs_two_labelers_and_treats_blank_as_empty() -> None:
    labels = [
        {
            "trial_nct": "N1",
            "criterion_id": 0,
            "labeler": "a",
            "kind": "age",
            "polarity": "inclusion",
            "slots": None,
            "negated": None,
        },
        {
            "trial_nct": "N1",
            "criterion_id": 0,
            "labeler": "b",
            "kind": "age",
            "polarity": None,
            "slots": {"conditions": ["x"]},
            "negated": True,
        },
    ]
    result = import_labels.agreement(labels)
    assert result["kind"]["pairs"] == 1
    assert result["kind"]["agreement"] == 1.0
    assert result["polarity"]["agreement"] == 0.0
    assert result["negated"]["agreement"] == 0.0
    assert result["slots"]["agreement"] == 0.0


def test_agreement_with_three_labelers_counts_every_pair() -> None:
    labels = [
        {
            "trial_nct": "N1",
            "criterion_id": 0,
            "labeler": labeler,
            "kind": "age",
            "polarity": "inclusion",
            "slots": None,
            "negated": False,
        }
        for labeler in ("a", "b", "c")
    ]
    result = import_labels.agreement(labels)
    assert result["kind"]["pairs"] == 3
    assert result["kind"]["kappa"] == 1.0


@pytest.mark.parametrize("seed", range(5))
def test_kappa_is_symmetric_and_bounded(seed: int) -> None:
    rng = random.Random(seed)
    left = [rng.choice("abc") for _ in range(rng.randint(0, 40))]
    right = [rng.choice("abc") for _ in range(len(left))]
    value = import_labels.cohens_kappa(left, right)
    assert value is None or -1.0 <= value <= 1.0
    assert import_labels.cohens_kappa(right, left) == pytest.approx(value)
