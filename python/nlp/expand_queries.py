"""Expands BEIR query files through a concept dictionary (F4 ablation).

Reads a BEIR ``queries.jsonl`` and a TSV dictionary (plain or zstd, the format
of ``data/ontologies/*.tsv.zst``), matches concepts in every query with a
greedy longest-match scan, appends the canonical name and entry terms of the
matched concepts to the query text, and writes a new ``queries.jsonl`` with
the same ``_id`` values.

The expansion policy mirrors the Rust matcher defaults: at most 8 terms per
concept and 32 terms per query, terms already present are not repeated.

Usage::

    PYTHONPATH=python .venv/bin/python -m nlp.expand_queries \\
        --queries data/judged/beir/nfcorpus/queries.jsonl \\
        --dictionary data/ontologies/mesh_terms.tsv.zst \\
        --out data/tmp/nfcorpus-queries-expanded.jsonl
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

import zstandard

#: Approximation of the Rust biomedical tokenizer: alphanumeric runs joined
#: by ``-``, ``.``, ``/`` or ``+``, with a trailing ``+`` kept.
TOKEN_RE = re.compile(r"[^\W_]+(?:[-./+][^\W_]+)*\+*", re.UNICODE)

#: Default cap of expansion terms per concept.
MAX_TERMS_PER_CONCEPT = 8

#: Default cap of expansion terms per query.
MAX_EXPANSION_TERMS = 32


def tokenize(text: str) -> list[str]:
    """Lowercase tokens of ``text``, approximating the Rust tokenizer."""
    return [match.group(0).lower() for match in TOKEN_RE.finditer(text)]


def read_dictionary(paths: list[Path]) -> dict[tuple[str, ...], dict]:
    """Merges dictionary TSV files into ``token tuple -> concept`` entries."""
    concepts: dict[tuple[str, ...], dict] = {}
    for path in paths:
        raw = path.read_bytes()
        data = (
            zstandard.ZstdDecompressor().decompress(raw)
            if path.suffix == ".zst"
            else raw
        )
        for line in data.decode("utf-8").splitlines():
            if not line or line.startswith("#"):
                continue
            _source, concept_id, canonical, term = line.split("\t")
            tokens = tuple(tokenize(term))
            if not tokens:
                continue
            entry = concepts.setdefault(
                tokens,
                {
                    "concept_id": concept_id,
                    "canonical": tuple(tokenize(canonical)),
                    "terms": [],
                },
            )
            if entry["concept_id"] != concept_id:
                # A surface form shared by two concepts: keep the first, the
                # same policy as the Rust matcher's insertion order.
                continue
            normalized = " ".join(tokens)
            if normalized not in entry["terms"]:
                entry["terms"].append(normalized)
    return concepts


def expand_query(
    text: str,
    concepts: dict[tuple[str, ...], dict],
    max_per_concept: int = MAX_TERMS_PER_CONCEPT,
    max_total: int = MAX_EXPANSION_TERMS,
) -> list[str]:
    """Returns the expansion terms for one query text, deduplicated."""
    tokens = tokenize(text)
    longest = max((len(key) for key in concepts), default=1)
    present = {
        " ".join(tokens[index:index + size])
        for index in range(len(tokens))
        for size in range(1, min(longest, len(tokens) - index) + 1)
    }
    added: list[str] = []
    seen: set[str] = set()
    index = 0
    while index < len(tokens):
        matched = None
        for size in range(min(longest, len(tokens) - index), 0, -1):
            key = tuple(tokens[index:index + size])
            if key in concepts:
                matched = concepts[key]
                index += size
                break
        if matched is None:
            index += 1
            continue
        candidates = [" ".join(matched["canonical"])]
        candidates.extend(matched["terms"])
        taken = 0
        for term in candidates:
            if not term or term in seen or term in present:
                continue
            if taken >= max_per_concept or len(added) >= max_total:
                return added
            seen.add(term)
            added.append(term)
            taken += 1
    return added


def expand_file(
    queries: Path,
    dictionaries: list[Path],
    out: Path,
    max_per_concept: int = MAX_TERMS_PER_CONCEPT,
    max_total: int = MAX_EXPANSION_TERMS,
) -> dict[str, int]:
    """Expands every query of ``queries`` into ``out``; returns statistics."""
    concepts = read_dictionary(dictionaries)
    stats = {"queries": 0, "expanded_queries": 0, "added_terms": 0}
    out.parent.mkdir(parents=True, exist_ok=True)
    with queries.open(encoding="utf-8") as source, out.open("w", encoding="utf-8") as sink:
        for line in source:
            if not line.strip():
                continue
            record = json.loads(line)
            text = record.get("text") or ""
            added = expand_query(text, concepts, max_per_concept, max_total)
            record["text"] = " ".join([text, *added]).strip()
            stats["queries"] += 1
            if added:
                stats["expanded_queries"] += 1
                stats["added_terms"] += len(added)
            sink.write(json.dumps(record) + "\n")
    return stats


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="nlp.expand_queries",
        description="Expand BEIR queries through a concept dictionary.",
    )
    parser.add_argument("--queries", type=Path, required=True)
    parser.add_argument(
        "--dictionary",
        type=Path,
        action="append",
        required=True,
        help="TSV dictionary (repeat for more than one)",
    )
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--max-per-concept", type=int, default=MAX_TERMS_PER_CONCEPT)
    parser.add_argument("--max-total", type=int, default=MAX_EXPANSION_TERMS)
    args = parser.parse_args(argv)
    stats = expand_file(
        args.queries,
        args.dictionary,
        args.out,
        args.max_per_concept,
        args.max_total,
    )
    print(json.dumps(stats), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
