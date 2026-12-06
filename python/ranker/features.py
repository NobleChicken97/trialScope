"""Feature extraction for the learned reranker (CP19).

For every ``(query, candidate doc)`` pair in a BM25 top-100 run file this
module computes a fixed-order feature vector:

===============  =========================================================
feature          meaning
===============  =========================================================
bm25_score       the engine's BM25 score, read from the run file
term_contrib_0..4  the five largest per-query-term BM25 contributions of the
                 pair, descending, padded with 0 when fewer terms matched;
                 ties break by term ascending
doc_length       document length in analyzed tokens
term_match_count number of distinct query terms occurring in the document
query_length     number of analyzed query tokens (repeats counted)
term_match_ratio term_match_count / query_length (0 for an empty query)
doc_length_rank  percentile of this document's length among the query's
                 candidates, in [0, 1]: (# candidates strictly shorter) /
                 (candidates - 1), 0 for a single candidate or all equal
===============  =========================================================

``FEATURES`` is the single source of truth for the order. ``train.py`` and
``parity.py`` import it, and the Rust parity check (``rerank_eval``) reads the
manifest written next to the exported model, so training and serving cannot
drift apart.

The per-term contributions are computed by a Python port of the Rust engine's
tokenizer (``crates/engine/src/tokenizer.rs``), Porter stemmer
(``crates/engine/src/analysis.rs``) and BM25 scorer
(``crates/engine/src/bm25.rs``); ``validate_run`` checks their sum against the
Rust engine's own score for every pair. Phrase matching is not a feature: the
in-memory index stores ``(doc_id, tf)`` postings without positions, so the
engine cannot answer phrase queries on this path (noted again in ADR 013).
"""

from __future__ import annotations

import argparse
import bisect
import json
import math
import sys
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path

FEATURES: list[str] = [
    "bm25_score",
    "term_contrib_0",
    "term_contrib_1",
    "term_contrib_2",
    "term_contrib_3",
    "term_contrib_4",
    "doc_length",
    "term_match_count",
    "query_length",
    "term_match_ratio",
    "doc_length_rank",
]

TOP_TERMS = 5

# ---------------------------------------------------------------------------
# Tokenizer: a port of crates/engine/src/tokenizer.rs
# ---------------------------------------------------------------------------

_CJK_RANGES = (
    (0x1100, 0x11FF),
    (0x2E80, 0x2FDF),
    (0x3040, 0x30FF),
    (0x3100, 0x312F),
    (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF),
    (0xA960, 0xA97F),
    (0xAC00, 0xD7AF),
    (0xF900, 0xFAFF),
    (0x20000, 0x2FA1F),
)


def _is_cjk(ch: str) -> bool:
    code = ord(ch)
    return any(low <= code <= high for low, high in _CJK_RANGES)


def _same_run(previous: str, nxt: str) -> bool:
    if previous.isnumeric() or nxt.isnumeric():
        return True
    return _is_cjk(previous) == _is_cjk(nxt)


def tokenize(text: str) -> list[str]:
    """Split text into lowercased terms, keeping biomedical units together."""
    tokens: list[str] = []
    pos = 0
    length = len(text)
    while pos < length:
        first = text[pos]
        if not first.isalnum():
            pos += 1
            continue
        start = pos
        last = first
        pos += 1
        while pos < length:
            nxt = text[pos]
            if nxt.isalnum():
                if not _same_run(last, nxt):
                    break
                last = nxt
                pos += 1
            elif nxt == "+":
                after = text[pos + 1] if pos + 1 < length else None
                stays = after is None or not after.isalnum() or _same_run(last, after)
                if not stays:
                    break
                while pos < length and text[pos] == "+":
                    pos += 1
            elif nxt in "-./":
                after = text[pos + 1] if pos + 1 < length else None
                joins = after is not None and after.isalnum() and _same_run(last, after)
                if not joins:
                    break
                pos += 1
            else:
                break
        tokens.append(text[start:pos].lower())
    return tokens


