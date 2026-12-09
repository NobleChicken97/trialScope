"""Tests for the rule-based eligibility parser (CP14-16 v1).

The case table is hand-written: each entry is one criterion string with the
expected kind, polarity and slots. The remaining tests cover segmentation
(header variants, spans, coverage), negation scope, unit normalization,
confidence levels, the Rust-shaped JSON output and the CLI store writer.
"""

from __future__ import annotations

import json
import os
import pathlib
from dataclasses import dataclass

import pytest
import zstandard as zstd

from eligibility_parser.calibration import (
    CALIBRATION_TABLE,
    MIN_BUCKET_ROWS,
    PRIOR_CONFIDENCE,
    calibrated_confidence,
)
from eligibility_parser.classify import AGE, BIOMARKER, KINDS, OTHER, classify
from eligibility_parser.cli import MANIFEST_FILE, RULES_FILE, _confidence_key, parse_store
from eligibility_parser.concepts import (
    DEFAULT_ONTOLOGY_DIR,
    ONTOLOGY_DIR_ENV,
    condition_mentions,
    normalise_phrase,
)
from eligibility_parser.parser import parse_trial, to_json_line
from eligibility_parser.segment import (
    _MARKER,
    _SEMICOLON,
    EXCLUSION,
    INCLUSION,
    _find_headers,
    segment,
)
from eligibility_parser.slots import (
    extract_slots,
    find_biomarkers,
    find_conditions,
    find_drugs,
    is_negation_heading,
)


@dataclass(frozen=True)
class Case:
    """One hand-written criterion string and its expected parse."""

    text: str
    kind: str
    polarity: str = INCLUSION
    lab: tuple[str, str, float, str] | None = None
    time_window: str | None = None
    negated: bool = False
    conditions: tuple[str, ...] = ()
    drugs: tuple[str, ...] = ()


