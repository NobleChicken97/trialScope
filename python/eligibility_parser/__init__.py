"""Rule-based eligibility criteria parser (v1).

Turns the free-text ``eligibility_text`` of a normalized trial record into
the structured rule set of the Rust eligibility crate: segmentation into
criteria with spans and polarity, criterion kind classification, and slot
extraction (conditions, drugs, lab checks, time windows, negation).

Entry points: :func:`eligibility_parser.parser.parse_trial` and the CLI
``python -m eligibility_parser.cli``.
"""

from eligibility_parser.classify import KINDS, classify
from eligibility_parser.parser import parse_criterion, parse_trial, to_json_line
from eligibility_parser.segment import Segment, segment
from eligibility_parser.slots import extract_slots

__all__ = [
    "KINDS",
    "Segment",
    "classify",
    "extract_slots",
    "parse_criterion",
    "parse_trial",
    "segment",
    "to_json_line",
]
