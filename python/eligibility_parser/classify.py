"""Rule-based classification of one criterion into a criterion kind.

The kinds mirror ``CriterionKind`` in
``crates/eligibility/src/criterion.rs``. Rules are ordered from most to least
specific: the first matching kind wins. Every rule is a small regular
expression over the criterion text; there is no learned model in v1.
"""

from __future__ import annotations

import re

from eligibility_parser.slots import find_biomarkers, find_conditions, has_lab_analyte

AGE = "age"
SEX = "sex"
CONDITION = "condition"
STAGE = "stage"
PRIOR_TREATMENT = "prior_treatment"
MEDICATION = "medication"
LAB_VALUE = "lab_value"
BIOMARKER = "biomarker"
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
    BIOMARKER,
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


#: Cross-reference fragments ("See Disease Characteristics") are not criteria.
_CROSS_REFERENCE = re.compile(r"(?i)^\s*(?:see|refer\s+to|see\s+also)\b")


#: Structural age constructions. A match alone is not enough: the sentence
#: around it must not be about a duration, a relative, consent or a lab value
#: (see :func:`is_age_criterion`).
_AGE = _compile(
    r"\b\d{1,3}\s*(?:to|through|[-–])\s*\d{1,3}\s*(?:years?|yrs?)\b",
    r"\b(?:at least|minimum(?: age)?|older than|over|greater than or equal to|>=|≥)"
    r"\s*\d{1,3}\s*(?:years?|yrs?)\b",
    r"\b(?:age[ds]?|years of age)\s*(?:of|:|>=|≥|=)?\s*\d{1,3}\b",
    r"\b\d{1,3}\s*(?:years?|yrs?)\s*(?:of age|old|or older|or above|or over)\b",
    r"\bbetween\s+\d{1,3}\s+and\s+\d{1,3}\s+(?:years?|yrs?)\b",
    # "Age <18 years or >80 years", ">/= 18 years"
    r"[<>]/?=?\s*\d{1,3}(?:\.\d+)?\s*(?:years?|yrs?)\b",
    r"\b\d{1,3}(?:\.\d+)?\s*(?:days?|months?)\s+old\b",
    # "Patients under 18 years", "Below 18 years", "18 years and above"
    r"\b(?:under|over|above|below)\s+\d{1,3}\s*(?:years?|yrs?)\b",
    r"\b\d{1,3}\s*(?:years?|yrs?)\s+and\s+(?:above|older|over)\b",
    r"\baged?\s+(?:over|under|above|below|greater|less)\s+\d{1,3}\b",
    r"\bage\s+(?:over|under|above|below)\s+\d{1,3}\b",
    r"\bage\s+ranged?\s*\d{1,3}\s*[-–to]+\s*\d{1,3}\b",
    r"\bany\s+age\b",
    r"^\s*adults?\s*(?:patients?)?\s*[.;]?$",
)
#: A sentence that contains one of these is not about the participant's age.
_AGE_SENTENCE_BAN = re.compile(
    r"(?i)(?:free\s+of|of\s+treatment|of\s+therapy|prior\s+to|since|remission|recurrence"
    r"|interval\s+of|relativ\w*|family\s+history|guardian|legal\s+representative|\bconsent\b"
    r"|postmenopausal|post-menopausal|childbearing|amenorrheic|duration|previously|survival"
    r"|follow[- ]?up|dosing|no\s+evidence|disease[- ]free|\bmenses\b|lansky|karnofsky|\becog\b"
    r"|ml/min|mg/dl|g/dl|mmol/l|iu/l|\bkg\b)")
def _sentence_at(text: str, start: int, end: int) -> str:
    """The sentence (or ``;``-delimited clause) around a span."""
    left = max(text.rfind(".", 0, start), text.rfind(";", 0, start))
    rights = [
        position
        for position in (text.find(".", end), text.find(";", end))
        if position != -1
    ]
    right = min(rights) if rights else len(text)
    return text[left + 1 : right]
