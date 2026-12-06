"""Concept recognition backed by the MeSH/ICD-10 and RxNorm dictionaries.

The parser's built-in lexicon is small; this module adds the concept
dictionaries built by ``python/nlp/ontology.py`` (``data/ontologies``):

- ``mesh_terms.tsv.zst``: MeSH descriptors (preferred name and entry terms)
  plus the static ICD-10 chapter/block names;
- ``rxnorm_terms.tsv.zst``: RxNorm ingredient names for the drug vocabulary.

Each artifact is a zstd TSV with ``source <TAB> concept_id <TAB> canonical
<tab> term`` rows. Matching is phrase based: the text is tokenized, every
token n-gram up to the longest dictionary term is looked up, and the longest
non-overlapping matches win. A match is reported as a :class:`Mention` with
the surface form as written (lowercased), the canonical concept name and the
character span.

The dictionaries contain many generic English words as entry terms
("patients", "history", "treatment"), so single-token matches are filtered
through :data:`GENERIC_TERMS` and a few category lists. Without the
dictionaries the module degrades to no mentions; the parser keeps working
with its built-in lexicon.
"""

from __future__ import annotations

import os
import re
from collections.abc import Callable
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

import zstandard

#: Repository root (``python/eligibility_parser/concepts.py`` is two below it).
REPO_ROOT = Path(__file__).resolve().parents[2]

#: Default directory of the ontology artifacts.
DEFAULT_ONTOLOGY_DIR = REPO_ROOT / "data" / "ontologies"

#: Environment override for the ontology directory (tests, alternate installs).
ONTOLOGY_DIR_ENV = "ELIGIBILITY_ONTOLOGY_DIR"

MESH_FILE = "mesh_terms.tsv.zst"
RXNORM_FILE = "rxnorm_terms.tsv.zst"

#: Longest n-gram tried, in tokens. Bounds the lookup cost per text.
MAX_TERM_TOKENS = 12

#: Shortest accepted dictionary term, in characters.
MIN_TERM_CHARS = 3

#: Alphanumeric token; matched case-insensitively on the original text so the
#: offsets stay valid even for characters whose lowercase form changes length.
_TOKEN = re.compile(r"[a-z0-9]+", re.IGNORECASE)

#: Single-token entry terms that are ordinary English, not concepts.
GENERIC_TERMS = frozenset(
    """
    who will aged adult adults patients patient history treatment therapy therapies screening
    diagnosis drug drugs female male women men blood affect care health time risk form self
    family students investigators investigator collection procedure procedures device
    classification language ability compliance consumption medicine laboratory injection
    absorption survival shoulder knee hip eye liver kidney skin plasma sperm gestation persons
    person children child life death age years year day days week weeks month months study
    studies research methods method group groups test tests testing level levels count counts
    value values normal abnormal positive negative high low signs sign symptom symptoms disorder
    disorders disease diseases condition conditions human humans animal animals cell cells
    tissue tissues subject subjects participant participants enrolled enrollment sex infection
    genotype rna herbal pregnant
    """.split()
)

#: Multi-word entry terms that name a category, not a condition.
GENERIC_PHRASES = frozenset(
    (
        "informed consent",
        "informed consent form",
        "blood pressure",
        "body mass index",
        "body surface area",
        "life expectancy",
        "pregnancy test",
        "clinical trial",
        "health insurance",
        "blood transfusion",
        "platelet count",
        "neutrophil count",
        "white blood cell count",
        "heart rate",
        "respiratory rate",
        "medical history",
        "family history",
        "physical examination",
    )
)