CASES: tuple[Case, ...] = (
    # Age
    Case("Age 18 to 65 years.", "age"),
    Case("Participants must be at least 18 years old.", "age"),
    Case("Age >= 18 years", "age"),
    Case("Aged 65 years or older", "age"),
    Case("Between 18 and 55 years of age", "age"),
    # Sex
    Case("Males only", "sex"),
    Case("Sex: female", "sex"),
    Case("No females will be enrolled", "sex", negated=True),
    # Pregnancy and contraception
    Case("Participants who are pregnant", "pregnancy"),
    Case("Females of childbearing potential", "pregnancy"),
    Case("Willing to use contraception", "pregnancy"),
    Case("Breastfeeding women are excluded", "pregnancy", polarity=EXCLUSION),
    # Performance status
    Case("ECOG performance status 0-2", "performance_status"),
    Case("Karnofsky performance status >= 70", "performance_status"),
    Case("ECOG 0 or 1", "performance_status"),
    # Lab values
    Case("Creatinine < 1.5 mg/dL", "lab_value", lab=("creatinine", "<", 1.5, "mg/dL")),
    Case("Hemoglobin >= 9 g/dL", "lab_value", lab=("hemoglobin", ">=", 9.0, "g/dL")),
    Case("eGFR above 60", "lab_value", lab=("egfr", ">", 60.0, "")),
    Case(
        "Platelet count greater than 100,000/uL",
        "lab_value",
        polarity=EXCLUSION,
        lab=("platelet count", ">", 100000.0, "cells/uL"),
    ),
    Case(
        "Absolute neutrophil count >= 1.5 x10^3/uL",
        "lab_value",
        lab=("absolute neutrophil count", ">=", 1500.0, "cells/uL"),
    ),
    Case("AST/ALT <= 2.5 x ULN", "lab_value", lab=("ast/alt", "<=", 2.5, "x ULN")),
    Case(
        "Total bilirubin <= 2.0 mg/dL",
        "lab_value",
        lab=("total bilirubin", "<=", 2.0, "mg/dL"),
    ),
    Case("INR <= 1.5", "lab_value", lab=("inr", "<=", 1.5, "")),
    Case("Serum creatinine within normal limits", "lab_value"),
    # Stage
    Case("Stage II breast cancer", "stage", conditions=("breast cancer",)),
    Case("Histological grade 3 disease", "stage"),
    # Prior treatment
    Case(
        "Prior chemotherapy within 6 months",
        "prior_treatment",
        polarity=EXCLUSION,
        time_window="within 6 months",
    ),
    Case(
        "No prior treatment with warfarin",
        "prior_treatment",
        negated=True,
        drugs=("warfarin",),
    ),
    Case(
        "Received an investigational drug within 30 days",
        "prior_treatment",
        time_window="within 30 days",
        drugs=("investigational drug",),
    ),
    # Medication
    Case("Current medication: aspirin", "medication", drugs=("aspirin",)),
    Case("Taking systemic glucocorticoids", "medication", drugs=("glucocorticoids",)),
    # Condition and diagnosis
    Case(
        "Diagnosis of chronic plaque-type psoriasis",
        "condition",
        conditions=("chronic plaque-type psoriasis",),
    ),
    Case("History of diabetes", "condition", conditions=("diabetes",)),
    Case("Patients with breast cancer", "condition", conditions=("breast cancer",)),
    # Comorbidity
    Case(
        "History of clinically significant cardiovascular disease",
        "comorbidity",
        conditions=("cardiovascular disease",),
    ),
    Case("Uncontrolled hypertension", "comorbidity", conditions=("hypertension",)),
    Case("Active infection", "comorbidity"),
    # Procedure
    Case("Prior surgery within 4 weeks", "prior_treatment", time_window="within 4 weeks"),
    Case("Participants must undergo multiple venapunctures", "procedure"),
    Case("Planned surgical procedure", "procedure"),
    # Lifestyle
    Case("Current smokers", "lifestyle"),
    Case(
        "History of alcohol abuse within 5 years",
        "lifestyle",
        time_window="within 5 years",
    ),
    # Consent and logistics
    Case("Provide written informed consent", "consent"),
    Case("Willing and able to comply with the protocol", "consent"),
    Case("Able to communicate and participate in the whole study", "consent"),
    # Negation
    Case(
        "No history of cancer within 5 years",
        "condition",
        time_window="within 5 years",
        negated=True,
        conditions=("cancer",),
    ),
    Case("Without hypertension", "condition", negated=True, conditions=("hypertension",)),
    Case("Negative for HIV", "condition", negated=True, conditions=("HIV",)),
    Case("No evidence of hepatitis", "condition", negated=True, conditions=("hepatitis",)),
    Case(
        "No history of diabetes unless controlled",
        "condition",
        negated=True,
        conditions=("diabetes",),
    ),
    Case(
        "No evidence of disease, but cancer is allowed",
        "condition",
        conditions=("cancer",),
    ),
    Case(
        "Must not have received any other investigational drug",
        "prior_treatment",
        negated=True,
        drugs=("investigational drug",),
    ),
    # Time windows and medication
    Case(
        "Treatment with warfarin within 14 days",
        "prior_treatment",
        time_window="within 14 days",
        drugs=("warfarin",),
    ),
    Case(
        "Use of aspirin within 7 days",
        "medication",
        time_window="within 7 days",
        drugs=("aspirin",),
    ),
    Case("Known HIV infection", "condition", conditions=("HIV",)),
    Case("Chronic kidney disease", "condition", conditions=("kidney disease",)),
    # Malformed and unstructured
    Case("Body mass index 18-30 kg/m2", "other"),
    Case("Weight <= 102 kg", "other"),
    Case("Participants must be willing to fast for 8 hours", "consent"),
    Case("Negative pregnancy test", "pregnancy"),
    Case("Has a history of smoking within 1 year", "lifestyle", time_window="within 1 year"),
    Case("Currently receiving chemotherapy", "prior_treatment"),
    Case("History of organ transplant", "procedure"),
    Case("Subjects with severe renal impairment", "comorbidity"),
    Case("Life expectancy less than 12 weeks", "other"),
    Case("Must be able to swallow oral medication", "medication"),
    Case("Platelets < 75,000/mm3", "lab_value", lab=("platelets", "<", 75000.0, "cells/uL")),
    Case("eGFR below 30 mL/min", "lab_value", lab=("egfr", "<", 30.0, "mL/min")),
    Case("Serum potassium between 3.5 and 5.0 mmol/L", "lab_value"),
    Case(
        "No history of seizure disorder",
        "condition",
        negated=True,
        conditions=("seizure",),
    ),
    Case(
        "Any malignancy within the past 3 years",
        "condition",
        time_window="within the past 3 years",
        conditions=("malignancy",),
    ),
)


def _source(case: Case) -> str:
    header = "Inclusion Criteria:\n" if case.polarity == INCLUSION else "Exclusion Criteria:\n"
    return header + "* " + case.text + "\n"


@pytest.mark.parametrize("case", CASES, ids=[case.text for case in CASES])
def test_case(case: Case) -> None:
    segments = segment(_source(case))
    assert len(segments) == 1
    candidate = segments[0]
    assert candidate.polarity == case.polarity
    assert candidate.text == case.text
    assert classify(candidate.text) == case.kind
    slots = extract_slots(candidate.text)
    if case.lab is None:
        assert slots["lab"] is None
    else:
        lab = slots["lab"]
        assert lab is not None
        assert (
            lab["name"],
            lab["comparator"],
            lab["threshold"],
            lab["unit"],
        ) == case.lab
    assert slots["time_window"] == case.time_window
    assert slots["negated"] is case.negated
    assert tuple(slots["conditions"]) == case.conditions
    assert tuple(slots["drugs"]) == case.drugs


