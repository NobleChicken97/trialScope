"""Structured slot extraction from one eligibility criterion.

Extracts the slots of the Rust rule model (``crates/eligibility/src/criterion.rs``,
``Slots``): conditions, drugs, lab checks (name, comparator, threshold, unit), a
time window and NegEx-style negation.

Concept recognition combines a built-in list of common condition and drug
names and lab analytes with the MeSH/ICD-10 and RxNorm dictionaries of
``eligibility_parser.concepts`` when ``data/ontologies`` is present. Every
criterion also gets NegEx-style negation, which a preceding negated list
heading can extend across lines.

Units are normalized to a canonical set (``mg/dL``, ``g/dL``, ``mmol/L``,
``IU/L``, ``cells/uL``); count units written as thousands (``K/uL``,
``10^3/uL``, ``10^9/L``) are converted to ``cells/uL`` with the threshold
scaled, and any other unit is kept as written.
"""

from __future__ import annotations

import re
from collections.abc import Iterable

from eligibility_parser.concepts import (
    Mention,
    condition_mentions,
    mesh_mentions,
    normalise_phrase,
    rxnorm_mentions,
)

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
    "immunosuppressants",
    "immunosuppressive agents",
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
    "sgot",
    "sgpt",
    "fasting plasma glucose",
    "plasma glucose",
    "plasma total cholesterol",
    "plasma triglycerides",
    "ldl cholesterol",
    "fasting blood sugar",
    "hb",
    "ggt",
    "amylase",
    "lipase",
    "calcitonin",
    "hbsag",
    "hcv rna",
    "hcv-ab",
    "hiv-ab",
    "hiv rna",
    "ejection fraction",
    "viral load",
    "sperm count",
    "thrombocytopenia",
    "blood pressure",
    "fsh",
    "testosterone",
    "estradiol",
    "progesterone",
    "prolactin",
    "acth",
    "free t4",
    "tsh",
    "parathyroid hormone",
    "pth",
    "vitamin b12",
    "folate",
    "transferrin",
    "iron",
    "ana",
    "igg",
    "iga",
    "igm",
    "ige",
    "crp",
    "esr",
    "lactate dehydrogenase",
    "fibrinogen",
    "d-dimer",
    "factor viii",
    "factor ix",
    "von willebrand factor",
    "protein c",
    "protein s",
    "antithrombin",
    "hematocrit",
    "hct",
    "mcv",
    "mch",
    "rdw",
    "reticulocyte",
    "cd4",
    "cd8",
    "bun",
    "blood urea nitrogen",
    "urea",
    "chloride",
    "bicarbonate",
    "magnesium",
    "phosphorus",
    "ammonia",
    "troponin",
    "bnp",
    "procalcitonin",
    "total protein",
    "globulin",
    "osmolality",
    "urine protein",
    "microalbumin",
    "protein creatinine ratio",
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
    ("higher than", ">"),
    ("lower than", "<"),
    ("equal or greater than", ">="),
    ("equal or less than", "<="),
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
    ("times the upper limit of normal", "x ULN", 1.0),
    ("times upper limit of normal", "x ULN", 1.0),
    ("x upper limit of normal", "x ULN", 1.0),
    ("upper limit of normal", "ULN", 1.0),
    ("times uln", "x ULN", 1.0),
    ("\u00d7 uln", "x ULN", 1.0),
    ("\u00d7uln", "x ULN", 1.0),
    ("million/ml", "million/mL", 1.0),
    ("g/l", "g/L", 1.0),
    ("iu/ml", "IU/mL", 1.0),
    ("miu/ml", "mIU/mL", 1.0),
    ("u/ml", "U/mL", 1.0),
    ("copies/ml", "copies/mL", 1.0),
    ("ng/dl", "ng/dL", 1.0),
    ("pg/ml", "pg/mL", 1.0),
    ("nmol/l", "nmol/L", 1.0),
    ("\u00b5mol/l", "\u00b5mol/L", 1.0),
    ("umol/l", "\u00b5mol/L", 1.0),
    ("mg/l", "mg/L", 1.0),
    ("mm/hr", "mm/hr", 1.0),
    ("ml/min/1.73m2", "mL/min/1.73m2", 1.0),
    ("ml/min/1.73m\u00b2", "mL/min/1.73m\u00b2", 1.0),
    ("/mm\u00b3", "cells/uL", 1.0),
    ("/mm3", "cells/uL", 1.0),
    ("mm\u00b3", "cells/uL", 1.0),
    ("mm3", "cells/uL", 1.0),
    ("x upper normal limit", "x UNL", 1.0),
    ("upper normal limit", "UNL", 1.0),
    ("unl", "UNL", 1.0),
    ("\u00d710^9/l", "10^9/L", 1.0),
    ("\u00d7 10^9/l", "10^9/L", 1.0),
    ("\u00d710^3/\u00b5l", "10^3/\u00b5L", 1.0),
    ("\u00d7 10^3/\u00b5l", "10^3/\u00b5L", 1.0),
    ("\u00d710^3/ul", "10^3/uL", 1.0),
    ("\u00d7 10^3/ul", "10^3/uL", 1.0),
    ("\u00d7 uln", "x ULN", 1.0),
    ("\u00d7uln", "x ULN", 1.0),
    ("\u00d7 the upper limit of normal", "x ULN", 1.0),
    ("\u00d7 upper limit of normal", "x ULN", 1.0),
)