#: Entry terms that belong to another extractor (procedure, lab, drug, logistics).
CATEGORY_TERMS = frozenset(
    (
        "surgery",
        "surgical procedure",
        "procedures",
        "operation",
        "chemotherapy",
        "radiotherapy",
        "radiation therapy",
        "transplant",
        "transplantation",
        "dialysis",
        "transfusion",
        "hysterectomy",
        "catheter",
        "injection",
        "implantation",
        "prosthesis",
        "prosthetic device",
        "pet-ct",
        "pet ct",
        "mri",
        "ct scan",
        "imaging",
        "biopsy",
        "endoscopy",
        "laparoscopy",
        "creatinine",
        "bilirubin",
        "hemoglobin",
        "glucose",
        "platelets",
        "neutrophil",
        "lymphocytes",
        "sodium",
        "potassium",
        "calcium",
        "albumin",
        "proteinuria",
        "inr",
        "aptt",
        "ecg",
        "ekg",
        "ultrasound",
        "echocardiogram",
        "caregiver",
        "prescription",
        "insurance",
        "antacid",
        "antibiotics",
        "antiviral",
        "antifungal",
        "immunosuppressants",
        "corticosteroids",
        "glucocorticoids",
        "anticoagulants",
        "platelet",
        "investigational drug",
        "smokers",
        "smoking",
        "alcohol abuse",
        "organ transplant",
        "contraception",
        "breastfeeding",
        "breast feeding",
        "lactation",
        "lactating",
        "childbearing",
        "performance status",
        "karnofsky performance status",
        "dietary supplements",
        "vaccination",
        "stem cell transplantation",
        "cyp3a4 inhibitors",
        "cyp3a4 inducers",
        "boston",
        "connecticut",
    )
)

#: Body parts and people words: never a condition on their own.
NON_CONDITION_TERMS = frozenset(
    (
        "heart",
        "brain",
        "liver",
        "kidney",
        "skin",
        "eye",
        "knee",
        "hip",
        "shoulder",
        "neck",
        "joint",
        "bladder",
        "lung",
        "tooth",
        "urine",
        "breast",
        "head",
        "serum",
        "females",
        "males",
        "pregnant women",
        "physician",
        "nurse",
        "nurses",
    )
)

#: Head tokens that mark a measurement or a procedure rather than a condition.
_NON_CONDITION_HEADS = frozenset(
    """
    test tests testing level levels count counts value values index score scale area volume
    rate ratio clearance function study trial therapy treatment surgery procedure device
    implantation replacement transplantation transfusion dialysis catheter consent insurance
    examination scan imaging radiograph questionnaire survey inventory checklist criteria
    anesthesia anaesthesia transplantation supplements supplement inhibitors inducers agonists
    antagonists blockers
    """.split()
)


@dataclass(frozen=True)
class Mention:
    """One dictionary match in the text.

    Attributes:
        surface: The matched text as written, lowercased.
        canonical: Preferred concept name from the dictionary.
        concept_id: Dictionary identifier (``MESH:D000001``, ``RXNORM:1234``).
        source: ``mesh``, ``icd10`` or ``rxnorm``.
        start: Character offset of the first character.
        end: Character offset just past the last character.
    """

    surface: str
    canonical: str
    concept_id: str
    source: str
    start: int
    end: int


def normalise_phrase(value: str) -> str:
    """Lowercase and reduce a phrase to space-joined alphanumeric tokens."""
    return " ".join(_TOKEN.findall(value.lower()))


def _ontology_dir() -> Path:
    return Path(os.environ.get(ONTOLOGY_DIR_ENV) or DEFAULT_ONTOLOGY_DIR)


def _load_terms(path: Path) -> dict[str, tuple[tuple[str, str, str], ...]]:
    """Load one TSV artifact as normalized term -> ((source, id, canonical), ...)."""
    if not path.is_file():
        return {}
    data = zstandard.ZstdDecompressor().decompress(path.read_bytes()).decode("utf-8")
    table: dict[str, list[tuple[str, str, str]]] = {}
    for line in data.splitlines():
        if not line or line.startswith("#"):
            continue
        source, concept_id, canonical, term = line.split("\t")
        key = normalise_phrase(term)
        if not key:
            continue
        entries = table.setdefault(key, [])
        entry = (source, concept_id, canonical)
        if entry not in entries:
            entries.append(entry)
    return {key: tuple(entries) for key, entries in table.items()}


_Terms = dict[str, tuple[tuple[str, str, str], ...]]


@lru_cache(maxsize=4)
def _table(path: str) -> tuple[_Terms, int]:
    """Load one artifact once: (term table, longest term in tokens)."""
    table = _load_terms(Path(path))
    longest = min(MAX_TERM_TOKENS, max((len(key.split()) for key in table), default=1))
    return table, longest


def _mesh_table() -> tuple[_Terms, int]:
    return _table(str(_ontology_dir() / MESH_FILE))