HEADER_VARIANTS = (
    ("Inclusion Criteria:", INCLUSION),
    ("INCLUSION CRITERIA", INCLUSION),
    ("**Inclusion Criteria:**", INCLUSION),
    ("Key Inclusion Criteria:", INCLUSION),
    ("* Inclusion Criteria:", INCLUSION),
    ("Inclusion:", INCLUSION),
    ("Main inclusion criteria", INCLUSION),
    ("The patient must meet the following inclusion criteria:", INCLUSION),
    ("Exclusion Criteria:", EXCLUSION),
    ("Key Exclusion Criteria:", EXCLUSION),
    ("EXCLUSION CRITERIA:", EXCLUSION),
)


@pytest.mark.parametrize(("header", "polarity"), HEADER_VARIANTS)
def test_header_variants(header: str, polarity: str) -> None:
    segments = segment(header + "\n* Age 18 to 65 years.\n")
    assert len(segments) == 1
    assert segments[0].polarity == polarity
    assert segments[0].text == "Age 18 to 65 years."


def test_inline_header_body_starts_after_colon() -> None:
    segments = segment("Inclusion Criteria: Age 18 to 65 years.\n")
    assert len(segments) == 1
    assert segments[0].text == "Age 18 to 65 years."
    assert segments[0].polarity == INCLUSION


def test_polarity_alternates_between_sections() -> None:
    text = (
        "Inclusion Criteria:\n"
        "* Age 18 to 65 years.\n"
        "Exclusion Criteria:\n"
        "* Pregnant women.\n"
        "* Creatinine > 2 mg/dL\n"
    )
    segments = segment(text)
    assert [candidate.polarity for candidate in segments] == [
        INCLUSION,
        EXCLUSION,
        EXCLUSION,
    ]


def test_spans_index_the_original_text() -> None:
    text = (
        "Inclusion Criteria:\r\n"
        "1. Age 18 to 65 years.\r\n"
        "2. No history of cancer.\r\n"
        "\r\n"
        "Exclusion Criteria:\r\n"
        "- Pregnant women.\r\n"
        "- Creatinine > 2 mg/dL\r\n"
    )
    segments = segment(text)
    assert len(segments) == 4
    for candidate in segments:
        assert text[candidate.start : candidate.end] == candidate.text


def test_no_non_whitespace_text_is_dropped() -> None:
    text = (
        "Some preamble that is not a criterion.\n"
        "Inclusion Criteria:\n"
        "* Age 18 to 65 years.\n"
        "* Creatinine < 1.5 mg/dL; hemoglobin >= 9 g/dL\n"
        "Exclusion Criteria:\n"
        "1. Pregnant women.\n"
        "2. Prior chemotherapy within 6 months\n"
        "Trailing prose after the last item.\n"
    )
    covered = [False] * len(text)
    for candidate in segment(text):
        for index in range(candidate.start, candidate.end):
            covered[index] = True
    for header in _find_headers(text):
        for index in range(header.line_start, header.body_start):
            covered[index] = True
    # Bullet markers and semicolons are structure, not criterion text.
    position = 0
    for line in text.splitlines(keepends=True):
        marker = _MARKER.match(line)
        if marker:
            for index in range(position, position + marker.end()):
                covered[index] = True
        position += len(line)
    for match in _SEMICOLON.finditer(text):
        covered[match.start()] = True
    missing = [
        index for index, char in enumerate(text) if not char.isspace() and not covered[index]
    ]
    assert missing == []


def test_preamble_is_kept() -> None:
    text = "All participants must be adults.\nInclusion Criteria:\n* Age 18 to 65 years.\n"
    segments = segment(text)
    assert segments[0].text == "All participants must be adults."
    assert segments[0].polarity == INCLUSION


def test_no_header_splits_sentences() -> None:
    segments = segment("Age 18 to 65 years. ECOG performance status 0-2.")
    assert [candidate.text for candidate in segments] == [
        "Age 18 to 65 years.",
        "ECOG performance status 0-2.",
    ]


def test_semicolon_splitting() -> None:
    segments = segment("Inclusion Criteria:\n* Age >= 18; ECOG 0-2; creatinine < 1.5 mg/dL\n")
    assert [candidate.text for candidate in segments] == [
        "Age >= 18",
        "ECOG 0-2",
        "creatinine < 1.5 mg/dL",
    ]


def test_numbered_and_bulleted_items() -> None:
    text = (
        "Inclusion Criteria:\n"
        "1. Age 18 to 65 years.\n"
        "2. ECOG 0-2\n"
        "Exclusion Criteria:\n"
        "* Pregnant women.\n"
        "* Prior chemotherapy within 6 months\n"
    )
    assert [candidate.text for candidate in segment(text)] == [
        "Age 18 to 65 years.",
        "ECOG 0-2",
        "Pregnant women.",
        "Prior chemotherapy within 6 months",
    ]


