"""Rule-based classification of one criterion into a criterion kind.

The kinds mirror ``CriterionKind`` in
``crates/eligibility/src/criterion.rs``. Rules are ordered from most to least
specific: the first matching kind wins. Every rule is a small regular
expression over the criterion text; there is no learned model in v1.
"""

from __future__ import annotations

import re

from eligibility_parser.slots import find_conditions, has_lab_analyte

AGE = "age"
SEX = "sex"
CONDITION = "condition"
STAGE = "stage"
PRIOR_TREATMENT = "prior_treatment"
MEDICATION = "medication"
LAB_VALUE = "lab_value"
PERFORMANCE_STATUS = "performance_status"
PREGNANCY = "pregnancy"
COMORBIDITY = "comorbidity"
PROCEDURE = "procedure"
LIFESTYLE = "lifestyle"
CONSENT = "consent"
OTHER = "other"

KINDS = (
    AGE,
    SEX,
    CONDITION,
    STAGE,
    PRIOR_TREATMENT,
    MEDICATION,
    LAB_VALUE,
    PERFORMANCE_STATUS,
    PREGNANCY,
    COMORBIDITY,
    PROCEDURE,
    LIFESTYLE,
    CONSENT,
    OTHER,
)


def _compile(*patterns: str) -> tuple[re.Pattern[str], ...]:
    return tuple(re.compile(pattern, re.IGNORECASE) for pattern in patterns)


_AGE = _compile(
    r"\b\d{1,3}\s*(?:to|through|[-–])\s*\d{1,3}\s*(?:years?|yrs?)\b",
    r"\b(?:at least|minimum(?: age)?|older than|over|greater than or equal to|>=|≥)"
    r"\s*\d{1,3}\s*(?:years?|yrs?)\b(?!\s*(?:since|ago|before|after|prior))",
    r"\b(?:age[ds]?|years of age)\s*(?:of|:|>=|≥|=)?\s*\d{1,3}\b",
    r"\b\d{1,3}\s*(?:years?|yrs?)\s*(?:of age|old|or older|or above|or over)\b",
    r"\bbetween\s+\d{1,3}\s+and\s+\d{1,3}\s+(?:years?|yrs?)\b",
)

_PREGNANCY = _compile(
    r"\bpregnan(?:t|cy)\b",
    r"\bbreast[- ]?feed(?:ing)?\b",
    r"\b(?:lactating|nursing)\b",
    r"\bcontracept(?:ion|ive)\b",
    r"\bchild[- ]?bearing\b",
    r"\bbirth control\b",
)

_SEX = _compile(
    r"\b(?:males?|females?|men|women)\s+only\b",
    r"\bonly\s+(?:males?|females?|men|women)\b",
    r"\bsex\s*[:=]\s*(?:male|female)\b",
    r"\b(?:must|should)\s+be\s+(?:a\s+)?(?:male|female)\b",
    r"\bno\s+(?:males?|females?)\b",
)

_PERFORMANCE_STATUS = _compile(
    r"\bECOG\b",
    r"\bKarnofsky\b",
    r"\bKPS\b",
    r"\bperformance status\b",
    r"\bZubrod\b",
)

_LAB_VALUE = _compile(
    r"\b\d+(?:\.\d+)?\s*(?:mg/dl|g/dl|mmol/l|iu/l|cells?/[uµ]l|/[uµ]l|meq/l"
    r"|ng/ml|pg/ml|[µu]g/ml|x\s*10\^?\d)\b",
)

_STAGE = _compile(
    r"\bstage\s+(?:[0-9]{1,2}|[IVX]{1,4})\b",
    r"\b(?:histological|histologic|tumor|tumour|nuclear)\s+grade\b",
    r"\bTNM\b",
    r"\b(?:metastatic|unresectable|advanced)\s+(?:disease|cancer|tumor|tumour|malignancy)\b",
)

_LIFESTYLE = _compile(
    r"\bsmok(?:ing|er|ers|ed)\b",
    r"\btobacco\b",
    r"\bnicotine\b",
    r"\bvap(?:ing|e)\b",
    r"\balcohol(?:ism)?\b",
    r"\bsubstance (?:abuse|use)\b",
    r"\bdrug abuse\b",
    r"\b(?:illicit|recreational) drugs?\b",
    r"\bmarijuana\b",
    r"\bcannabis\b",
)