def _rxnorm_table() -> tuple[_Terms, int]:
    return _table(str(_ontology_dir() / RXNORM_FILE))


def _raw_matches(
    text: str,
    table: _Terms,
    max_tokens: int,
    keep: Callable[[str], bool],
) -> list[tuple[int, int, int, int]]:
    """Longest non-overlapping dictionary matches as (start, end, token_start, token_end).

    ``keep`` filters a normalized phrase before it can claim tokens, so a
    filtered long phrase falls back to its shorter valid sub-phrases.
    """
    if not table:
        return []
    tokens = [
        (match.group(0).lower(), match.start(), match.end()) for match in _TOKEN.finditer(text)
    ]
    candidates: list[tuple[int, int]] = []
    for index in range(len(tokens)):
        for length in range(1, min(max_tokens, len(tokens) - index) + 1):
            key = " ".join(token[0] for token in tokens[index : index + length])
            if key in table and keep(key):
                candidates.append((index, index + length))
    candidates.sort(key=lambda item: (-(item[1] - item[0]), item[0]))
    chosen: list[tuple[int, int]] = []
    used = [False] * len(tokens)
    for start, end in candidates:
        if any(used[start:end]):
            continue
        for index in range(start, end):
            used[index] = True
        chosen.append((start, end))
    chosen.sort()
    return [
        (tokens[start][1], tokens[end - 1][2], start, end) for start, end in chosen
    ]


def _mention(text: str, entries: tuple[tuple[str, str, str], ...], start: int, end: int) -> Mention:
    surface = text[start:end].lower()
    source, concept_id, canonical = entries[0]
    return Mention(surface, canonical, concept_id, source, start, end)


def _is_noise(key: str) -> bool:
    """Whether a dictionary phrase is a generic word rather than a concept."""
    if key in GENERIC_PHRASES or key in CATEGORY_TERMS or key in NON_CONDITION_TERMS:
        return True
    if key in _NON_CONDITION_HEADS:
        return True
    if " " not in key:
        return key in GENERIC_TERMS
    return False


def mesh_mentions(text: str) -> list[Mention]:
    """MeSH/ICD-10 concept mentions in ``text``, longest match first."""
    table, max_tokens = _mesh_table()
    return [
        _mention(text, table[normalise_phrase(text[start:end])], start, end)
        for start, end, _token_start, _token_end in _raw_matches(
            text, table, max_tokens, lambda key: not _is_noise(key)
        )
    ]


#: RxNorm entries attached to non-drug intervention names: RxNav's
#: approximate match resolves "radiation" or "information" to some concept,
#: and the ontology file records that surface form. They name a procedure, a
#: measurement, a body part or food, never a drug.
RX_TERM_NOISE = frozenset(
    (
        "radiation",
        "radiation therapy",
        "intervention",
        "information",
        "glucose",
        "cholesterol",
        "tube",
        "catheter",
        "ultrasound",
        "program",
        "vaccines",
        "rna",
        "angiography",
        "valve",
        "sugar",
        "food",
        "diet",
        "lead",
        "caffeine",
        "oxygen",
        "air",
        "transplantation",
        "injections",
        "blood transfusion",
        "immunotherapy",
        "platinum",
        "pci",
        "cabg",
    )
)


def _is_drug(key: str) -> bool:
    if key in RX_TERM_NOISE:
        return False
    return len(key) >= MIN_TERM_CHARS and (" " in key or key not in GENERIC_TERMS)


def rxnorm_mentions(text: str) -> list[Mention]:
    """RxNorm drug mentions in ``text``, longest match first."""
    table, max_tokens = _rxnorm_table()
    return [
        _mention(text, table[normalise_phrase(text[start:end])], start, end)
        for start, end, _token_start, _token_end in _raw_matches(text, table, max_tokens, _is_drug)
    ]


def condition_mentions(text: str) -> list[Mention]:
    """Condition-like MeSH mentions, excluding drug and lab spans."""
    blocked = [(item.start, item.end) for item in rxnorm_mentions(text)]
    return [
        mention
        for mention in mesh_mentions(text)
        if not any(mention.start < end and start < mention.end for start, end in blocked)
    ]