# ---------------------------------------------------------------------------
# Porter stemmer: a port of the implementation in crates/engine/src/analysis.rs
# ---------------------------------------------------------------------------

_STEP_2: tuple[tuple[str, str], ...] = (
    ("ational", "ate"),
    ("ization", "ize"),
    ("iveness", "ive"),
    ("fulness", "ful"),
    ("ousness", "ous"),
    ("biliti", "ble"),
    ("tional", "tion"),
    ("ation", "ate"),
    ("alism", "al"),
    ("iviti", "ive"),
    ("ousli", "ous"),
    ("entli", "ent"),
    ("aliti", "al"),
    ("ator", "ate"),
    ("enci", "ence"),
    ("anci", "ance"),
    ("izer", "ize"),
    ("abli", "able"),
    ("alli", "al"),
    ("logi", "log"),
    ("eli", "e"),
)

_STEP_3: tuple[tuple[str, str], ...] = (
    ("icate", "ic"),
    ("ative", ""),
    ("alize", "al"),
    ("iciti", "ic"),
    ("ical", "ic"),
    ("ful", ""),
    ("ness", ""),
)

_STEP_4: tuple[str, ...] = (
    "ement",
    "ance",
    "ence",
    "able",
    "ible",
    "ment",
    "ant",
    "ent",
    "ion",
    "ism",
    "ate",
    "iti",
    "ous",
    "ive",
    "ize",
    "al",
    "er",
    "ic",
    "ou",
)


def _is_vowel(ch: str, previous_vowel: bool) -> bool:
    if ch in "aeiou":
        return True
    if ch == "y":
        return not previous_vowel
    return False


def _vowel_flags(word: list[str]) -> list[bool]:
    flags: list[bool] = []
    previous_vowel = False
    for ch in word:
        vowel = _is_vowel(ch, previous_vowel)
        flags.append(vowel)
        previous_vowel = vowel
    return flags


def _measure(word: list[str]) -> int:
    flags = _vowel_flags(word)
    return sum(1 for left, right in zip(flags, flags[1:], strict=False) if left and not right)


def _contains_vowel(word: list[str]) -> bool:
    return any(_vowel_flags(word))


def _ends_with(word: list[str], suffix: str) -> bool:
    target = list(suffix)
    return len(word) >= len(target) and word[len(word) - len(target) :] == target


def _replace_suffix(word: list[str], suffix_len: int, replacement: str) -> None:
    del word[len(word) - suffix_len :]
    word.extend(replacement)


def _ends_double_consonant(word: list[str]) -> bool:
    length = len(word)
    return (
        length >= 2
        and word[-1] == word[-2]
        and not _is_vowel(word[-1], False)
        and word[-1] not in "lsz"
    )


def _ends_cvc(word: list[str]) -> bool:
    length = len(word)
    if length < 3:
        return False
    flags = _vowel_flags(word)
    return not flags[-3] and flags[-2] and not flags[-1] and word[-1] not in "wxy"


def _step_1a(word: list[str]) -> list[str]:
    if _ends_with(word, "sses"):
        del word[-2:]
    elif _ends_with(word, "ies"):
        _replace_suffix(word, 3, "i")
    elif not _ends_with(word, "ss") and _ends_with(word, "s"):
        stem = word[:-1]
        flags = _vowel_flags(stem)
        if any(flags[: max(len(stem) - 1, 0)]):
            word.pop()
    return word


def _step_1b(word: list[str]) -> list[str]:
    stripped = False
    if _ends_with(word, "eed"):
        if _measure(word[:-3]) > 0:
            word.pop()
    elif _ends_with(word, "ed"):
        if _contains_vowel(word[:-2]):
            del word[-2:]
            stripped = True
    elif _ends_with(word, "ing") and _contains_vowel(word[:-3]):
        del word[-3:]
        stripped = True
    if not stripped:
        return word
    if _ends_with(word, "at") or _ends_with(word, "bl") or _ends_with(word, "iz"):
        word.append("e")
    elif _ends_double_consonant(word):
        word.pop()
    elif _measure(word) == 1 and _ends_cvc(word):
        word.append("e")
    return word