_PRIOR_TREATMENT = _compile(
    r"\b(?:prior|previous(?:ly)?|concurrent|currently)\s+(?:treatment|therapy|therapies"
    r"|medication|drug|radiotherapy|chemotherapy|surgery|anticancer|immunotherapy)\b",
    r"\b(?:chemotherapy|radiotherapy|radiation therapy|immunotherapy|targeted therapy"
    r"|stem cell transplant)\b",
    r"\b(?:washout|investigational (?:drug|product|device)|clinical research study"
    r"|another (?:study|trial))\b",
    r"\b(?:has|have|had)\s+(?:received|used)\b",
    r"\b(?:treated|treatment)\s+(?:with|for)\b",
    r"\bparticipat(?:ed|ion)\s+in\b",
)

_MEDICATION = _compile(
    r"\bmedications?\b",
    r"\b(?:taking|use of|used)\b",
    r"\bglucocorticoids?\b",
    r"\bcorticosteroids?\b",
    r"\bimmunosuppress(?:ive|ants?)\b",
    r"\banticoagulants?\b",
    r"\b(?:warfarin|aspirin|heparin|methotrexate|cyclosporin\w*|tacrolimus)\b",
    r"\bstudy drug\b",
)

_PROCEDURE = _compile(
    r"\b(?:surgery|surgical|procedure|biopsy|venipunctures?|venapunctures?|anastomosis"
    r"|graft|dialysis|transplant)\b",
    r"\b(?:MRI|CT scan|imaging|endoscopy|colonoscopy)\b",
    r"\brandomi[sz](?:ed|ation)\b",
)

_CONSENT = _compile(
    r"\binformed consent\b",
    r"\bICF\b",
    r"\bconsent\b",
    r"\bwilling(?:ness)?\s+to\b",
    r"\bable\s+to\s+(?:communicate|comply|understand|provide)\b",
    r"\bcomply\s+with\b",
    r"\babide\s+by\b",
    r"\b(?:protocol|follow[- ]?up|study visits?)\b",
    r"\bable\s+and\s+willing\b",
)

_COMORBIDITY = _compile(
    r"\bcomorbid\w*\b",
    r"\bclinically significant\b",
    r"\buncontrolled\b",
    r"\bactive infection\b",
    r"\b(?:cardiovascular|renal|hepatic|endocrine|metabolic|respiratory|gastrointestinal"
    r"|neurological|psychiatric|hematologic)\s+(?:disease|disorder|impairment|failure"
    r"|abnormalit\w+)\b",
)

_CONDITION = _compile(
    r"\bdiagnos(?:is|ed)\s+(?:of|with)\b",
    r"\bhistory\s+of\b",
    r"\b(?:suffer(?:s|ing)?|afflicted)\b",
    r"\b(?:disease|disorder|syndrome)\b",
)


def classify(text: str) -> str:
    """Return the criterion kind for ``text`` (one of :data:`KINDS`)."""
    if not text or not text.strip():
        return OTHER
    for kind, patterns in _RULES:
        for pattern in patterns:
            if pattern.search(text):
                return kind
    if find_conditions(text):
        return CONDITION
    if has_lab_analyte(text):
        return LAB_VALUE
    return OTHER


_RULES: tuple[tuple[str, tuple[re.Pattern[str], ...]], ...] = (
    (AGE, _AGE),
    (PREGNANCY, _PREGNANCY),
    (SEX, _SEX),
    (PERFORMANCE_STATUS, _PERFORMANCE_STATUS),
    (LAB_VALUE, _LAB_VALUE),
    (STAGE, _STAGE),
    (LIFESTYLE, _LIFESTYLE),
    (PRIOR_TREATMENT, _PRIOR_TREATMENT),
    (MEDICATION, _MEDICATION),
    (PROCEDURE, _PROCEDURE),
    (CONSENT, _CONSENT),
    (COMORBIDITY, _COMORBIDITY),
    (CONDITION, _CONDITION),
)
