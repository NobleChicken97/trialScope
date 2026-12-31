#!/usr/bin/env python3
"""Make a deterministically typoed copy of a BEIR queries.jsonl file.

For each query, one token of at least five letters that occurs in the
vocabulary is picked with a seeded RNG and given exactly one seeded edit:
delete a character, transpose an adjacent pair, or replace a vowel with a
different vowel. The result must differ from the original token and must
not itself be in the vocabulary; if no edit of the picked token qualifies,
the query is written unchanged. Query ids and all other record fields are
preserved, so the typoed file scores against the same qrels as the clean
one. This is the input for measuring the zero-results "did you mean"
corrector (`beir_eval --spell`); it changes no production behaviour.

The vocabulary comes from a BEIR corpus.jsonl (`--corpus`, reading the
`title` and `text` fields) or from a plain text file with one term per
line (`--vocab`); exactly one of the two is required. Tokenization here is
deliberately simple (lowercased letter runs) and matches the candidate
selection only: the Rust corrector tokenizes again on its side.

Usage::

    python3 scripts/make_typo_queries.py --queries QUERIES.jsonl \\
        --out queries_typo.jsonl --corpus CORPUS.jsonl [--seed 42]
    python3 scripts/make_typo_queries.py --queries QUERIES.jsonl \\
        --out queries_typo.jsonl --vocab vocab.txt

Exit: 0 on success, 2 on a usage or input error (argparse convention).
"""

from __future__ import annotations

import argparse
import json
import pathlib
import random
import re
import sys
from collections.abc import Sequence

TOKEN_RE = re.compile(r"[A-Za-z]+")
MIN_TOKEN_LEN = 5
VOWELS = "aeiou"


def tokens_of(text: str) -> list[str]:
    """Lowercased letter-run tokens of ``text``, in order."""
    return [match.group(0).lower() for match in TOKEN_RE.finditer(text)]


def load_vocab_from_corpus(path: pathlib.Path) -> set[str]:
    """Vocabulary of lowercased letter-run tokens in a corpus.jsonl file."""
    vocab: set[str] = set()
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue
            record = json.loads(line)
            for field in ("title", "text"):
                value = record.get(field)
                if isinstance(value, str):
                    vocab.update(tokens_of(value))
    return vocab


def load_vocab(path: pathlib.Path) -> set[str]:
    """Vocabulary from a text file with one lowercased term per line."""
    vocab: set[str] = set()
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            term = line.strip().lower()
            if term:
                vocab.add(term)
    return vocab


def _edited_variants(token: str, rng: random.Random) -> list[str]:
    """All single-edit variants of ``token`` for the operations that apply.

    Positions are shuffled with ``rng`` so the choice among qualifying
    variants is seeded, not positional. Vowel replacement keeps the case
    pattern of the vowel it replaces.
    """
    variants: list[str] = []

    positions = list(range(len(token)))
    rng.shuffle(positions)
    for index in positions:
        variants.append(token[:index] + token[index + 1 :])

    if len(token) >= 2:
        swaps = list(range(len(token) - 1))
        rng.shuffle(swaps)
        for index in swaps:
            swapped = (
                token[:index] + token[index + 1] + token[index] + token[index + 2 :]
            )
            variants.append(swapped)

    vowel_positions = [
        index for index, char in enumerate(token) if char.lower() in VOWELS
    ]
    rng.shuffle(vowel_positions)
    for index in vowel_positions:
        original = token[index]
        replacements = [vowel for vowel in VOWELS if vowel != original.lower()]
        for replacement in rng.sample(replacements, len(replacements)):
            char = replacement.upper() if original.isupper() else replacement
            variants.append(token[:index] + char + token[index + 1 :])
    return variants


def typo_query(
    text: str, vocab: set[str], rng: random.Random
) -> tuple[str, str | None]:
    """Return ``text`` with one seeded typo, or unchanged if none qualifies.

    The candidate tokens are letter runs of at least ``MIN_TOKEN_LEN``
    characters whose lowercased form is in ``vocab``. One candidate is
    picked with ``rng``; the first shuffled single edit of it that differs
    from the token and is not in ``vocab`` is applied (``rng`` state makes
    the whole process reproducible for a given seed).

    Returns the (possibly unchanged) text and the lowercased original
    token that was typoed, or ``None`` when nothing was changed.
    """
    candidates = [
        match
        for match in TOKEN_RE.finditer(text)
        if len(match.group(0)) >= MIN_TOKEN_LEN and match.group(0).lower() in vocab
    ]
    if not candidates:
        return text, None
    match = rng.choice(candidates)
    token = match.group(0)
    for variant in _edited_variants(token, rng):
        if variant == token or variant.lower() in vocab:
            continue
        return text[: match.start()] + variant + text[match.end() :], token.lower()
    return text, None


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="make_typo_queries.py",
        description="Write a seeded typoed copy of a BEIR queries.jsonl file.",
    )
    parser.add_argument(
        "--queries", required=True, type=pathlib.Path, help="input queries.jsonl"
    )
    parser.add_argument(
        "--out", required=True, type=pathlib.Path, help="output queries_typo.jsonl"
    )
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument(
        "--corpus", type=pathlib.Path, help="BEIR corpus.jsonl for the vocabulary"
    )
    source.add_argument(
        "--vocab", type=pathlib.Path, help="text file, one vocabulary term per line"
    )
    parser.add_argument("--seed", type=int, default=42, help="RNG seed (default: 42)")
    args = parser.parse_args(argv)

    try:
        vocab = (
            load_vocab_from_corpus(args.corpus)
            if args.corpus is not None
            else load_vocab(args.vocab)
        )
    except (OSError, json.JSONDecodeError) as error:
        print(f"make_typo_queries: cannot read vocabulary: {error}", file=sys.stderr)
        return 2

    rng = random.Random(args.seed)
    changed = 0
    total = 0
    try:
        with (
            args.queries.open(encoding="utf-8") as handle,
            args.out.open("w", encoding="utf-8") as out,
        ):
            for line in handle:
                if not line.strip():
                    continue
                record = json.loads(line)
                total += 1
                text = record.get("text")
                if isinstance(text, str):
                    new_text, typoed = typo_query(text, vocab, rng)
                    if typoed is not None:
                        changed += 1
                        record["text"] = new_text
                out.write(json.dumps(record, ensure_ascii=False) + "\n")
    except (OSError, json.JSONDecodeError) as error:
        print(f"make_typo_queries: {error}", file=sys.stderr)
        return 2
    print(f"{args.out}: {total} queries, {changed} typoed, seed={args.seed}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