def test_continuation_lines_join_the_previous_item() -> None:
    text = (
        "Inclusion Criteria:\n"
        "* Participants must have a clinical or histological diagnosis of chronic\n"
        "  plaque-type psoriasis\n"
        "* Age 18 to 65 years.\n"
    )
    segments = segment(text)
    assert len(segments) == 2
    assert "chronic" in segments[0].text
    assert "plaque-type psoriasis" in segments[0].text


def test_abbreviations_do_not_split_sentences() -> None:
    segments = segment(
        "Inclusion Criteria:\n* Prior treatment with warfarin (e.g. Coumadin) is allowed.\n"
    )
    assert len(segments) == 1


def test_empty_and_header_only_text() -> None:
    assert segment("") == []
    assert segment("   \n\t\n") == []
    assert segment("Inclusion Criteria:\nExclusion Criteria:\n") == []


@pytest.mark.parametrize(
    ("text", "unit", "threshold"),
    (
        ("Hemoglobin >= 9 g/dL", "g/dL", 9.0),
        ("Creatinine < 1.5 mg/dl", "mg/dL", 1.5),
        ("Glucose <= 10 mmol/L", "mmol/L", 10.0),
        ("ALT <= 40 IU/L", "IU/L", 40.0),
        ("ANC >= 1.5 K/uL", "cells/uL", 1500.0),
        ("Platelets >= 100 x 10^3/uL", "cells/uL", 100000.0),
        ("Lymphocytes >= 1.0 x 10^9/L", "cells/uL", 1000.0),
    ),
)
def test_unit_normalization(text: str, unit: str, threshold: float) -> None:
    lab = extract_slots(text)["lab"]
    assert lab is not None
    assert lab["unit"] == unit
    assert lab["threshold"] == threshold


def test_negation_requires_an_anchor() -> None:
    assert extract_slots("Not specified")["negated"] is False


def test_negation_scope_ends_at_termination_and_clause() -> None:
    assert extract_slots("Without hypertension or diabetes")["negated"] is True
    assert extract_slots("No history of diabetes unless controlled")["negated"] is True
    assert extract_slots("No evidence of disease, but cancer is allowed")["negated"] is False
    assert extract_slots("No history of anything. Cancer is allowed")["negated"] is False
    assert extract_slots("History of cancer")["negated"] is False


def test_negation_ignores_quantity_bounds() -> None:
    assert extract_slots("No more than 5 mg of warfarin")["negated"] is False


def test_range_comparator_is_not_a_lab_check() -> None:
    assert extract_slots("Serum potassium between 3.5 and 5.0 mmol/L")["lab"] is None


def test_time_window_variants() -> None:
    assert extract_slots("Donated blood within the previous 3 months")["time_window"] == (
        "within the previous 3 months"
    )
    assert extract_slots("In the past 2 weeks")["time_window"] == "In the past 2 weeks"
    assert extract_slots("5 years ago")["time_window"] == "5 years ago"
    assert extract_slots("Age 18 to 65 years")["time_window"] is None


def test_classify_returns_known_kinds() -> None:
    for case in CASES:
        assert case.kind in KINDS
    assert classify("") == OTHER


def test_confidence_levels() -> None:
    text = (
        "Inclusion Criteria:\n"
        "* Creatinine < 1.5 mg/dL\n"
        "* Age 18 to 65 years.\n"
        "* Blah blah\n"
        "* Within 6 months\n"
    )
    rules = parse_trial({"nct_id": "NCT00000001", "eligibility_text": text})
    # Measured bucket accuracies: lab with unit, age without slots,
    # unstructured other, other with a time window (parent-filled).
    assert [criterion["confidence"] for criterion in rules["criteria"]] == [
        0.291667,
        0.978723,
        0.54,
        0.532895,
    ]


def test_calibration_table_entries_are_shrunk_accuracies() -> None:
    for key, (rows, correct, confidence) in CALIBRATION_TABLE.items():
        assert len(key) <= 4, key
        assert rows >= MIN_BUCKET_ROWS, key
        assert 0 <= correct <= rows, key
        assert confidence == pytest.approx((correct + 1) / (rows + 2), abs=1e-6), key


def test_calibration_lookup_uses_the_nearest_committed_parent() -> None:
    # 'age' with slots but no lab unit has only 6 rows: not committed, so it
    # inherits the kind-level value - even though a cross-kind signature with
    # the same (has_slots, negated) shape exists.
    assert ("age", True, False, False) not in CALIBRATION_TABLE
    assert ("*", True, False) in CALIBRATION_TABLE
    assert calibrated_confidence("age", {"time_window": "within 6 months"}) == 0.92
    # A committed full bucket wins over its ancestors.
    assert calibrated_confidence("consent", {"conditions": ["x"]}) == 0.051724