#: Count phrases accepted in a time window ("within 6 months").
_TIME_COUNTS = r"\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|twenty-four"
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
    rf"|(?:past|last|previous|prior|recent)\s+"
    rf")(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})\b"
    rf"|(?:past|last|previous)\s+(?:year|month|week|day)\b"
)
#: "5 years ago", "3 months prior", ...
_TIME_AGO = re.compile(rf"(?i)\b(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})\s+(?:ago|prior|before)\b")
#: "at least 6 months before enrollment", "more than 28 days since prior", "> 30 days".
_TIME_SINCE = re.compile(
    rf"(?i)\b(?:more\s+than|at\s+least|no\s+more\s+than|no\s+less\s+than|greater\s+than"
    rf"|less\s+than|>=\s*|>\s*|<=\s*|<\s*)\s*(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})"
    rf"(?=\s+(?:since|before|prior|of|from|after|previously)\b)"
)
#: A comparator plus days/weeks/months is a window even without a trailing word.
#: Years are excluded so an age bound ("Age >= 18 years") is never a window.
_TIME_COMPARATOR = re.compile(
    rf"(?i)(?:\b(?:more\s+than|at\s+least|no\s+more\s+than)|>=\s*|>\s*|<=\s*|<\s*)"
    rf"(?:{_TIME_COUNTS})\s+(?:hours?|days?|weeks?|months?)\b"
)
#: "six weeks postoperatively", ...
_TIME_AFTER = re.compile(
    rf"(?i)\b(?:{_TIME_COUNTS})\s+(?:{_TIME_UNITS})\s+(?:postoperatively|post-operatively"
    rf"|after|following)\b"
)

#: NegEx-style negation triggers, longest first.
_NEG_TRIGGERS = re.compile(
    r"(?i)\b(?:"
    r"no\s+history\s+of|history\s+of\s+no|no\s+evidence\s+of|free\s+of|negative\s+for"
    r"|absence\s+of|without|denies|denied|never|not|no"
    r"|non[-\s]?(?=(?:pregnan\w*|smok\w*|breast[-\s]?feed\w*|lactat\w*))"
    r")\b"
)

#: Terms that end a negation scope.
_TERMINATIONS = re.compile(r"(?i)\b(?:unless|except|but|however|other\s+than|apart\s+from)\b")