def _step_1c(word: list[str]) -> list[str]:
    if _ends_with(word, "y") and _contains_vowel(word[:-1]):
        word[-1] = "i"
    return word


def _porter_replace(
    word: list[str], rules: Iterable[tuple[str, str]], min_measure: int
) -> list[str]:
    for suffix, replacement in rules:
        if _ends_with(word, suffix):
            suffix_len = len(suffix)
            if _measure(word[:-suffix_len]) > min_measure:
                _replace_suffix(word, suffix_len, replacement)
            return word
    return word


def _step_4(word: list[str]) -> list[str]:
    for suffix in _STEP_4:
        if _ends_with(word, suffix):
            suffix_len = len(suffix)
            stem_len = len(word) - suffix_len
            if _measure(word[:stem_len]) > 1:
                stem_ends_ok = suffix != "ion" or (stem_len > 0 and word[stem_len - 1] in "st")
                if stem_ends_ok:
                    del word[stem_len:]
            return word
    return word


def _step_5a(word: list[str]) -> list[str]:
    if _ends_with(word, "e"):
        stem_len = len(word) - 1
        measure = _measure(word[:stem_len])
        if measure > 1 or (measure == 1 and not _ends_cvc(word[:stem_len])):
            del word[stem_len:]
    return word


def _step_5b(word: list[str]) -> list[str]:
    if _ends_with(word, "ll") and _measure(word[:-1]) > 1:
        word.pop()
    return word


def porter_stem(term: str) -> str:
    """Stem one term with Porter (1980), matching the Rust engine."""
    word = list(term)
    for step in (_step_1a, _step_1b, _step_1c):
        word = step(word)
    word = _porter_replace(word, _STEP_2, 0)
    word = _porter_replace(word, _STEP_3, 0)
    for step in (_step_4, _step_5a, _step_5b):
        word = step(word)
    return "".join(word)


def analyze(text: str) -> list[str]:
    """Tokenize and Porter-stem, the project retrieval default (ADR 003)."""
    return [porter_stem(term) for term in tokenize(text)]


# ---------------------------------------------------------------------------
# BM25: a port of crates/engine/src/bm25.rs over the BEIR corpus
# ---------------------------------------------------------------------------


@dataclass
class Bm25Index:
    """Inverted index over analyzed BEIR documents, keyed by corpus id."""

    postings: dict[str, dict[str, int]]
    doc_lengths: dict[str, int]
    term_count: int

    @classmethod
    def build(cls, corpus: Iterable[tuple[str, str]]) -> Bm25Index:
        postings: dict[str, dict[str, int]] = {}
        doc_lengths: dict[str, int] = {}
        term_count = 0
        for doc_id, text in corpus:
            # beir_eval analyzes the document, joins the terms with single
            # spaces and hands the string to InMemoryIndex::add_document,
            # which tokenizes it again. The second tokenization drops a
            # trailing -, . or / left by stemming (e.g. "dhea-s" -> "dhea-"
            # -> "dhea"), so it must be replicated here for score parity.
            analyzed = " ".join(analyze(text))
            frequencies: dict[str, int] = {}
            for term in tokenize(analyzed):
                frequencies[term] = frequencies.get(term, 0) + 1
            length = sum(frequencies.values())
            doc_lengths[doc_id] = length
            term_count += length
            for term, tf in frequencies.items():
                postings.setdefault(term, {})[doc_id] = tf
        return cls(postings=postings, doc_lengths=doc_lengths, term_count=term_count)

    @property
    def doc_count(self) -> int:
        return len(self.doc_lengths)

    @property
    def average_document_length(self) -> float:
        return self.term_count / self.doc_count if self.doc_count else 0.0

    def idf(self, term: str) -> float:
        postings = self.postings.get(term, {})
        if not postings or not self.doc_count:
            return 0.0
        n = float(self.doc_count)
        df = float(len(postings))
        return math.log(1.0 + (n - df + 0.5) / (df + 0.5))

    def term_contributions(self, term: str, k1: float, b: float) -> dict[str, float]:
        """BM25 contribution of ``term`` for every document containing it."""
        postings = self.postings.get(term, {})
        if not postings:
            return {}
        idf = self.idf(term)
        average_length = self.average_document_length
        contributions: dict[str, float] = {}
        for doc_id, tf in postings.items():
            length = self.doc_lengths[doc_id]
            length_norm = 1.0 - b + b * (length / average_length) if average_length > 0.0 else 1.0
            contributions[doc_id] = idf * tf * (k1 + 1.0) / (tf + k1 * length_norm)
        return contributions