def test_calibration_signature_fallback() -> None:
    # performance_status, sex and stage have too few rows for a kind-level
    # bucket, so each falls back to the pooled (has_slots, negated) signature
    # instead of the global bucket.
    assert calibrated_confidence("performance_status", {}) == 0.650485
    assert calibrated_confidence("sex", {"conditions": ["x"]}) == 0.189810
    assert calibrated_confidence("stage", {"conditions": ["x"], "negated": True}) == 0.223881
    # A kind with no rows at all resolves through the signature pool too.
    assert calibrated_confidence("not_a_kind", {}) == 0.650485
    # 'negated' implies 'has_slots', so only these three signatures are
    # reachable - and all of them are committed; the global bucket is a
    # safety net, not the value any kind actually uses.
    for has_slots, negated in ((False, False), (True, False), (True, True)):
        assert ("*", has_slots, negated) in CALIBRATION_TABLE
    assert CALIBRATION_TABLE[()] == (1644, 552, 0.335966)


def test_parse_trial_mirrors_the_rust_rule_model() -> None:
    record = {
        "nct_id": "NCT01234567",
        "eligibility_text": (
            "Inclusion Criteria:\n"
            "* Age 18 to 65 years.\n"
            "* Creatinine < 1.5 mg/dL\n"
            "Exclusion Criteria:\n"
            "* Pregnant women.\n"
        ),
    }
    rules = parse_trial(record)
    assert list(rules) == ["trial_nct", "criteria"]
    assert rules["trial_nct"] == "NCT01234567"
    assert [criterion["id"] for criterion in rules["criteria"]] == [0, 1, 2]
    assert rules["criteria"][1]["confidence"] == 0.291667
    assert rules["criteria"][2]["polarity"] == EXCLUSION
    first = rules["criteria"][0]
    assert list(first) == ["id", "polarity", "kind", "slots", "confidence", "span", "text"]
    assert list(first["slots"]) == ["conditions", "drugs", "lab", "time_window", "negated"]
    assert list(rules["criteria"][1]["slots"]) == [
        "conditions",
        "drugs",
        "lab",
        "time_window",
        "negated",
        "labs",
    ]
    assert first["span"] == [22, 41]
    assert json.loads(to_json_line(rules)) == rules


@pytest.mark.parametrize("text", (None, "", "   \n  "))
def test_parse_trial_without_eligibility_text(text: str | None) -> None:
    rules = parse_trial({"nct_id": "NCT00000002", "eligibility_text": text})
    assert rules == {"trial_nct": "NCT00000002", "criteria": []}


def test_cli_parse_store(tmp_path) -> None:
    records = [
        {"nct_id": "NCT1", "eligibility_text": "Inclusion Criteria:\n* Age 18 to 65 years.\n"},
        {"nct_id": "NCT2", "eligibility_text": None},
        {
            "nct_id": "NCT3",
            "eligibility_text": "Exclusion Criteria:\n* Creatinine < 1.5 mg/dL\n",
        },
    ]
    input_dir = tmp_path / "in"
    input_dir.mkdir()
    payload = "".join(json.dumps(record) + "\n" for record in records)
    (input_dir / "docs.jsonl.zst").write_bytes(zstd.ZstdCompressor().compress(payload.encode()))
    out_dir = tmp_path / "out"
    manifest = parse_store(input_dir, out_dir)
    assert manifest["counts"] == {
        "records": 3,
        "records_with_text": 2,
        "records_without_text": 1,
        "trials_with_criteria": 2,
        "criteria": 2,
    }
    assert manifest["kind_distribution"] == {"age": 1, "lab_value": 1}
    assert manifest["polarity_distribution"] == {"exclusion": 1, "inclusion": 1}
    # Exact confidence values, not rounded to one decimal: age-without-slots
    # and lab-with-unit keep their own keys.
    assert manifest["confidence_histogram"] == {"0.978723": 1, "0.291667": 1}
    assert manifest["unstructured"]["rate"] == 0.0
    assert (out_dir / MANIFEST_FILE).is_file()
    with (out_dir / RULES_FILE).open("rb") as handle:
        raw = zstd.ZstdDecompressor().stream_reader(handle).read()
    lines = raw.decode("utf-8").splitlines()
    assert len(lines) == 2
    assert json.loads(lines[0])["trial_nct"] == "NCT1"


def test_confidence_histogram_keys_are_exact_values() -> None:
    values = {entry[2] for entry in CALIBRATION_TABLE.values()} | {PRIOR_CONFIDENCE}
    keys = {_confidence_key(value) for value in values}
    # One key per distinct confidence: rounding to 1 or 2 decimals would merge
    # values such as 0.275488, 0.277027 and 0.284091.
    assert len(keys) == len(values)
    for value in values:
        assert float(_confidence_key(value)) == value


def test_cli_limit(tmp_path) -> None:
    records = [
        {
            "nct_id": f"NCT{index}",
            "eligibility_text": "Inclusion Criteria:\n* Age 18 to 65 years.\n",
        }
        for index in range(5)
    ]
    input_dir = tmp_path / "in"
    input_dir.mkdir()
    payload = "".join(json.dumps(record) + "\n" for record in records)
    (input_dir / "docs.jsonl.zst").write_bytes(zstd.ZstdCompressor().compress(payload.encode()))
    manifest = parse_store(input_dir, tmp_path / "out", limit=2)
    assert manifest["counts"]["records"] == 2
    assert manifest["counts"]["criteria"] == 2