def is_age_criterion(text: str) -> bool:
    """Whether ``text`` carries an explicit, patient-age construction.
    A bare number plus ``years`` inside a non-age sentence (a duration, a
    family-history clause, a consent statement, a lab qualifier) does not
    count.
    """
    cleaned = text.replace("\\", "")
    for pattern in _AGE:
        for match in pattern.finditer(cleaned):
            if not _AGE_SENTENCE_BAN.search(_sentence_at(cleaned, match.start(), match.end())):
                return True
    return False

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
    r"^\s*(?:male|female)\s*[.;]?$",
    r"\bboth\s+sexes\b",
    r"\bmale\s+and\s+female\b",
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
    r"\b(?:organ|marrow)\s+function\b",
    r"\bnormal\s+(?:organ|hematologic|haematologic)\b",
    r"\b(?:upper|lower)\s+limit\s+of\s+normal\b",
    r"\buln\b",
    r"\btimes\s+(?:the\s+)?upper\s+limit\b",
    r"\b(?:ejection\s+fraction|viral\s+load|sperm\s+count|mutation\s+status)\b",
    r"\b(?:egfr|gfr|inr|hbsag|hiv\s+(?:rna|ab|antibody)|hcv\s+rna)\b",
    r"\b(?:sgot|sgpt|amylase|lipase|calcitonin|thrombocytopenia)\b",
    r"\b(?:blood\s+pressure|heart\s+rate)\s*[<>≤≥=]",
)

_STAGE = _compile(
    r"\bstage\s+(?:[0-9]{1,2}|[IVX]{1,4}[ABC]?)\b",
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
    r"\b(?:physical\s+activity|aerobic\s+activity|exercise)\b",
    r"\b(?:fruits?|vegetables?|caffeinated|caffeine|tea|coffee)\b",
    r"\btherapeutic\s+diet\b",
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
    r"\bparticipat(?:ed|ing|ion)\s+in\b",
    # "No prior lapatinib", "prior trigger point injections", "previously exposed"
    r"\b(?:prior|previous(?:ly)?)\s+(?!to\b|history\b|diagnosis\b|and\b|or\b|the\b)\w",
    r"\b(?:lines?|courses?|cycles?)\s+of\s+(?:\w+\s+){0,2}therapy\b",
    r"\b(?:neoadjuvant|adjuvant)\b",
    r"\b(?:received|receiving|had)\s+(?:\w+\s+){0,3}(?:ESA|paclitaxel|taxanes?|platinat\w+"
    r"|chemotherapy|radiotherapy|irradiation|immunotherapy|vaccin\w+|biologic\w*)\b",
    r"\b(?:irradiation|brain radiation|whole brain)\b",
    r"\b(?:vaccination|vaccine)\b",
    r"\b(?:have|has|had)\s+undergone\b",
    r"\b(?:enrolled|engagement|engaged|participating)\b[^.]*\b(?:trial|study)\b",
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
    # Drug classes and named adjuncts
    r"\b(?:cyp|p-gp|bcrp|ugt)\s*\d?\w*\b",
    r"\b(?:inhibitors?|inducers?|antagonists?|agonists?)\b",
    r"\b(?:herbal|dietary)\s+supplements?\b",
    r"\bsupplements?\b",
    r"\b(?:h2\s+blockers?|proton\s+pump\s+inhibitors?|antacids?)\b",
    r"\b(?:bisphosphonates?|epoetin|anticonvulsants?|antihypertensives?"
    r"|antiplatelets?|nsaids?|opioids?|statins?|antidepressants?"
    r"|antipsychotics?|benzodiazepines?|hormone\s+therapy)\b",
    r"\b(?:luteinizing|gonadotropin|gnrh|lhrh)\b",
    r"\bprotease\s+inhibitors?\b",
    r"\bneuromuscular\s+block\w*",
    r"\bpharmacological\s+(?:therapy|treatment)\b",
    r"\bmedicine\s+consumption\b",
)

