"""Ontology ingestion for the concept matcher (F4).

Builds the concept dictionaries consumed by ``crates/engine/src/concepts.rs``:

- ``mesh_terms.tsv.zst``: MeSH descriptor UI, preferred descriptor name and
  every entry term from the NLM descriptor XML, plus a static ICD-10
  chapter/block name table.
- ``rxnorm_terms.tsv.zst``: RxNorm ingredient-ish names resolved through the
  public RxNav REST API for a bounded list of drug names taken from the
  corpus interventions.

Every artifact is a zstd-compressed TSV with the columns::

    source <TAB> concept_id <TAB> canonical <TAB> term

one row per surface form. The source label is ``mesh``, ``icd10`` or
``rxnorm``. Rows are sorted and deduplicated so a rebuild is byte-identical.

The MeSH XML is streamed straight out of the downloaded zip with the stdlib
``xml.etree.ElementTree`` parser: the archive is never extracted, which keeps
the disk cost at the zip size only.
"""

from __future__ import annotations

import argparse
import difflib
import json
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
import zipfile
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import zstandard

#: Repository root (``python/nlp/ontology.py`` lives two levels below it).
REPO_ROOT = Path(__file__).resolve().parents[2]

#: Default output directory of the ontology artifacts.
DEFAULT_ONTOLOGY_DIR = REPO_ROOT / "data" / "ontologies"

#: Default corpus document store used for the RxNorm candidate list.
DEFAULT_CORPUS = REPO_ROOT / "data" / "parsed" / "v1" / "docs.jsonl.zst"

#: RxNav REST base URL.
RXNAV_BASE = "https://rxnav.nlm.nih.gov/REST"

#: Attempts per RxNav request before giving up on a name.
RETRIES = 3

#: Seconds to wait between RxNav requests (the public service asks for
#: polite use; 20 requests per second is its documented ceiling).
THROTTLE_SECONDS = 0.05

#: ICD-10 chapters (WHO ICD-10, 2016 edition). The codes are ranges.
ICD10_CHAPTERS: tuple[tuple[str, str], ...] = (
    ("A00-B99", "Certain infectious and parasitic diseases"),
    ("C00-D48", "Neoplasms"),
    (
        "D50-D89",
        "Diseases of the blood and blood-forming organs and certain disorders "
        "involving the immune mechanism",
    ),
    ("E00-E90", "Endocrine, nutritional and metabolic diseases"),
    ("F00-F99", "Mental and behavioural disorders"),
    ("G00-G99", "Diseases of the nervous system"),
    ("H00-H59", "Diseases of the eye and adnexa"),
    ("H60-H95", "Diseases of the ear and mastoid process"),
    ("I00-I99", "Diseases of the circulatory system"),
    ("J00-J99", "Diseases of the respiratory system"),
    ("K00-K93", "Diseases of the digestive system"),
    ("L00-L99", "Diseases of the skin and subcutaneous tissue"),
    ("M00-M99", "Diseases of the musculoskeletal system and connective tissue"),
    ("N00-N99", "Diseases of the genitourinary system"),
    ("O00-O99", "Pregnancy, childbirth and the puerperium"),
    ("P00-P96", "Certain conditions originating in the perinatal period"),
    ("Q00-Q99", "Congenital malformations, deformations and chromosomal abnormalities"),
    (
        "R00-R99",
        "Symptoms, signs and abnormal clinical and laboratory findings, "
        "not elsewhere classified",
    ),
    ("S00-T98", "Injury, poisoning and certain other consequences of external causes"),
    ("V01-Y98", "External causes of morbidity and mortality"),
    ("Z00-Z99", "Factors influencing health status and contact with health services"),
    ("U00-U99", "Codes for special purposes"),
)