# ---------------------------------------------------------------------------
# Inputs
# ---------------------------------------------------------------------------


def load_corpus(path: str | Path) -> dict[str, str]:
    """Read a BEIR corpus.jsonl into ``{_id: title + ". " + text}``."""
    corpus: dict[str, str] = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue
            record = json.loads(line)
            title = record.get("title") or ""
            text = record.get("text") or ""
            corpus[record["_id"]] = f"{title}. {text}" if title else text
    return corpus


def load_queries(path: str | Path) -> dict[str, str]:
    queries: dict[str, str] = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue
            record = json.loads(line)
            queries[record["_id"]] = record.get("text") or ""
    return queries


def load_run(path: str | Path) -> dict[str, list[tuple[str, float]]]:
    """Read a TREC run into ``{qid: [(docid, score), ...]}`` in file order."""
    run: dict[str, list[tuple[str, float]]] = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            parts = line.split()
            if len(parts) < 5:
                continue
            try:
                score = float(parts[4])
            except ValueError:
                continue
            run.setdefault(parts[0], []).append((parts[2], score))
    return run


# ---------------------------------------------------------------------------
# Feature extraction
# ---------------------------------------------------------------------------


def pair_features(
    index: Bm25Index,
    contribution_cache: dict[str, dict[str, float]],
    query_terms: list[str],
    doc_id: str,
    bm25_score: float,
    k1: float,
    b: float,
    doc_length_rank: float = 0.0,
) -> tuple[list[float], float]:
    """One feature vector in ``FEATURES`` order plus the full term sum.

    The second value is the sum over every matching query term (repeats
    included), i.e. the Python BM25 score for the pair; ``extract`` compares
    it with the engine's run-file score. ``doc_length_rank`` is supplied by
    the caller because it is relative to the query's other candidates.
    """
    per_term: dict[str, float] = {}
    match_count = 0
    for term in query_terms:
        postings = index.postings.get(term)
        if not postings or doc_id not in postings:
            continue
        match_count += 1
        if term not in contribution_cache:
            contribution_cache[term] = index.term_contributions(term, k1, b)
        per_term[term] = per_term.get(term, 0.0) + contribution_cache[term][doc_id]

    ranked_terms = sorted(per_term.items(), key=lambda item: (-item[1], item[0]))
    top = [value for _, value in ranked_terms[:TOP_TERMS]]
    top.extend([0.0] * (TOP_TERMS - len(top)))

    features = [
        bm25_score,
        *top,
        float(index.doc_lengths[doc_id]),
        float(match_count),
        float(len(query_terms)),
        float(match_count) / len(query_terms) if query_terms else 0.0,
        doc_length_rank,
    ]
    return features, sum(per_term.values())