_PROCEDURE = _compile(
    r"\b(?:surgery|surgical|procedure|biopsy|venipunctures?|venapunctures?|anastomosis"
    r"|graft|dialysis|transplant)\b",
    r"\b(?:MRI|CT scan|imaging|endoscopy|colonoscopy)\b",
    r"\brandomi[sz](?:ed|ation)\b",
    # Devices, implants and interventions
    r"\b(?:implant\w*|pacemakers?|defibrillators?|ICD|catheters?|feeding\s+tubes?"
    r"|ports?|pumps?|stents?|prosthe\w+|prosthesis)\b",
    r"\b(?:PCI|CABG|CAG|coronary\s+angiography|angioplasty|emboli[sz]ation"
    r"|ablation|tamponade|resection|arthroplasty|hemodialysis|plasmapheresis)\b",
    r"\b(?:replacement|amputation|laparotomy|laparoscopy|thoracotomy|craniotomy"
    r"|hysterectomy|ovariectomy|splenectomy|anesthesia|anaesthesia)\b",
    r"\b(?:blood\s+transfusion|transfusion|IV\s+alimentation|invasive\s+ventilation"
    r"|mechanical\s+ventilation)\b",
    r"\b(?:IVF|ICSI|embryo\s+transfer|pre-implantation|intracytoplasmatic)\b",
    r"\b(?:monitoring|echocardiograph\w+|MUGA|ultrasound|CT-scan|PET-CT)\b",
)

_CONSENT = _compile(
    r"\binformed consent\b",
    r"\bICF\b",
    r"\bconsent\b",
    r"\bwilling(?:ness)?\s+to\b",
    r"\bable\s+to\s+(?:communicate|comply|understand|provide|read|write|speak)\b",
    r"\bcomply\s+with\b",
    r"\babide\s+by\b",
    r"\b(?:protocol|follow[- ]?up|study visits?)\b",
    r"\bable\s+and\s+willing\b",
    # Language, literacy and communication
    r"\b(?:english|french|dutch|spanish|chinese|cantonese|mandarin|korean|german"
    r"|italian|portuguese|japanese|language)\b",
    r"\b(?:read|write|speak|converse|communicate|comprehend|understand)\w*\b",
    r"\b(?:illiterate|literacy)\b",
    # Logistics: phone, transport, insurance, residency, follow-up
    r"\b(?:telephone|phone)\b",
    r"\b(?:insur\w+|HIPAA)\b",
    r"\b(?:transport\w*|travel\w*|commut\w*|move\s+away|relocat\w*|resident|residency)\b",
    r"\b(?:questionnaires?|interview|training\s+program)\b",
    r"\b(?:refus\w+|declin\w+|objection|opposed|non-participat\w+)\b",
    r"\b(?:caregiver|guardian|legal\s+representative)\b",
    r"\bcompliance\b",
    r"\bagree(?:s|d)?\s+to\b",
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
    # Markdown escapes the corpus carries around comparators ("\\<= 18 years").
    cleaned = text.replace("\\", "")
    if _CROSS_REFERENCE.match(cleaned):
        return OTHER
    if is_age_criterion(cleaned):
        return AGE
    for kind, patterns in _RULES:
        if kind == BIOMARKER and find_biomarkers(cleaned):
            return BIOMARKER
        for pattern in patterns:
            if pattern.search(cleaned):
                return kind
    if has_lab_analyte(cleaned):
        return LAB_VALUE
    if find_conditions(cleaned):
        return CONDITION
    return OTHER


_RULES: tuple[tuple[str, tuple[re.Pattern[str], ...]], ...] = (
    (PREGNANCY, _PREGNANCY),
    (SEX, _SEX),
    (PERFORMANCE_STATUS, _PERFORMANCE_STATUS),
    # A gene/variant phrase is a biomarker criterion; the empty pattern tuple
    # marks the place where `find_biomarkers` is consulted.
    (BIOMARKER, ()),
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