#: ICD-10 blocks kept for the chapters that dominate trial text. This is a
#: curated subset of the WHO block list, not the full 260-block table: the
#: chapter rows above already cover every code range.
ICD10_BLOCKS: tuple[tuple[str, str], ...] = (
    ("C00-C14", "Malignant neoplasms of lip, oral cavity and pharynx"),
    ("C15-C26", "Malignant neoplasms of digestive organs"),
    ("C30-C39", "Malignant neoplasms of respiratory and intrathoracic organs"),
    ("C50", "Malignant neoplasm of breast"),
    ("C60-C63", "Malignant neoplasms of male genital organs"),
    ("C64-C68", "Malignant neoplasms of urinary tract"),
    ("C81-C96", "Malignant neoplasms of lymphoid, haematopoietic and related tissue"),
    ("D10-D36", "Benign neoplasms"),
    ("E10-E14", "Diabetes mellitus"),
    ("E65-E68", "Obesity and other hyperalimentation"),
    ("E70-E88", "Metabolic disorders"),
    ("F00-F09", "Organic, including symptomatic, mental disorders"),
    ("F20-F29", "Schizophrenia, schizotypal and delusional disorders"),
    ("F30-F39", "Mood [affective] disorders"),
    ("F40-F48", "Neurotic, stress-related and somatoform disorders"),
    ("G20-G26", "Extrapyramidal and movement disorders"),
    ("G30-G32", "Other degenerative diseases of the nervous system"),
    ("G40-G47", "Episodic and paroxysmal disorders"),
    ("G50-G59", "Nerve, nerve root and plexus disorders"),
    ("I10-I15", "Hypertensive diseases"),
    ("I20-I25", "Ischaemic heart diseases"),
    ("I26-I28", "Pulmonary heart disease and diseases of pulmonary circulation"),
    ("I30-I52", "Other forms of heart disease"),
    ("I60-I69", "Cerebrovascular diseases"),
    ("I70-I79", "Diseases of arteries, arterioles and capillaries"),
    ("J00-J06", "Acute upper respiratory infections"),
    ("J09-J18", "Influenza and pneumonia"),
    ("J20-J22", "Other acute lower respiratory infections"),
    ("J40-J47", "Chronic lower respiratory diseases"),
    ("J60-J70", "Lung diseases due to external agents"),
    ("K20-K31", "Diseases of oesophagus, stomach and duodenum"),
    ("K35-K38", "Diseases of appendix"),
    ("K50-K52", "Noninfective enteritis and colitis"),
    ("K70-K77", "Diseases of liver"),
    ("L20-L30", "Dermatitis and eczema"),
    ("L40-L45", "Papulosquamous disorders"),
    ("M00-M25", "Arthropathies"),
    ("M30-M36", "Systemic connective tissue disorders"),
    ("M40-M54", "Dorsopathies"),
    ("M80-M85", "Disorders of bone density and structure"),
    ("N00-N08", "Glomerular diseases"),
    ("N10-N16", "Renal tubulo-interstitial diseases"),
    ("N17-N19", "Acute kidney failure and chronic kidney disease"),
    ("N20-N23", "Urolithiasis"),
    ("N30-N39", "Other diseases of urinary system"),
    ("N40-N51", "Diseases of male genital organs"),
    ("N80-N98", "Noninflammatory disorders of female genital tract"),
    ("O10-O16", "Oedema, proteinuria and hypertensive disorders in pregnancy"),
    ("O20-O29", "Other maternal disorders predominantly related to pregnancy"),
    ("O60-O75", "Complications of labour and delivery"),
    ("R50-R69", "General symptoms and signs"),
    (
        "Z80-Z99",
        "Persons with potential health hazards related to family and personal "
        "history and certain conditions influencing health status",
    ),
)

#: TSV header written as a comment line; the loader skips ``#`` lines.
TSV_HEADER = "# source\tconcept_id\tcanonical\tterm"


def _clean(value: str) -> str:
    """Collapses whitespace and removes TSV separators from a field."""
    return " ".join(value.replace("\t", " ").replace("\n", " ").split())


def _rows_to_tsv(rows: list[tuple[str, str, str, str]]) -> bytes:
    """Serializes sorted, deduplicated rows as TSV bytes."""
    unique = sorted({(_clean(a), _clean(b), _clean(c), _clean(d)) for a, b, c, d in rows if d})
    lines = [TSV_HEADER]
    lines.extend("\t".join(row) for row in unique)
    return ("\n".join(lines) + "\n").encode("utf-8")


