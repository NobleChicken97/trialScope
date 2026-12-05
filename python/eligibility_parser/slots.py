"""Structured slot extraction from one eligibility criterion.

Extracts the slots of the Rust rule model (``crates/eligibility/src/criterion.rs``,
``Slots``): conditions, drugs, a single lab check (name, comparator, threshold,
unit), a time window and NegEx-style negation.

The concept recognition is deliberately small: a built-in list of common
condition and drug names and lab analytes, matched case-insensitively as
phrases. There is no MeSH or RxNorm mapping in v1.

Units are normalized to a canonical set (``mg/dL``, ``g/dL``, ``mmol/L``,
``IU/L``, ``cells/uL``); count units written as thousands (``K/uL``,
``10^3/uL``, ``10^9/L``) are converted to ``cells/uL`` with the threshold
scaled, and any other unit is kept as written.
"""

from __future__ import annotations

import re
from collections.abc import Iterable

#: Canonical condition names recognized in criterion text.
CONDITION_TERMS = (
    "Alzheimer's disease",
    "Parkinson's disease",
    "acute myeloid leukemia",
    "anemia",
    "asthma",
    "breast cancer",
    "cancer",
    "carcinoma",
    "cardiovascular disease",
    "chronic obstructive pulmonary disease",
    "chronic plaque-type psoriasis",
    "cirrhosis",
    "colorectal cancer",
    "COPD",
    "Crohn's disease",
    "cystic fibrosis",
    "depression",
    "diabetes",
    "epilepsy",
    "heart failure",
    "hepatitis",
    "HIV",
    "hypertension",
    "kidney disease",
    "leukemia",
    "liver cirrhosis",
    "lupus",
    "lymphoma",
    "malignancy",
    "melanoma",
    "multiple myeloma",
    "multiple sclerosis",
    "non-small cell lung cancer",
    "prostate cancer",
    "psoriasis",
    "renal failure",
    "rheumatoid arthritis",
    "schizophrenia",
    "seizure",
    "sickle cell disease",
    "solid tumor",
    "solid tumours",
    "type 2 diabetes",
    "ulcerative colitis",
)

#: Canonical drug names recognized in criterion text.
DRUG_TERMS = (
    "acetaminophen",
    "aspirin",
    "atorvastatin",
    "bevacizumab",
    "brodalumab",
    "corticosteroids",
    "cyclosporine",
    "glucocorticoids",
    "heparin",
    "ibuprofen",
    "insulin",
    "interferon",
    "investigational drug",
    "ipilimumab",
    "metformin",
    "methotrexate",
    "morphine",
    "nivolumab",
    "omeprazole",
    "oxycodone",
    "pembrolizumab",
    "placebo",
    "prednisolone",
    "prednisone",
    "rituximab",
    "study drug",
    "tacrolimus",
    "trastuzumab",
    "warfarin",
)

#: Laboratory analyte names recognized in criterion text.
LAB_ANALYTES = (
    "absolute neutrophil count",
    "alanine aminotransferase",
    "alkaline phosphatase",
    "aspartate aminotransferase",
    "alt/ast",
    "ast/alt",
    "beta-hcg",
    "creatine kinase",
    "creatinine clearance",
    "white blood cell count",
    "total bilirubin",
    "transaminases",
    "albumin",
    "aptt",
    "bilirubin",
    "calcium",
    "cortisol",
    "creatinine",
    "egfr",
    "ferritin",
    "gfr",
    "glucose",
    "haemoglobin",
    "hba1c",
    "hcg",
    "hemoglobin",
    "hgb",
    "inr",
    "ldh",
    "lipase",
    "lymphocytes",
    "neutrophils",
    "platelet count",
    "platelets",
    "potassium",
    "proteinuria",
    "sodium",
    "tsh",
    "uric acid",
    "vitamin d",
    "wbc",
    "white blood cell",
    "alt",
    "anc",
    "ast",
    "ck",
    "pt",
)

#: Comparator spellings mapped to the Rust comparator symbols.
_COMPARATOR_ALIASES: tuple[tuple[str, str], ...] = (
    ("greater than or equal to", ">="),
    ("less than or equal to", "<="),
    ("no more than", "<="),
    ("no less than", ">="),
    ("not exceeding", "<="),
    ("not less than", ">="),
    ("at least", ">="),
    ("at most", "<="),
    ("greater than", ">"),
    ("less than", "<"),
    ("exceeds", ">"),
    ("exceeding", ">"),
    ("above", ">"),
    ("below", "<"),
    ("under", "<"),
    ("over", ">"),
    ("<=", "<="),
    (">=", ">="),
    ("=<", "<="),
    ("=>", ">="),
    ("\u2264", "<="),
    ("\u2265", ">="),
    ("<", "<"),
    (">", ">"),
    ("=", "="),
)

