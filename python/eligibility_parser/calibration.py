"""Evidence-derived confidence calibration for the eligibility parser.

The parser's confidence is not a hand-tuned guess: a criterion is assigned the
empirical accuracy of its *feature bucket*, measured on the two independent
LLM annotation passes (``llm-annotator-v1`` and ``llm-annotator-dsv``, pooled).

A bucket key is ``(kind, has_slots, negated, lab_unit_present)``:

- ``kind``: the parser's criterion kind;
- ``has_slots``: at least one of conditions, drugs, lab, time window or
  negation was extracted;
- ``negated``: the parser marked the criterion negated;
- ``lab_unit_present``: a lab check was extracted and it carries a unit.

A row counts as correct when segmentation is usable and the kind, every slot
and negation all match the label - the same definition
``labeling.evaluate`` uses for its calibration rows. Accuracy is shrunk toward
0.5 with a Laplace prior, ``(correct + 1) / (rows + 2)``, so a bucket with no
evidence is 0.5 and a bucket with a handful of rows cannot claim certainty.

Only buckets with at least :data:`MIN_BUCKET_ROWS` rows are committed below.
A sparser bucket inherits the nearest committed ancestor: the lookup drops
features from the right - ``(kind, has_slots, negated, lab_unit_present)`` ->
``(kind, has_slots, negated)`` -> ``(kind, has_slots)`` -> ``(kind,)`` - then
falls back to a cross-kind signature bucket, ``(ANY_KIND, has_slots, negated)``,
which pools every kind with that same slot/negation signature, and finally to
the global bucket. The signature step is what gives a kind with too few rows of
its own (performance_status, sex, stage) a measured value instead of the
global one. The global bucket is always committed, so a value is always found.

The labels are LLM annotators following the protocol, not humans: the table
measures agreement with an LLM proxy, and it is fitted and evaluated on the
same rows, so the reported ECE is in-sample. Treat it as a routing signal, not
as human-verified quality.
"""

from __future__ import annotations

from typing import Any

#: Feature order of a bucket key, most specific first.
FEATURE_NAMES = ("kind", "has_slots", "negated", "lab_unit_present")

#: Wildcard kind of a signature bucket: every kind pooled by (has_slots, negated).
ANY_KIND = "*"

#: Minimum rows before a bucket's own measurement is used.
MIN_BUCKET_ROWS = 20

#: Confidence when no bucket (not even the global one) matches.
PRIOR_CONFIDENCE = 0.5