# --- v2: negation inheritance, ontology concepts, lab lists, extra rules -------------------


def test_heading_negation_inherits_into_list_items() -> None:
    text = (
        "Exclusion Criteria:\n"
        "No concurrent uncontrolled illness, including, but not limited to, any of the following:\n"
        "* Ongoing or active infection\n"
        "* Cardiac arrhythmia\n"
    )
    rules = parse_trial({"nct_id": "NCT1", "eligibility_text": text})
    assert [criterion["slots"]["negated"] for criterion in rules["criteria"]] == [True, True, True]


def test_heading_negation_stops_at_sentence_like_item() -> None:
    text = (
        "Exclusion Criteria:\n"
        "No history of:\n"
        "* hepatitis\n"
        "* Fertile patients must use effective contraception\n"
        "* tuberculosis\n"
    )
    rules = parse_trial({"nct_id": "NCT2", "eligibility_text": text})
    assert [criterion["slots"]["negated"] for criterion in rules["criteria"]] == [
        False,
        True,
        False,
        False,
    ]


def test_heading_negation_stops_at_period() -> None:
    text = "No history of:\n* hepatitis.\n* tuberculosis\n"
    rules = parse_trial({"nct_id": "NCT3", "eligibility_text": text})
    negated = [criterion["slots"]["negated"] for criterion in rules["criteria"]]
    assert negated == [False, True, False]


def test_heading_negation_resets_at_new_heading() -> None:
    text = "No history of:\n* hepatitis\nFollow-up requirements:\n* clinic visit\n"
    rules = parse_trial({"nct_id": "NCT4", "eligibility_text": text})
    assert [criterion["slots"]["negated"] for criterion in rules["criteria"]] == [
        False,
        False,
        False,
    ]


def test_is_negation_heading_detects_negated_list_heading() -> None:
    assert is_negation_heading("No history of:")
    assert is_negation_heading("No concurrent uncontrolled illness, including:") is True
    assert is_negation_heading("Exclusion Criteria:") is False
    assert is_negation_heading("No more than 5 mg:") is False
    assert is_negation_heading("History of hepatitis") is False


def test_extract_slots_inherited_negation_marks_negated() -> None:
    assert extract_slots("hepatitis", inherited_negation=True)["negated"] is True
    assert extract_slots("hepatitis")["negated"] is False


@pytest.mark.parametrize(
    "text",
    ("No feeding tubes", "No requirement for IV alimentation"),
)
def test_negation_anchors_procedures(text: str) -> None:
    assert extract_slots(text)["negated"] is True


@pytest.mark.parametrize("text", ("non pregnant", "non smoking", "non breast feeding"))
def test_negation_non_prefix(text: str) -> None:
    assert extract_slots(text)["negated"] is True


def test_non_prefix_does_not_negate_a_hyphenated_condition() -> None:
    assert extract_slots("non-Hodgkin's lymphoma")["negated"] is False


# The full MeSH/RxNorm tables live in data/ontologies, which is gitignored, so
# ontology-backed cases are skipped where the data is absent (e.g. CI).
_ONTOLOGY_DIR = pathlib.Path(os.environ.get(ONTOLOGY_DIR_ENV) or DEFAULT_ONTOLOGY_DIR)
requires_ontology = pytest.mark.skipif(
    not (_ONTOLOGY_DIR / "mesh_terms.tsv.zst").exists(),
    reason="ontology data absent (data/ontologies is gitignored); run scripts/fetch_ontology.sh",
)


@requires_ontology
def test_negation_uses_ontology_anchors() -> None:
    assert extract_slots("No malabsorption syndrome")["negated"] is True
    assert extract_slots("No history of allergic reactions to lapatinib")["negated"] is True


def test_negation_trigger_without_an_anchor_stays_false() -> None:
    assert extract_slots("Not specified")["negated"] is False


@requires_ontology
def test_condition_prefers_the_specific_concept() -> None:
    assert find_conditions("pancreatic cancer") == ["pancreatic cancer"]
    assert find_conditions("congestive heart failure") == ["congestive heart failure"]


def test_condition_keeps_the_lexicon_over_a_generic_extension() -> None:
    assert find_conditions("Known HIV infection") == ["HIV"]
    assert find_conditions("History of seizure disorder") == ["seizure"]


def test_generic_mesh_words_are_not_conditions() -> None:
    assert find_conditions("The patient may move to Boston") == []
    assert find_conditions("See Disease Characteristics") == []


@requires_ontology
def test_drug_ontology_finds_rxnorm_names() -> None:
    assert "lapatinib" in find_drugs("Treatment with lapatinib")
    assert "immunosuppressants" in find_drugs("No concurrent glucocorticoids or immunosuppressants")