#: Unit spellings mapped to (canonical unit, multiplier for the threshold).
_UNIT_ALIASES: tuple[tuple[str, str, float], ...] = (
    ("x 10^9/l", "cells/uL", 1000.0),
    ("x 10^3/ul", "cells/uL", 1000.0),
    ("x 10^3/µl", "cells/uL", 1000.0),
    ("x10^9/l", "cells/uL", 1000.0),
    ("x10^3/ul", "cells/uL", 1000.0),
    ("x10^3/µl", "cells/uL", 1000.0),
    ("10^9/l", "cells/uL", 1000.0),
    ("10^3/ul", "cells/uL", 1000.0),
    ("10^3/µl", "cells/uL", 1000.0),
    ("cells/mm3", "cells/uL", 1.0),
    ("cells/ul", "cells/uL", 1.0),
    ("cells/µl", "cells/uL", 1.0),
    ("mmol/l", "mmol/L", 1.0),
    ("mg/dl", "mg/dL", 1.0),
    ("g/dl", "g/dL", 1.0),
    ("iu/l", "IU/L", 1.0),
    ("meq/l", "mEq/L", 1.0),
    ("µg/ml", "µg/mL", 1.0),
    ("ug/ml", "µg/mL", 1.0),
    ("ng/ml", "ng/mL", 1.0),
    ("pg/ml", "pg/mL", 1.0),
    ("ml/min", "mL/min", 1.0),
    ("mmhg", "mmHg", 1.0),
    ("k/ul", "cells/uL", 1000.0),
    ("k/µl", "cells/uL", 1000.0),
    ("x uln", "x ULN", 1.0),
    ("/mm3", "cells/uL", 1.0),
    ("/ul", "cells/uL", 1.0),
    ("/µl", "cells/uL", 1.0),
    ("u/l", "IU/L", 1.0),
    ("uln", "ULN", 1.0),
    ("%", "%", 1.0),
)

#: Count phrases accepted in a time window ("within 6 months").
_TIME_COUNTS = (
    r"\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|twenty-four"
)
#: Time units accepted in a time window.
_TIME_UNITS = r"hours?|days?|weeks?|months?|years?"
#: "within 6 months", "in the past 5 years", "over the last 2 weeks", ...
_TIME_WINDOW = re.compile(
    rf"(?i)\b(?:"
    rf"within\s+(?:the\s+)?(?:past|last|previous)\s+"
    rf"|in\s+the\s+(?:past|last|previous)\s+"
    rf"|during\s+the\s+(?:past|last|previous)\s+"
    rf"|over\s+the\s+(?:past|last)\s+"
    rf"|within\s+"
    rf"|(?:past|last|previous|prior)\s+"
    rf")(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})\b"
)
#: "5 years ago", "3 months prior", ...
_TIME_AGO = re.compile(rf"(?i)\b(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})\s+(?:ago|prior|before)\b")

#: NegEx-style negation triggers, longest first.
_NEG_TRIGGERS = re.compile(
    r"(?i)\b(?:"
    r"no\s+history\s+of|history\s+of\s+no|no\s+evidence\s+of|free\s+of|negative\s+for"
    r"|absence\s+of|without|denies|denied|never|not|no"
    r")\b"
)

#: Terms that end a negation scope.
_TERMINATIONS = re.compile(r"(?i)\b(?:unless|except|but|however|other\s+than|apart\s+from)\b")

#: Clause boundary: a negation never crosses a sentence or list separator.
_CLAUSE_END = re.compile(r"[.;:]")

#: Extra anchors for negation besides conditions, drugs and the lab analyte.
_NEG_ANCHORS = re.compile(
    r"(?i)\b(?:pregnan(?:t|cy)|breastfeed\w*|lactating|smok\w*|tobacco|alcohol\w*"
    r"|males?|females?|contraception)\b"
)

#: Words after "no"/"not" that make it a quantity bound, not a negation.
_QUANTITY_BOUND = re.compile(r"(?i)\s*(?:more|less|greater|fewer|longer|later)\s+than\b")

_NUMBER = r"\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?"


def _alternation(options: tuple[str, ...] | list[str]) -> str:
    """Longest-first escaped alternation, so phrases win over their parts."""
    unique = sorted({option for option in options}, key=lambda option: (-len(option), option))
    return "|".join(re.escape(option) for option in unique)


def _term_lookup(terms: tuple[str, ...]) -> dict[str, str]:
    """Casefolded spelling -> canonical spelling."""
    lookup: dict[str, str] = {}
    for term in terms:
        lookup.setdefault(term.casefold(), term)
    return lookup


_CONDITION_LOOKUP = _term_lookup(CONDITION_TERMS)
_DRUG_LOOKUP = _term_lookup(DRUG_TERMS)
_ANALYTE_LOOKUP = _term_lookup(LAB_ANALYTES)

_CONDITION_RE = re.compile(
    r"(?i)(?<![\w-])(?:" + _alternation(CONDITION_TERMS) + r")(?![\w-])"
)
_DRUG_RE = re.compile(r"(?i)(?<![\w-])(?:" + _alternation(DRUG_TERMS) + r")(?![\w-])")
_ANALYTE_RE = re.compile(r"(?i)(?<![\w-])(?:" + _alternation(LAB_ANALYTES) + r")(?![\w-])")

