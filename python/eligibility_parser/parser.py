"""Parse one normalized trial record into a structured eligibility rule set.

The output mirrors the Rust rule model in
``crates/eligibility/src/criterion.rs``: a :class:`RuleSet` is a
``trial_nct`` plus a list of criteria, and each criterion carries ``id``,
``polarity``, ``kind``, ``slots``, ``confidence``, ``span`` and ``text``.
Slots carry ``conditions``, ``drugs``, ``lab`` (``name``, ``comparator``,
``threshold``, ``unit``), ``time_window`` and ``negated``.

Enum values serialize as lower-case strings: ``polarity`` is ``inclusion`` or
``exclusion``, ``kind`` is the ``CriterionKind`` variant in snake case
(``lab_value``, ``prior_treatment``, ...), and ``comparator`` is the math
symbol (``<``, ``<=``, ``>``, ``>=``, ``=``), matching
``LabComparator::symbol``. ``span`` is a two-element array ``[start, end]``.

Confidence is 1.0 when the kind is known and slots were extracted, 0.6 when
only part of it parsed (a kind but no slots), and 0.3 for unstructured text
(kind ``other`` with no slots).
"""

from __future__ import annotations

import json
from typing import Any

from eligibility_parser.classify import OTHER, classify
from eligibility_parser.segment import Segment, segment
from eligibility_parser.slots import extract_slots

#: Version of this parser; recorded in the CLI manifest.
PARSER_VERSION = "1.0.0"

CONFIDENCE_FULL = 1.0
CONFIDENCE_PARTIAL = 0.6
CONFIDENCE_UNSTRUCTURED = 0.3

#: Definition of "unstructured" used by the CLI manifest.
UNSTRUCTURED_DEFINITION = "criterion kind is other and no slots were extracted"


def _has_slots(slots: dict[str, object]) -> bool:
    return bool(
        slots["conditions"]
        or slots["drugs"]
        or slots["lab"]
        or slots["time_window"]
        or slots["negated"]
    )


def _confidence(kind: str, slots: dict[str, object]) -> float:
    has_slots = _has_slots(slots)
    if kind == OTHER:
        return CONFIDENCE_PARTIAL if has_slots else CONFIDENCE_UNSTRUCTURED
    return CONFIDENCE_FULL if has_slots else CONFIDENCE_PARTIAL


def parse_criterion(candidate: Segment, criterion_id: int) -> dict[str, Any]:
    """Parse one segmented criterion into the Rust ``Criterion`` shape."""
    kind = classify(candidate.text)
    slots = extract_slots(candidate.text)
    return {
        "id": criterion_id,
        "polarity": candidate.polarity,
        "kind": kind,
        "slots": slots,
        "confidence": _confidence(kind, slots),
        "span": [candidate.start, candidate.end],
        "text": candidate.text,
    }


def parse_trial(record: dict[str, Any]) -> dict[str, Any]:
    """Parse one normalized record (``ingest.schema.TrialRecord``).

    A record without eligibility text yields an empty rule set; it is never
    an error.
    """
    text = record.get("eligibility_text") or ""
    criteria = [
        parse_criterion(candidate, criterion_id)
        for criterion_id, candidate in enumerate(segment(text))
    ]
    return {"trial_nct": record.get("nct_id") or "", "criteria": criteria}


def to_json_line(rule_set: dict[str, Any]) -> str:
    """Serialize a rule set as one compact JSON line (LF-terminated by caller)."""
    return json.dumps(rule_set, ensure_ascii=False, separators=(",", ":"))