#: Committed buckets: key -> (rows, correct, confidence), confidence being
#: ``(correct + 1) / (rows + 2)``. Every entry has at least
#: :data:`MIN_BUCKET_ROWS` rows; a key is either a prefix of the full feature
#: tuple or a signature ``(ANY_KIND, has_slots, negated)``.
CALIBRATION_TABLE: dict[tuple[object, ...], tuple[int, int, float]] = {
    (): (1644, 552, 0.335966),
    # Cross-kind signatures: the parent of a kind with no committed bucket.
    ("*", False, False): (513, 334, 0.650485),
    ("*", True, False): (999, 189, 0.189810),
    ("*", True, True): (132, 29, 0.223881),
    ("age",): (98, 91, 0.920000),
    ("comorbidity",): (40, 13, 0.333333),
    ("condition",): (533, 140, 0.263551),
    ("consent",): (173, 81, 0.468571),
    ("lab_value",): (80, 17, 0.219512),
    ("lifestyle",): (61, 10, 0.174603),
    ("medication",): (108, 18, 0.172727),
    ("other",): (150, 80, 0.532895),
    ("pregnancy",): (86, 24, 0.284091),
    ("prior_treatment",): (146, 40, 0.277027),
    ("procedure",): (137, 19, 0.143885),
    ("age", False): (92, 91, 0.978723),
    ("comorbidity", True): (36, 12, 0.342105),
    ("condition", False): (28, 3, 0.133333),
    ("condition", True): (505, 137, 0.272189),
    ("consent", False): (111, 79, 0.707965),
    ("consent", True): (62, 2, 0.046875),
    ("lab_value", True): (74, 13, 0.184211),
    ("lifestyle", True): (51, 2, 0.056604),
    ("medication", True): (98, 11, 0.120000),
    ("other", False): (148, 80, 0.540000),
    ("pregnancy", False): (44, 19, 0.434783),
    ("pregnancy", True): (42, 5, 0.136364),
    ("prior_treatment", True): (128, 26, 0.207692),
    ("procedure", True): (119, 10, 0.090909),
    ("age", False, False): (92, 91, 0.978723),
    ("comorbidity", True, False): (24, 8, 0.346154),
    ("condition", False, False): (28, 3, 0.133333),
    ("condition", True, False): (459, 126, 0.275488),
    ("condition", True, True): (46, 11, 0.250000),
    ("consent", False, False): (111, 79, 0.707965),
    ("consent", True, False): (56, 2, 0.051724),
    ("lab_value", True, False): (74, 13, 0.184211),
    ("lifestyle", True, False): (45, 0, 0.021277),
    ("medication", True, False): (74, 7, 0.105263),
    ("medication", True, True): (24, 4, 0.192308),
    ("other", False, False): (148, 80, 0.540000),
    ("pregnancy", False, False): (44, 19, 0.434783),
    ("pregnancy", True, False): (34, 3, 0.111111),
    ("prior_treatment", True, False): (110, 24, 0.223214),
    ("procedure", True, False): (109, 6, 0.063063),
    ("age", False, False, False): (92, 91, 0.978723),
    ("comorbidity", True, False, False): (22, 8, 0.375000),
    ("condition", False, False, False): (28, 3, 0.133333),
    ("condition", True, False, False): (459, 126, 0.275488),
    ("condition", True, True, False): (46, 11, 0.250000),
    ("consent", False, False, False): (111, 79, 0.707965),
    ("consent", True, False, False): (56, 2, 0.051724),
    ("lab_value", True, False, False): (28, 0, 0.033333),
    ("lab_value", True, False, True): (46, 13, 0.291667),
    ("lifestyle", True, False, False): (45, 0, 0.021277),
    ("medication", True, False, False): (74, 7, 0.105263),
    ("medication", True, True, False): (24, 4, 0.192308),
    ("other", False, False, False): (148, 80, 0.540000),
    ("pregnancy", False, False, False): (44, 19, 0.434783),
    ("pregnancy", True, False, False): (34, 3, 0.111111),
    ("prior_treatment", True, False, False): (110, 24, 0.223214),
    ("procedure", True, False, False): (107, 6, 0.064220),
}


def bucket_key(kind: str, slots: dict[str, Any]) -> tuple[object, ...]:
    """The full feature tuple of one parsed criterion."""
    lab = slots.get("lab")
    has_slots = bool(
        slots.get("conditions")
        or slots.get("drugs")
        or lab
        or slots.get("time_window")
        or slots.get("negated")
    )
    unit = ""
    if isinstance(lab, dict):
        unit = str(lab.get("unit") or "").strip()
    return (kind, has_slots, bool(slots.get("negated")), bool(unit))


def calibrated_confidence(kind: str, slots: dict[str, Any]) -> float:
    """Measured accuracy of ``(kind, slots)``'s bucket, shrunk and parent-filled."""
    key = bucket_key(kind, slots)
    for length in range(len(key), 0, -1):
        entry = CALIBRATION_TABLE.get(key[:length])
        if entry is not None:
            return entry[2]
    signature = CALIBRATION_TABLE.get((ANY_KIND, key[1], key[2]))
    if signature is not None:
        return signature[2]
    global_entry = CALIBRATION_TABLE.get(())
    if global_entry is not None:
        return global_entry[2]
    return PRIOR_CONFIDENCE