_COMPARATOR_SYMBOLS = dict(_COMPARATOR_ALIASES)
_UNIT_CANONICAL = {alias.casefold(): (unit, scale) for alias, unit, scale in _UNIT_ALIASES}

_LAB_RE = re.compile(
    r"(?i)(?P<name>" + _alternation(LAB_ANALYTES) + r")"
    r"\s*(?:(?:levels?|counts?|values?|concentration|of|is|are|was|were"
    r"|should\s+be|must\s+be|:)\s*)*"
    r"(?P<comparator>" + _alternation([alias for alias, _ in _COMPARATOR_ALIASES]) + r")"
    r"\s*(?P<number>" + _NUMBER + r")\s*"
    r"(?:(?P<unit>" + _alternation([alias for alias, _, _ in _UNIT_ALIASES]) + r"))?"
)


def _find_terms(
    text: str, pattern: re.Pattern[str], lookup: dict[str, str]
) -> list[tuple[str, int, int]]:
    """All non-overlapping term matches as (canonical name, start, end)."""
    found: list[tuple[str, int, int]] = []
    for match in pattern.finditer(text):
        canonical = lookup.get(match.group(0).casefold())
        if canonical is not None:
            found.append((canonical, match.start(), match.end()))
    return found


def find_conditions(text: str) -> list[str]:
    """Canonical condition names mentioned in ``text``, in order, deduplicated."""
    names: list[str] = []
    for name, _, _ in _find_terms(text, _CONDITION_RE, _CONDITION_LOOKUP):
        if name not in names:
            names.append(name)
    return names


def find_drugs(text: str) -> list[str]:
    """Canonical drug names mentioned in ``text``, in order, deduplicated."""
    names: list[str] = []
    for name, _, _ in _find_terms(text, _DRUG_RE, _DRUG_LOOKUP):
        if name not in names:
            names.append(name)
    return names


def has_lab_analyte(text: str) -> bool:
    """Whether ``text`` mentions a known laboratory analyte."""
    return _ANALYTE_RE.search(text) is not None


def _parse_lab(text: str) -> dict[str, object] | None:
    """First complete lab check (name, comparator, number, optional unit)."""
    match = _LAB_RE.search(text)
    if match is None:
        return None
    number = float(match.group("number").replace(",", ""))
    unit_text = match.group("unit") or ""
    unit, scale = _UNIT_CANONICAL.get(unit_text.casefold(), (unit_text, 1.0))
    return {
        "name": match.group("name").casefold(),
        "comparator": _COMPARATOR_SYMBOLS[match.group("comparator").casefold()],
        "threshold": number * scale,
        "unit": unit,
    }


def _time_window(text: str) -> str | None:
    """First time window as written ("within 6 months"), if any."""
    matches = [match for match in (_TIME_WINDOW.search(text), _TIME_AGO.search(text)) if match]
    if not matches:
        return None
    return min(matches, key=lambda match: match.start()).group(0)


def _negated(text: str, anchors: list[tuple[int, int]]) -> bool:
    """NegEx-style scope check: is any anchor inside a negation scope?"""
    if not anchors:
        return False
    for trigger in _NEG_TRIGGERS.finditer(text):
        if _QUANTITY_BOUND.match(text, trigger.end()):
            continue
        scope_end = len(text)
        termination = _TERMINATIONS.search(text, trigger.end())
        if termination:
            scope_end = termination.start()
        clause = _CLAUSE_END.search(text, trigger.end())
        if clause:
            scope_end = min(scope_end, clause.start())
        for anchor_start, _ in anchors:
            if trigger.end() <= anchor_start < scope_end:
                return True
    return False


def extract_slots(text: str) -> dict[str, object]:
    """Extract all slots for one criterion into the Rust ``Slots`` shape."""
    conditions = _find_terms(text, _CONDITION_RE, _CONDITION_LOOKUP)
    drugs = _find_terms(text, _DRUG_RE, _DRUG_LOOKUP)
    lab = _parse_lab(text)
    anchors = [(start, end) for _, start, end in conditions + drugs]
    anchors.extend((match.start(), match.end()) for match in _NEG_ANCHORS.finditer(text))
    if lab is not None:
        name = str(lab["name"])
        name_match = re.search(re.escape(name), text, re.IGNORECASE)
        if name_match:
            anchors.append((name_match.start(), name_match.end()))
    return {
        "conditions": _dedupe(name for name, _, _ in conditions),
        "drugs": _dedupe(name for name, _, _ in drugs),
        "lab": lab,
        "time_window": _time_window(text),
        "negated": _negated(text, anchors),
    }


def _dedupe(names: Iterable[str]) -> list[str]:
    """Deduplicate while keeping first-seen order."""
    seen: list[str] = []
    for name in names:
        if name not in seen:
            seen.append(name)
    return seen