def doc_length_ranks(index: Bm25Index, candidates: Sequence[tuple[str, float]]) -> dict[str, float]:
    """Percentile of each candidate's length among the query's candidates.

    ``0`` is the shortest candidate and ``1`` the longest; ties share the
    value of the strictly-shorter count, and a single candidate is ``0``.
    """
    lengths = sorted(index.doc_lengths[doc_id] for doc_id, _ in candidates)
    count = len(lengths)
    ranks: dict[str, float] = {}
    for doc_id, _ in candidates:
        ranks[doc_id] = (
            bisect.bisect_left(lengths, index.doc_lengths[doc_id]) / (count - 1)
            if count > 1
            else 0.0
        )
    return ranks


@dataclass
class ExtractStats:
    """How well the Python BM25 port reproduces the engine's run scores."""

    pairs: int = 0
    max_abs_diff: float = 0.0
    max_rel_diff: float = 0.0
    over_tolerance: int = 0


def extract(
    corpus: dict[str, str],
    queries: dict[str, str],
    run: dict[str, list[tuple[str, float]]],
    k1: float = 0.9,
    b: float = 0.4,
    tolerance: float = 1e-3,
) -> tuple[list[dict[str, object]], ExtractStats]:
    """Feature rows for every run pair: qid, docid, rank, bm25_score, features."""
    index = Bm25Index.build(corpus.items())
    contribution_cache: dict[str, dict[str, float]] = {}
    rows: list[dict[str, object]] = []
    stats = ExtractStats()
    for qid, hits in run.items():
        query_terms = analyze(queries.get(qid, ""))
        candidates = [(doc_id, score) for doc_id, score in hits if doc_id in index.doc_lengths]
        length_ranks = doc_length_ranks(index, candidates)
        for rank, (doc_id, score) in enumerate(hits, start=1):
            if doc_id not in index.doc_lengths:
                continue
            features, python_score = pair_features(
                index,
                contribution_cache,
                query_terms,
                doc_id,
                score,
                k1,
                b,
                length_ranks[doc_id],
            )
            diff = abs(python_score - score)
            stats.pairs += 1
            stats.max_abs_diff = max(stats.max_abs_diff, diff)
            stats.max_rel_diff = max(stats.max_rel_diff, diff / max(score, 1e-9))
            if diff > tolerance * max(score, 1.0):
                stats.over_tolerance += 1
            rows.append(
                {
                    "qid": qid,
                    "docid": doc_id,
                    "rank": rank,
                    "bm25_score": score,
                    "features": features,
                }
            )
    return rows, stats


def write_jsonl(path: str | Path, rows: Iterable[dict[str, object]]) -> int:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    count = 0
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        for row in rows:
            handle.write(json.dumps(row, sort_keys=True) + "\n")
            count += 1
    return count


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="ranker.features",
        description="Extract reranker features for every pair of a BM25 run.",
    )
    parser.add_argument("--corpus", required=True, help="BEIR corpus.jsonl")
    parser.add_argument("--queries", required=True, help="BEIR queries.jsonl")
    parser.add_argument("--run", required=True, help="BM25 TREC run file")
    parser.add_argument("--out", required=True, help="output features JSONL")
    parser.add_argument("--k1", type=float, default=0.9, help="BM25 k1 (default 0.9)")
    parser.add_argument("--b", type=float, default=0.4, help="BM25 b (default 0.4)")
    args = parser.parse_args(argv)

    corpus = load_corpus(args.corpus)
    queries = load_queries(args.queries)
    run = load_run(args.run)
    rows, stats = extract(corpus, queries, run, k1=args.k1, b=args.b)
    written = write_jsonl(args.out, rows)
    print(
        f"{args.out}: {written} pairs, {len(FEATURES)} features {FEATURES}",
        file=sys.stderr,
    )
    print(
        f"python BM25 vs engine run scores: max abs diff {stats.max_abs_diff:.3e}, "
        f"max rel diff {stats.max_rel_diff:.3e}, "
        f"{stats.over_tolerance}/{stats.pairs} pairs over tolerance",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