#: Clause boundary: a negation never crosses a sentence or list separator.
_CLAUSE_END = re.compile(r"[.;:]")

#: Extra anchors for negation besides conditions, drugs and the lab analyte:
#: medical content words that the dictionaries do not always know
#: ("No feeding tubes", "No requirement for IV alimentation").
_NEG_ANCHORS = re.compile(
    r"(?i)\b(?:pregnan(?:t|cy)|breastfeed\w*|lactating|smok\w*|tobacco|alcohol\w*"
    r"|males?|females?|contraception"
    r"|illness\w*|abnormalit\w+|injur\w+|lesions?|tumou?rs?|cancer\w*|malignan\w+|neoplas\w+"
    r"|feeding|tubes?|alimentation|catheters?|infusions?|transfusions?|dialysis"
    r"|surgery|surgical|irradiation|radiation|chemotherapy|radiotherapy|immunotherapy"
    r"|therapy|treatments?|supplements?|medications?|medicines?|drugs?|vaccin\w+"
    r"|antibiotics?|antivirals?|antifungals?|immunosuppress\w+|corticosteroids?"
    r"|glucocorticoids?|anticoagulants?|steroids?|opioids?|insulin|implant\w*|devices?"
    r"|pacemakers?|defibrillators?|monitors?|an?esthe\w+|biops(?:y|ies)|imaging"
    r"|scans?|mri|ultrasound|echocardiogram|ecg|ekg)\b"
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

#: Extension tokens that make a longer concept match no more specific than
#: the lexicon match it contains ("seizure disorder" over "seizure"): the
#: longer name is kept only when it adds a real modifier ("pancreatic cancer").
_GENERIC_EXTENSIONS = frozenset(
    """
    acute active chronic current known history other primary secondary severe mild moderate
    disorder disorders disease diseases syndrome syndromes infection infections condition
    conditions symptoms sign signs unspecific unspecified
    """.split()
)

#: Words after a condition that mark it as part of a test name, not a finding.
_TEST_WORDS = frozenset({"test", "tests", "testing", "screen", "screening", "assay", "serology"})

_CONDITION_RE = re.compile(r"(?i)(?<![\w-])(?:" + _alternation(CONDITION_TERMS) + r")(?![\w-])")
_DRUG_RE = re.compile(r"(?i)(?<![\w-])(?:" + _alternation(DRUG_TERMS) + r")(?![\w-])")
#: Gene symbols that appear in oncology eligibility criteria. A symbol is
#: only a biomarker when a variant or status word sits next to it, so the
#: kidney-function analyte ``eGFR`` and the verb ``met`` do not match.
BIOMARKER_GENES = (
    "ACTA2",
    "ALK",
    "APC",
    "ATM",
    "AURKA",
    "BRAF",
    "BRCA1",
    "BRCA2",
    "CALR",
    "CDH1",
    "CHEK2",
    "EGFR",
    "ERBB2",
    "EZR",
    "FGFR1",
    "FGFR2",
    "FGFR3",
    "FGFR4",
    "FLT3",
    "HER2",
    "HRAS",
    "IDH1",
    "IDH2",
    "JAK2",
    "KCNH2",
    "KCNQ1",
    "KIT",
    "KRAS",
    "LMNA",
    "MET",
    "MLH1",
    "MPL",
    "MSH2",
    "MSH6",
    "MUTYH",
    "NF1",
    "NPM1",
    "NRAS",
    "NTRK1",
    "NTRK2",
    "NTRK3",
    "PALB2",
    "PCSK9",
    "PDGFRA",
    "PIK3CA",
    "PIK3R1",
    "PMS2",
    "PTEN",
    "RANBP2",
    "RB1",
    "RET",
    "ROS1",
    "RYR1",
    "SCN5A",
    "SND1",
    "STK11",
    "TGFBR1",
    "TGFBR2",
    "TP53",
    "VHL",
    "WT1",
)
#: Variant, copy-number or expression words that make a gene a criterion.
BIOMARKER_VARIANTS = (
    "amplification",
    "amplified",
    "carrier",
    "deletion",
    "duplication",
    "exon",
    "expression",
    "fusion",
    "insertion",
    "methylation",
    "mutation",
    "mutations",
    "mutant",
    "negative",
    "positive",
    "rearrangement",
    "status",
    "variant",
    "wild-type",
    "wild type",
    # Recurrently used variant spellings in pm criteria.
    "1047H",
    "D770N",
    "D842V",
    "E545K",
    "E586K",
    "G12C",
    "G12D",
    "G12V",
    "L576P",
    "Q61H",
    "R132H",
    "S249C",
    "S310Y",
    "T790M",
    "V600E",
    "V654A",
)
_GENE_ALTERNATION = _alternation(BIOMARKER_GENES)
_VARIANT_ALTERNATION = _alternation(BIOMARKER_VARIANTS)
#: `EGFR (T790M)`, `BRAF V600E`, `ERBB2 amplification`, `KIT exon 9`.
_BIOMARKER_GENE_FIRST = re.compile(
    r"(?i)(?<![\w-])(?P<gene>" + _GENE_ALTERNATION + r")(?![\w-])"
    r"[\s(\[]*"
    r"(?P<variant>" + _VARIANT_ALTERNATION + r")(?![\w-])"
)
#: `RANBP2-ALK fusion`, `EZR-ROS1 fusion`.
_BIOMARKER_FUSION = re.compile(
    r"(?i)(?<![\w-])(?P<fusion>[A-Z0-9]+-[A-Z0-9]+)\s+fusion\b"
)
#: `exon 19 deletion`, `exon 9 502_503 duplication`: a variant anchored to exon.
_BIOMARKER_EXON = re.compile(
    r"(?i)\bexon\s+\d{1,2}(?:\s+\d{1,3}(?:_\d{1,3})?)?\s+"
    r"(?:deletion|insertion|duplication|mutation)\b"
)
_ANALYTE_ALTERNATION = _alternation(LAB_ANALYTES)
_ANALYTE_RE = re.compile(r"(?i)(?<![\w-])(?:" + _ANALYTE_ALTERNATION + r")(?![\w-])")

_COMPARATOR_SYMBOLS = dict(_COMPARATOR_ALIASES)
_UNIT_CANONICAL = {alias.casefold(): (unit, scale) for alias, unit, scale in _UNIT_ALIASES}

_LAB_RE = re.compile(
    r"(?i)(?P<name>" + _ANALYTE_ALTERNATION + r")"
    r"(?:\s*(?:,|/|or|and)\s*(?:" + _ANALYTE_ALTERNATION + r")?)*"
    r"\s*(?:(?:levels?|counts?|values?|concentration|of|is|are|was|were"
    r"|should\s+be|must\s+be|:|\([^)]*\)|\))\s*)*"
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


def _dedupe_names(names: Iterable[str]) -> list[str]:
    """Deduplicate case-insensitively, keeping the first spelling and order."""
    seen: dict[str, str] = {}
    for name in names:
        seen.setdefault(name.casefold(), name)
    return list(seen.values())


def _extension_is_generic(surface: str, base: str) -> bool:
    """Whether ``surface`` adds only generic words to ``base``.

    ``seizure disorder`` over ``seizure`` adds a generic head, so the short
    name is kept; ``pancreatic cancer`` over ``cancer`` adds a specific
    modifier, so the long name wins.
    """
    remaining = normalise_phrase(base).split()
    extra: list[str] = []
    for token in normalise_phrase(surface).split():
        if token in remaining:
            remaining.remove(token)
        else:
            extra.append(token)
    return all(token in _GENERIC_EXTENSIONS for token in extra)


def _followed_by_test_word(text: str, end: int) -> bool:
    """Whether the next word after ``end`` makes the match part of a test name."""
    word = re.match(r"[A-Za-z]+", text[end:].lstrip(" -"))
    return bool(word and word.group(0).casefold() in _TEST_WORDS)


def _merge_mentions(
    text: str,
    lexicon: list[tuple[str, int, int]],
    mentions: Iterable[Mention],
) -> list[str]:
    """Merge lexicon and dictionary matches, longest specific match winning."""
    merged: list[tuple[int, str]] = [(start, name) for name, start, _ in lexicon]
    spans = [(start, end) for _, start, end in lexicon]
    for mention in mentions:
        if any(start <= mention.start and mention.end <= end for start, end in spans):
            # A longer lexicon term already covers this concept.
            continue
        contained = [
            (start, end) for start, end in spans if mention.start <= start and end <= mention.end
        ]
        if contained and all(
            _extension_is_generic(mention.surface, text[start:end]) for start, end in contained
        ):
            continue
        covered = {start for start, _ in contained}
        merged = [(position, name) for position, name in merged if position not in covered]
        merged.append((mention.start, mention.surface))
    merged.sort()
    return _dedupe_names(name for _, name in merged)


def find_conditions(text: str) -> list[str]:
    """Condition names mentioned in ``text``, in order, deduplicated.

    The built-in lexicon is merged with the MeSH/ICD-10 dictionary matches:
    a longer concept replaces a contained lexicon term only when it adds a
    specific modifier, and a match followed by a test word ("pregnancy
    test") is not a condition finding.
    """
    lexicon = _find_terms(text, _CONDITION_RE, _CONDITION_LOOKUP)
    mentions = (
        mention
        for mention in condition_mentions(text)
        if not _followed_by_test_word(text, mention.end)
    )
    merged = _merge_mentions(text, lexicon, mentions)
    return _dedupe_names(_strip_condition_qualifiers(name) for name in merged)


def find_drugs(text: str) -> list[str]:
    """Drug names mentioned in ``text``, in order, deduplicated.

    The built-in lexicon is merged with the RxNorm dictionary matches.
    """
    lexicon = _find_terms(text, _DRUG_RE, _DRUG_LOOKUP)
    return _merge_mentions(text, lexicon, rxnorm_mentions(text))


#: Qualifier words that never make a condition slot more specific.
_CONDITION_QUALIFIERS = frozenset(
    ("another", "other", "any", "such", "the", "a", "an", "this", "these", "those")
)


def _strip_condition_qualifiers(name: str) -> str:
    """Drop leading determiners/quantifiers from a condition mention."""
    tokens = name.split()
    while tokens and normalise_phrase(tokens[0]) in _CONDITION_QUALIFIERS:
        tokens.pop(0)
    return " ".join(tokens) if tokens else name


def find_biomarkers(text: str) -> list[str]:
    """Gene, variant and fusion mentions in ``text``, in order, deduplicated.

    A gene symbol only counts next to a variant or status word, so the
    kidney-function analyte ``eGFR`` and the verb ``met`` do not become
    biomarker slots. A bare gene plus a generic word ("EGFR mutation") is
    kept: the matcher compares the gene tokens and treats the generic word as
    a modifier.
    """
    found: list[tuple[int, str]] = [
        (match.start(), match.group(0).strip())
        for match in _BIOMARKER_GENE_FIRST.finditer(text)
    ]
    found += [
        (match.start(), match.group(0).strip())
        for match in _BIOMARKER_FUSION.finditer(text)
    ]
    found += [
        (match.start(), match.group(0).strip()) for match in _BIOMARKER_EXON.finditer(text)
    ]
    found.sort()
    return _dedupe_names(name for _, name in found)


def has_lab_analyte(text: str) -> bool:
    """Whether ``text`` mentions a known laboratory analyte."""
    return _ANALYTE_RE.search(text) is not None


def _parse_labs(text: str) -> list[dict[str, object]]:
    """All complete lab checks (name, comparator, number, optional unit), in order.

    ``extract_slots`` exposes the first as ``lab`` and, when asked, the whole
    list as ``labs`` so the Rust matcher can evaluate every check.
    """
    labs: list[dict[str, object]] = []
    # Markdown escapes ("\\< 100 mg/dL") are not part of the measurement.
    for match in _LAB_RE.finditer(text.replace("\\", "")):
        number = float(match.group("number").replace(",", ""))
        unit_text = match.group("unit") or ""
        unit, scale = _UNIT_CANONICAL.get(unit_text.casefold(), (unit_text, 1.0))
        labs.append(
            {
                "name": match.group("name").casefold(),
                "comparator": _COMPARATOR_SYMBOLS[match.group("comparator").casefold()],
                "threshold": number * scale,
                "unit": unit,
            }
        )
    return labs


def _anchor_spans(text: str) -> list[tuple[int, int]]:
    """Spans that a negation scope can apply to (concepts, tests, anchors)."""
    spans = [(start, end) for _, start, end in _find_terms(text, _CONDITION_RE, _CONDITION_LOOKUP)]
    spans += [(start, end) for _, start, end in _find_terms(text, _DRUG_RE, _DRUG_LOOKUP)]
    spans += [(match.start(), match.end()) for match in _ANALYTE_RE.finditer(text)]
    spans += [(match.start(), match.end()) for match in _NEG_ANCHORS.finditer(text)]
    spans += [(item.start, item.end) for item in mesh_mentions(text)]
    spans += [(item.start, item.end) for item in rxnorm_mentions(text)]
    return spans


def is_negation_heading(text: str) -> bool:
    """Whether ``text`` opens a negated list ("No history of:").

    A heading inherits its negation into the list items that follow it. The
    section header itself ("Exclusion Criteria:") does not: in the labeled
    data exclusion-section rows are overwhelmingly *not* negated, so only a
    heading that itself asserts absence opens a scope.
    """
    stripped = text.strip()
    if not stripped.endswith(":"):
        return False
    for trigger in _NEG_TRIGGERS.finditer(stripped):
        if _QUANTITY_BOUND.match(stripped, trigger.end()):
            continue
        return True
    return False


def _time_window(text: str) -> str | None:
    """First time window as written ("within 6 months"), if any."""
    cleaned = text.replace("\\", "")
    matches = [
        match
        for match in (
            _TIME_WINDOW.search(cleaned),
            _TIME_AGO.search(cleaned),
            _TIME_SINCE.search(cleaned),
            _TIME_COMPARATOR.search(cleaned),
            _TIME_AFTER.search(cleaned),
        )
        if match
    ]
    if not matches:
        return None
    return min(matches, key=lambda match: match.start()).group(0).strip()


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


def extract_slots(
    text: str, inherited_negation: bool = False, extra_labs: bool = False
) -> dict[str, object]:
    """Extract all slots for one criterion into the Rust ``Slots`` shape.

    ``inherited_negation`` is set when a preceding list heading asserted
    absence ("No history of:") and the current item is part of that list.

    ``extra_labs`` adds a ``labs`` list with every lab check: ``lab`` keeps the
    first check for readers that predate multi-lab support, and ``labs`` is the
    full list (the first entry is the same check) for the matcher, which
    evaluates all of them. The default is off so the canonical five-key shape
    is unchanged.
    """
    labs = _parse_labs(text)
    biomarkers = find_biomarkers(text)
    slots: dict[str, object] = {
        "conditions": find_conditions(text),
        "drugs": find_drugs(text),
        "lab": labs[0] if labs else None,
        "time_window": _time_window(text),
        "negated": inherited_negation or _negated(text, _anchor_spans(text)),
    }
    if biomarkers:
        # Optional key: the canonical shape keeps five keys when the criterion
        # names no gene or variant.
        slots["biomarkers"] = biomarkers
    if extra_labs and labs:
        slots["labs"] = labs
    return slots