def test_drug_ontology_noise_is_filtered() -> None:
    assert find_drugs("radiation therapy") == []
    assert "pci" not in find_drugs("Eligible for coronary intervention such as PCI or CABG")


def test_normalise_phrase() -> None:
    assert normalise_phrase("Non-Hodgkin's Lymphoma") == "non hodgkin s lymphoma"
    assert normalise_phrase("  CRP,  mg/dL ") == "crp mg dl"


def test_ontology_dir_override_falls_back_to_lexicon(monkeypatch, tmp_path) -> None:
    monkeypatch.setenv(ONTOLOGY_DIR_ENV, str(tmp_path))
    assert condition_mentions("pancreatic cancer") == []


KIND_RULES: tuple[tuple[str, str], ...] = (
    # Consent and logistics
    ("Understand conversational English", "consent"),
    ("Have the ability to use a telephone without assistance", "consent"),
    ("covered by health insurance", "consent"),
    ("Resident in the UK", "consent"),
    ("unable to read English", "consent"),
    # Procedure: devices, surgery, imaging, interventions
    ("No feeding tubes", "procedure"),
    ("Patient implanted (primo implantation or replacement) with an ICD", "procedure"),
    ("requiring spinal anesthesia", "procedure"),
    ("Eligible for coronary intervention such as PCI or CABG", "procedure"),
    ("Arterial embolization", "procedure"),
    ("Ever receiving blood transfusion in the past 12 months", "procedure"),
    ("undergoing first IVF cycle with transfer", "procedure"),
    # Lab values
    ("SGOT or SGPT \u2264 2.5 times upper limit of normal (ULN)", "lab_value"),
    ("Cardiac ejection fraction normal by echocardiogram or MUGA", "lab_value"),
    ("Genotype 1 HCV RNA greater than or equal to 100,000 IU/mL.", "lab_value"),
    ("INR greater than 1.5", "lab_value"),
    ("ALT and/or AST > 1.5\u00d7 upper limit of normal", "lab_value"),
    # Medication classes
    ("no concurrent CYP3A4 inhibitors", "medication"),
    ("herbal or dietary supplements", "medication"),
    ("Concurrent bisphosphonates or epoetin alfa allowed", "medication"),
    ("Patients currently on other protease inhibitors", "medication"),
    # Prior treatment
    ("must have had brain irradiation (whole brain or gamma knife)", "prior_treatment"),
    ("Three or more prior lines of systemic therapy for GBM.", "prior_treatment"),
    ("Previously received organ or stem cell transplantation", "prior_treatment"),
    ("Vaccination within 14 days prior to screening", "prior_treatment"),
    # Age
    ("\\<= 3 days old", "age"),
    ("Adults \\>/= 18 years", "age"),
    ("Patients aged over 20", "age"),
    ("18 years and above", "age"),
    ("Adult", "age"),
    ("Age <18 years or >80 years", "age"),
    # Sex, stage, other
    ("female", "sex"),
    ("Male and female", "sex"),
    ("Stage IIIB non-small cell lung cancer", "stage"),
    ("See Disease Characteristics", "other"),
)


@pytest.mark.parametrize(("text", "kind"), KIND_RULES, ids=[text for text, _ in KIND_RULES])
def test_kind_rule(text: str, kind: str) -> None:
    assert classify(text) == kind


def test_lab_keeps_markdown_escaped_comparator() -> None:
    assert extract_slots("Creatinine \\< 1.5 mg/dL")["lab"] == {
        "name": "creatinine",
        "comparator": "<",
        "threshold": 1.5,
        "unit": "mg/dL",
    }


def test_lab_multiple_analytes_in_the_name() -> None:
    lab = extract_slots("SGOT or SGPT \u2264 2.5 times upper limit of normal (ULN)")["lab"]
    assert lab == {"name": "sgot", "comparator": "<=", "threshold": 2.5, "unit": "x ULN"}


def test_lab_multiplication_sign_unit() -> None:
    lab = extract_slots("ALT and/or AST > 1.5\u00d7 upper limit of normal (ULN)")["lab"]
    assert lab == {"name": "alt", "comparator": ">", "threshold": 1.5, "unit": "x ULN"}


def test_lab_without_unit() -> None:
    lab = extract_slots("INR greater than 1.5")["lab"]
    assert lab == {"name": "inr", "comparator": ">", "threshold": 1.5, "unit": ""}


MULTI_LAB = "Hemoglobin >= 9 g/dL and platelets >= 100,000/mm3"


def test_multi_lab_extra_field_is_absent_by_default() -> None:
    slots = extract_slots(MULTI_LAB)
    assert "labs" not in slots
    assert slots["lab"] == {
        "name": "hemoglobin",
        "comparator": ">=",
        "threshold": 9.0,
        "unit": "g/dL",
    }