def write_tsv_zst(rows: list[tuple[str, str, str, str]], out_path: Path) -> int:
    """Writes the rows to ``out_path`` as a zstd TSV; returns the row count."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    payload = _rows_to_tsv(rows)
    compressed = zstandard.ZstdCompressor(level=19).compress(payload)
    out_path.write_bytes(compressed)
    return payload.count(b"\n") - 1


def read_tsv_zst(path: Path) -> Iterator[tuple[str, str, str, str]]:
    """Yields ``(source, concept_id, canonical, term)`` rows of an artifact."""
    data = zstandard.ZstdDecompressor().decompress(path.read_bytes())
    for line in data.decode("utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        source, concept_id, canonical, term = line.split("\t")
        yield source, concept_id, canonical, term


def mesh_rows(zip_path: Path) -> Iterator[tuple[str, str, str, str]]:
    """Streams MeSH descriptor rows out of the descriptor XML zip.

    Only the descriptor UI, its preferred name and the entry terms are kept;
    every other element is discarded and cleared as it is parsed.
    """
    with zipfile.ZipFile(zip_path) as archive:
        names = [name for name in archive.namelist() if name.endswith(".xml")]
        if not names:
            raise SystemExit(f"no XML file inside {zip_path}")
        with archive.open(names[0]) as stream:
            for _event, element in ET.iterparse(stream, events=("end",)):
                if element.tag != "DescriptorRecord":
                    continue
                descriptor_ui = element.findtext("DescriptorUI") or ""
                preferred = element.findtext("DescriptorName/String") or ""
                if descriptor_ui and preferred:
                    concept_id = f"MESH:{descriptor_ui}"
                    canonical = preferred.lower()
                    yield "mesh", concept_id, canonical, canonical
                    seen = {canonical}
                    for term in element.iter("Term"):
                        surface = (term.findtext("String") or "").strip().lower()
                        if surface and surface not in seen:
                            seen.add(surface)
                            yield "mesh", concept_id, canonical, surface
                element.clear()


def icd10_rows() -> Iterator[tuple[str, str, str, str]]:
    """Yields the static ICD-10 chapter and block name rows."""
    for code_range, title in ICD10_CHAPTERS:
        yield "icd10", f"ICD10:{code_range}", title.lower(), title.lower()
    for code_range, title in ICD10_BLOCKS:
        yield "icd10", f"ICD10:{code_range}", title.lower(), title.lower()


def corpus_documents(path: Path) -> Iterator[dict]:
    """Streams the JSON records of the zstd document store."""
    decompressor = zstandard.ZstdDecompressor()
    buffer = b""
    with path.open("rb") as handle:
        reader = decompressor.stream_reader(handle)
        while True:
            chunk = reader.read(1 << 20)
            if not chunk:
                break
            buffer += chunk
            lines = buffer.split(b"\n")
            buffer = lines.pop()
            for line in lines:
                if line.strip():
                    yield json.loads(line)


def drug_candidates(corpus_path: Path, limit: int) -> list[str]:
    """Top ``limit`` drug-like intervention names of the corpus by frequency."""
    counts: dict[str, int] = {}
    for record in corpus_documents(corpus_path):
        for item in record.get("interventions") or []:
            name = _clean(item.get("name") or "").lower()
            if name:
                counts[name] = counts.get(name, 0) + 1
        for item in record.get("mesh_interventions") or []:
            name = _clean(item.get("term") or "").lower()
            if name:
                counts[name] = counts.get(name, 0) + 1
    ranked = sorted(counts.items(), key=lambda item: (-item[1], item[0]))
    candidates: list[str] = []
    for name, _count in ranked:
        if len(name) < 3 or not any(character.isalpha() for character in name):
            continue
        candidates.append(name)
        if len(candidates) >= limit:
            break
    return candidates


def _rxnav_json(path: str, params: dict[str, str], timeout: float = 20.0) -> dict:
    """Fetches one RxNav JSON response with retries and backoff."""
    url = f"{RXNAV_BASE}/{path}?" + urllib.parse.urlencode(params)
    last_error: Exception | None = None
    for attempt in range(1, RETRIES + 1):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "browsPriv-ontology/0.1"})
            with urllib.request.urlopen(request, timeout=timeout) as response:
                return json.load(response)
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as error:
            last_error = error
            if attempt < RETRIES:
                time.sleep(2.0 * attempt)
    raise RuntimeError(f"{url}: {last_error}")


def _plausible(name: str, canonical: str) -> bool:
    """Whether an approximate RxNorm match is close enough to trust.

    ``approximateTerm`` always returns its best guess, so unrelated names get
    mapped to an arbitrary concept ("surveys and questionnaires" to
    "chloroquine and proguanil"). Keep a pair only when one name contains the
    other or the strings are genuinely similar.
    """
    if name == canonical or name in canonical or canonical in name:
        return True
    return difflib.SequenceMatcher(None, name, canonical).ratio() >= 0.6


def rxnorm_rows(
    corpus_path: Path, limit: int, workers: int = 4
) -> tuple[list[tuple[str, str, str, str]], int, int]:
    """Resolves the bounded drug list through RxNav ``approximateTerm``.

    Returns ``(rows, resolved, failed)``. Requests are throttled to
    :data:`THROTTLE_SECONDS` between starts across ``workers`` threads; a name
    that still fails after :data:`RETRIES` attempts is counted, not fatal.
    Results keep the candidate order, so a rerun is deterministic.
    """
    candidates = drug_candidates(corpus_path, limit)
    throttle = threading.Lock()
    last_start = [0.0]

    def fetch(name: str) -> tuple[str, dict | None]:
        with throttle:
            wait = THROTTLE_SECONDS - (time.monotonic() - last_start[0])
            if wait > 0:
                time.sleep(wait)
            last_start[0] = time.monotonic()
        try:
            return name, _rxnav_json("approximateTerm.json", {"term": name, "maxEntries": "3"})
        except RuntimeError as error:
            print(f"rxnorm: {error}", file=sys.stderr)
            return name, None

    rows: list[tuple[str, str, str, str]] = []
    resolved = 0
    failed = 0
    with ThreadPoolExecutor(max_workers=max(1, workers)) as pool:
        for index, (name, payload) in enumerate(pool.map(fetch, candidates), start=1):
            if payload is None:
                failed += 1
                continue
            group = payload.get("approximateGroup") or {}
            best = None
            for candidate in group.get("candidate") or []:
                if candidate.get("rxcui") and candidate.get("name"):
                    best = candidate
                    break
            if best is None:
                failed += 1
                continue
            rxcui = str(best["rxcui"])
            canonical = _clean(best["name"]).lower()
            if not _plausible(name, canonical):
                failed += 1
                continue
            rows.append(("rxnorm", f"RXNORM:{rxcui}", canonical, name))
            if canonical != name:
                rows.append(("rxnorm", f"RXNORM:{rxcui}", canonical, canonical))
            resolved += 1
            if index % 200 == 0:
                print(
                    f"rxnorm: {index}/{len(candidates)} names, "
                    f"{resolved} resolved, {failed} failed",
                    file=sys.stderr,
                )
    return rows, resolved, failed


def corpus_mesh_rows(corpus_path: Path) -> list[tuple[str, str, str, str]]:
    """MeSH terms carried by the corpus itself, for the RxNorm fallback."""
    rows: list[tuple[str, str, str, str]] = []
    for record in corpus_documents(corpus_path):
        for key in ("mesh_conditions", "mesh_interventions"):
            for item in record.get(key) or []:
                concept_id = _clean(item.get("id") or "")
                term = _clean(item.get("term") or "").lower()
                if concept_id and term:
                    rows.append(("corpus-mesh", f"MESH:{concept_id}", term, term))
    return rows


def build_mesh(zip_path: Path, out_path: Path) -> int:
    """Builds the MeSH + ICD-10 artifact; returns the row count."""
    rows = list(mesh_rows(zip_path))
    rows.extend(icd10_rows())
    count = write_tsv_zst(rows, out_path)
    print(f"mesh: {count} rows -> {out_path} ({out_path.stat().st_size} bytes)")
    return count


def build_rxnorm(corpus_path: Path, out_path: Path, limit: int, workers: int = 4) -> int:
    """Builds the RxNorm artifact, falling back to corpus MeSH on failure."""
    rows, resolved, failed = rxnorm_rows(corpus_path, limit, workers)
    if resolved == 0:
        print(
            "rxnorm: every request failed; falling back to the corpus MeSH terms",
            file=sys.stderr,
        )
        rows = corpus_mesh_rows(corpus_path)
    else:
        print(f"rxnorm: {resolved} resolved, {failed} failed", file=sys.stderr)
    count = write_tsv_zst(rows, out_path)
    print(f"rxnorm: {count} rows -> {out_path} ({out_path.stat().st_size} bytes)")
    return count


def _parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="nlp.ontology", description=__doc__.splitlines()[0])
    parser.add_argument("--ontology-dir", type=Path, default=DEFAULT_ONTOLOGY_DIR)
    sub = parser.add_subparsers(dest="command", required=True)

    mesh = sub.add_parser("mesh", help="build mesh_terms.tsv.zst from the descriptor zip")
    mesh.add_argument("--zip", type=Path, required=True)

    rxnorm = sub.add_parser("rxnorm", help="build rxnorm_terms.tsv.zst through RxNav")
    rxnorm.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS)
    rxnorm.add_argument("--limit", type=int, default=2000)
    rxnorm.add_argument("--workers", type=int, default=4, help="concurrent RxNav requests")

    icd10 = sub.add_parser("icd10", help="print the static ICD-10 table")
    icd10.add_argument("--tsv", action="store_true", help="print TSV rows instead of a summary")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    if args.command == "mesh":
        build_mesh(args.zip, args.ontology_dir / "mesh_terms.tsv.zst")
    elif args.command == "rxnorm":
        build_rxnorm(
            args.corpus, args.ontology_dir / "rxnorm_terms.tsv.zst", args.limit, args.workers
        )
    elif args.command == "icd10":
        if args.tsv:
            for row in icd10_rows():
                print("\t".join(row))
        else:
            print(f"{len(ICD10_CHAPTERS)} chapters, {len(ICD10_BLOCKS)} blocks")
    return 0


if __name__ == "__main__":
    sys.exit(main())
