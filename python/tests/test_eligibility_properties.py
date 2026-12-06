"""Randomized property tests for the eligibility parser (stdlib only).

Criterion strings are assembled from realistic fragments (headers, bullets,
negation, thresholds, units, unicode) and every parser entry point must either
return well-formed data or nothing at all - never raise - with every span
inside the source text.
"""

from __future__ import annotations

import json
import random

from eligibility_parser import (
    KINDS,
    classify,
    extract_slots,
    parse_criterion,
    parse_trial,
    segment,
    to_json_line,
)
from eligibility_parser.calibration import CALIBRATION_TABLE, PRIOR_CONFIDENCE
from eligibility_parser.segment import EXCLUSION, INCLUSION

SLOT_KEYS = {"conditions", "drugs", "lab", "time_window", "negated"}
LAB_KEYS = {"name", "comparator", "threshold", "unit"}
COMPARATORS = {"<", "<=", ">", ">=", "="}

#: Every confidence the parser can emit: a committed bucket value or the prior.
CONFIDENCE_VALUES = {entry[2] for entry in CALIBRATION_TABLE.values()} | {PRIOR_CONFIDENCE}

FRAGMENTS = [
    "Inclusion Criteria:",
    "Exclusion Criteria:",
    "Key Exclusion Criteria",
    "INCLUSION CRITERIA",
    "**Inclusion Criteria:**",
    "Exclusion criteria",
    "- ",
    "• ",
    "▪ ",
    "1. ",
    "2) ",
    "(a) ",
    "b. ",
    "Age >= 18 years",
    "HbA1c < 6.5 mg/dL",
    "creatinine > 1.2",
    "no history of ",
    "prior treatment with ",
    "pregnant or breastfeeding",
    "breast cancer",
    "diabetes",
    "must be ",
    "at least ",
    "between 18 and 75 years",
    "ECOG performance status 0-2",
    "within 6 months",
    "NOT ",
    "without ",
    "5 mg",
    "12 weeks",
    "e.g. ",
    "i.e. ",
    "; ",
    ". ",
    "? ",
    "\n",
    "\n\n",
    "  ",
    "é",
    "漢",
    "😀",
    "\u00a0",
    "(",
    ")",
    "[",
    "]",
    "5'",
    "<mark>",
    "</mark>",
    "\t",
]


def random_text(rng: random.Random) -> str:
    return "".join(
        rng.choice(FRAGMENTS) + rng.choice(["", " ", "\n"]) for _ in range(rng.randint(0, 25))
    )


def test_random_fragment_texts_never_crash_and_spans_stay_inside() -> None:
    rng = random.Random(42)
    for iteration in range(300):
        text = random_text(rng)
        segments = segment(text)
        previous_end = 0
        for index, candidate in enumerate(segments):
            assert 0 <= candidate.start <= candidate.end <= len(text)
            assert text[candidate.start : candidate.end] == candidate.text
            assert candidate.text and candidate.text == candidate.text.strip()
            assert candidate.polarity in (INCLUSION, EXCLUSION)
            assert candidate.start >= previous_end
            previous_end = candidate.end

            criterion = parse_criterion(candidate, index)
            assert criterion["id"] == index
            assert criterion["span"] == [candidate.start, candidate.end]
            assert criterion["text"] == candidate.text
            assert criterion["kind"] in KINDS
            assert criterion["confidence"] in CONFIDENCE_VALUES
            assert set(criterion["slots"]) == SLOT_KEYS
            assert classify(candidate.text) in KINDS
            assert set(extract_slots(candidate.text)) == SLOT_KEYS

        rule_set = parse_trial({"nct_id": "NCT00000001", "eligibility_text": text})
        assert rule_set["trial_nct"] == "NCT00000001"
        assert len(rule_set["criteria"]) == len(segments)
        for criterion in rule_set["criteria"]:
            start, end = criterion["span"]
            assert 0 <= start <= end <= len(text), (iteration, text, criterion)
            assert text[start:end] == criterion["text"]
        assert json.loads(to_json_line(rule_set)) == rule_set


def test_random_slots_have_the_rust_shape() -> None:
    rng = random.Random(7)
    for _ in range(200):
        text = random_text(rng)
        slots = extract_slots(text)
        assert set(slots) == SLOT_KEYS
        assert isinstance(slots["conditions"], list)
        assert all(isinstance(name, str) and name for name in slots["conditions"])
        assert isinstance(slots["drugs"], list)
        assert all(isinstance(name, str) and name for name in slots["drugs"])
        lab = slots["lab"]
        assert lab is None or set(lab) == LAB_KEYS
        if lab is not None:
            assert lab["comparator"] in COMPARATORS
            assert isinstance(lab["threshold"], float)
            assert isinstance(lab["name"], str) and lab["name"]
            assert isinstance(lab["unit"], str)
        assert slots["time_window"] is None or isinstance(slots["time_window"], str)
        assert isinstance(slots["negated"], bool)


def test_empty_inputs_are_handled_without_error() -> None:
    assert segment("") == []
    assert segment("   \n\t ") == []
    assert parse_trial({"eligibility_text": None}) == {"trial_nct": "", "criteria": []}
    assert parse_trial({"nct_id": "NCT1"}) == {"trial_nct": "NCT1", "criteria": []}


def test_negation_scope_marks_the_condition_negated() -> None:
    from eligibility_parser.segment import Segment

    text = "No history of breast cancer"
    criterion = parse_criterion(Segment(0, len(text), text, INCLUSION), 0)
    assert "breast cancer" in criterion["slots"]["conditions"]
    assert criterion["slots"]["negated"] is True


def test_exclusion_header_sets_the_section_polarity() -> None:
    text = "Inclusion Criteria:\n- adults with diabetes\nExclusion Criteria:\n- pregnant"
    segments = segment(text)
    assert segments
    assert segments[0].polarity == INCLUSION
    assert segments[-1].polarity == EXCLUSION
    assert all(part.polarity in (INCLUSION, EXCLUSION) for part in segments)


def test_lab_threshold_is_parsed_with_its_comparator() -> None:
    slots = extract_slots("HbA1c < 6.5 mg/dL")
    lab = slots["lab"]
    assert lab is not None
    assert lab["comparator"] == "<"
    assert lab["name"] == "hba1c"
    assert lab["threshold"] > 0
