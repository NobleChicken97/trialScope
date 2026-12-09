"""Parse one normalized trial record into a structured eligibility rule set.

The output mirrors the Rust rule model in
``crates/eligibility/src/criterion.rs``: a :class:`RuleSet` is a
``trial_nct`` plus a list of criteria, and each criterion carries ``id``,
``polarity``, ``kind``, ``slots``, ``confidence``, ``span`` and ``text``.
Slots carry ``conditions``, ``drugs``, ``lab`` (``name``, ``comparator``,
``threshold``, ``unit``), ``time_window`` and ``negated``. A criterion that
names a gene or variant also carries ``biomarkers``; the key is omitted when
the criterion has none so the canonical shape stays five keys.

Enum values serialize as lower-case strings: ``polarity`` is ``inclusion`` or
``exclusion``, ``kind`` is the ``CriterionKind`` variant in snake case
(``lab_value``, ``prior_treatment``, ...), and ``comparator`` is the math
symbol (``<``, ``<=``, ``>``, ``>=``, ``=``), matching
``LabComparator::symbol``. ``span`` is a two-element array ``[start, end]``.

``Slots`` carries every lab check in ``labs`` and mirrors the first one in
``lab`` for readers that predate multi-lab support; ``extract_slots`` keeps the
canonical five-key shape unless asked for the extra field.

Confidence is the measured accuracy of the criterion's feature bucket
(``eligibility_parser.calibration``): how often segmentation, kind, every slot
and negation match exactly, shrunk toward 0.5 with a Laplace prior. It is a
routing signal, not a statement that the criterion is well parsed.
"""

from __future__ import annotations

import json
import re
from typing import Any

from eligibility_parser.calibration import calibrated_confidence
from eligibility_parser.classify import OTHER, classify
from eligibility_parser.segment import Segment, segment
from eligibility_parser.slots import extract_slots, is_negation_heading

#: Version of this parser; recorded in the CLI manifest.
#: 2.1.0: strict age constructions, biomarker slots/kind, generic condition
#: and `non-` compound handling.
PARSER_VERSION = "2.1.0"

#: Definition of "unstructured" used by the CLI manifest.
UNSTRUCTURED_DEFINITION = "criterion kind is other and no slots were extracted"

#: A sentence-like item (modal or finite verb) ends an inherited negation list:
#: "No concurrent uncontrolled illness:" covers "Cardiac arrhythmia" but not
#: the next "Fertile patients must use effective contraception".
_SENTENCE_LIKE = re.compile(
    r"(?i)\b(?:must|should|shall|will|would|can|could|may|might|is|are|was|were"
    r"|has|have|had|willing|able|unable|agree(?:s|d)?|provide[sd]?|sign(?:s|ed)?"
    r"|understand[sd]?|speak[s]?|read[s]?)\b"
)


def _has_slots(slots: dict[str, object]) -> bool:
    return bool(
        slots["conditions"]
        or slots["drugs"]
        or slots["lab"]
        or slots["time_window"]
        or slots["negated"]
    )


def is_unstructured(kind: str, slots: dict[str, object]) -> bool:
    """Whether the criterion is unstructured text: kind ``other``, no slots."""
    return kind == OTHER and not _has_slots(slots)


def _confidence(kind: str, slots: dict[str, object]) -> float:
    return calibrated_confidence(kind, slots)


def parse_criterion(
    candidate: Segment,
    criterion_id: int,
    inherited_negation: bool = False,
    extra_labs: bool = False,
) -> dict[str, Any]:
    """Parse one segmented criterion into the Rust ``Criterion`` shape."""
    kind = classify(candidate.text)
    slots = extract_slots(
        candidate.text, inherited_negation=inherited_negation, extra_labs=extra_labs
    )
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

    A negated list heading ("No history of:") extends its negation over the
    following list items until a segment ends a sentence. A record without
    eligibility text yields an empty rule set; it is never an error.
    """
    text = record.get("eligibility_text") or ""
    criteria: list[dict[str, Any]] = []
    inherited_negation = False
    for criterion_id, candidate in enumerate(segment(text)):
        stripped = candidate.text.rstrip()
        if inherited_negation and (
            _SENTENCE_LIKE.search(stripped)
            or (stripped.endswith(":") and not is_negation_heading(stripped))
        ):
            # A full sentence or a new heading ends the list the heading
            # opened; that item is not negated by it.
            inherited_negation = False
        criterion = parse_criterion(candidate, criterion_id, inherited_negation, extra_labs=True)
        criteria.append(criterion)
        if is_negation_heading(stripped):
            inherited_negation = True
        elif inherited_negation and stripped.endswith((".", ";")):
            # A period ends the list after this item.
            inherited_negation = False
    return {"trial_nct": record.get("nct_id") or "", "criteria": criteria}


def to_json_line(rule_set: dict[str, Any]) -> str:
    """Serialize a rule set as one compact JSON line (LF-terminated by caller)."""
    return json.dumps(rule_set, ensure_ascii=False, separators=(",", ":"))