def test_multi_lab_extra_field_with_flag() -> None:
    slots = extract_slots(MULTI_LAB, extra_labs=True)
    labs = slots["labs"]
    assert isinstance(labs, list) and len(labs) == 2
    assert labs[0] == slots["lab"]
    assert labs[1]["name"] == "platelets"
    assert labs[1]["threshold"] == 100000.0


def test_single_lab_extra_field_mirrors_lab() -> None:
    slots = extract_slots("Creatinine < 1.5 mg/dL", extra_labs=True)
    assert slots["labs"] == [slots["lab"]]


def test_parse_trial_emits_the_extra_lab_field() -> None:
    rules = parse_trial(
        {"nct_id": "NCT5", "eligibility_text": f"Inclusion Criteria:\n* {MULTI_LAB}\n"}
    )
    slots = rules["criteria"][0]["slots"]
    assert slots["lab"]["name"] == "hemoglobin"
    assert [item["name"] for item in slots["labs"]] == ["hemoglobin", "platelets"]


@pytest.mark.parametrize(
    ("text", "window"),
    (
        ("More than 28 days since prior investigational agents", "More than 28 days"),
        ("At least 6 months before enrollment", "At least 6 months"),
        ("in the past year", "past year"),
        ("\\>2 months", ">2 months"),
    ),
)
def test_time_window_variants_v2(text: str, window: str) -> None:
    assert extract_slots(text)["time_window"] == window


def test_time_window_is_not_an_age_bound() -> None:
    assert extract_slots("Age >= 18 years")["time_window"] is None


# ------------------------------------------------ TREC-PM false-exclusion modes
@requires_ontology
def test_another_lung_cancer_subtype_drops_the_qualifier() -> None:
    """`another` is a qualifier, not part of the condition slot."""
    conditions = find_conditions("Patients diagnosed with another lung cancer subtype")
    assert conditions
    assert all(not condition.lower().startswith("another") for condition in conditions)
    assert "lung cancer" in conditions


def test_non_small_cell_lung_cancer_is_one_negated_compound() -> None:
    """`non-small` is a concept, not `non` + `small` negation."""
    slots = extract_slots("Histologically confirmed small cell lung cancer")
    assert slots["negated"] is False
    assert extract_slots("non-small cell lung cancer")["negated"] is False


def test_qtc_risk_text_is_not_an_age_criterion() -> None:
    text = (
        "Any possible factors increasing the risk of QTc extending or leading to "
        "arrhythmia, such as heart failure, hypokalemia, congenital long QT syndrome, "
        "any first degree relative suffered from long QT syndrome or undertook "
        "unexplained sudden death under 40 years old, or taking any drug leading to a "
        "longer QTc."
    )
    assert classify(text) != AGE


def test_five_years_free_of_malignancy_is_not_an_age_criterion() -> None:
    assert classify("Patient who are at least 5 years free of melanoma") != AGE
    assert classify(">5.0 years of treatment with imatinib for metastatic disease") != AGE
    assert (
        classify(
            "No evidence of any prior malignancies for at least 5 years with no evidence of "
            "recurrence"
        )
        != AGE
    )


def test_non_age_durations_do_not_become_age_criteria() -> None:
    for text in (
        "No clinically significant cardiovascular disease < 1 year prior to study",
        "No spontaneous menses >= 1 year, or",
        "No menses for < 1 year with follicle-stimulating hormone (FSH) and estradiol levels "
        "in postmenopausal range",
        "Women of childbearing potential are those who are < 60 years old",
        "Body weight of > 40 kg or greater at screening for subjects less than 18 years of age",
        "Performance Status: Lansky (for participants 10 years of age or younger) or Karnofsky "
        "(for participants older than 10 years) performance score greater than 50",
    ):
        assert classify(text) != AGE, text


def test_consent_clause_mentioning_an_age_is_not_an_age_criterion() -> None:
    text = (
        "For Japan only: written consent is necessary both from the patient and "
        "his/her legal representative if he/she is under the age of 20 years."
    )
    assert classify(text) != AGE


def test_age_construction_still_classifies_as_age() -> None:
    assert classify("Age 18 to 65 years.") == AGE
    assert classify("Participants must be at least 18 years old.") == AGE
    assert classify("Between 18 and 55 years of age") == AGE
    assert classify("Aged 65 years or older") == AGE


def test_gene_variant_is_a_biomarker_criterion() -> None:
    text = "Documented EGFR T790M mutation positive disease"
    assert classify(text) == BIOMARKER
    assert "EGFR T790M" in find_biomarkers(text)
    assert extract_slots(text)["biomarkers"] == ["EGFR T790M"]
    # The kidney-function analyte eGFR is not a biomarker, and a criterion
    # without a gene keeps the canonical five-key shape.
    assert classify("eGFR above 60 mL/min") != BIOMARKER
    assert "biomarkers" not in extract_slots("Creatinine < 1.5 mg/dL")
