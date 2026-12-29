#!/usr/bin/env python3
"""Verify that every headline number in README.md is attributed to a measurement.

The rule this enforces, per row of the README ``## Headline numbers`` table:

1. Every numeric token in the row (label and value cells, minus the structural
   ``IGNORE`` set) must appear on a line of ``docs/benchmarks/summary.md``, the
   canonical evidence file the README cites. A token matches an evidence number
   exactly, or when the evidence value rounds to the quoted token at the
   precision the README quotes (260.8 MiB traces "261 MB"; 96.0-96.4% traces
   "~96%"). Summary lines inherit their Markdown section headings as context.
2. The matching line must share at least one identifying word with the row's
   lead-cell label (after stripping Markdown paths, links and stopwords), so a
   number sitting in an unrelated row or section does not count.
3. If the row compares against Lucene, attribution is role-aware. A token
   written as ours (left of ``vs`` in an ``X vs Y`` pair) must have a
   non-Lucene-baseline evidence line; a token written as Lucene's (preceded by
   ``Lucene`` or on the right of ``vs``) must have a Lucene-baseline line. So
   swapping our TREC nDCG@10 0.4349 for Lucene's 0.3644 -- a token that occurs
   in the same README row and the same summary section -- fails.

Evidence is deliberately limited to ``docs/benchmarks/summary.md`` instead of
every file under ``docs/logs/`` and ``docs/benchmarks/``. The README promises
every headline number is traceable there, and meta-discussion elsewhere (for
example the quality audit's description of this very check: 'Changing ...
from 0.4349 to 0.3644') would otherwise let a swapped token pass.

Residual weaknesses, stated honestly:

- Two values with the same role and label-word context can still be swapped
  (for example nfcorpus 0.3096 vs scifact 0.6715 in the retrieval row share
  ``ndcg``/``bm25`` and neither is a Lucene baseline).
- Evidence values may be more precise than the README quote (rounding rule).
- A number recorded only in ``docs/logs/`` must be anchored in summary.md to
  count; summary.md carries truthful rows for the log-only figures the README
  quotes (13.7 ms warm p50, the 150 ms interim target, the paused-hosting date).
- Role detection only applies to rows that mention Lucene, so a non-Lucene
  baseline swap inside a context-sharing row is not caught.

Structural numbers (versions, dates, counts we control) stay in ``IGNORE``
unchanged. ``9k``/``100k`` shorthand is normalized to 9000/100000 so it
compares with the summary's ``9,000``/``100,000``. Digits embedded in names
such as ``BM25`` keep the historic tokenizer behaviour.

Usage: python3 scripts/claims_check.py [--verbose] [--readme PATH] [--summary PATH]
Exit: 0 if every claim is attributable, 1 otherwise.
"""

from __future__ import annotations

import argparse
import dataclasses
import pathlib
import re
import sys
from collections.abc import Sequence

REPO = pathlib.Path(__file__).resolve().parents[1]
README = REPO / "README.md"
SUMMARY = REPO / "docs" / "benchmarks" / "summary.md"

# Numbers that appear in the headline table but are structural rather than
# measured (counts of things we control, versions, dates).
IGNORE = {
    "2026",
    "2027",
    "09",
    "12",
    "06",
    "08",
    "1",
    "2",
    "3",
    "4",
    "5",
    "0",
    "10",
    "100",
    "1000",
    "615",
    "9000",
    "2026-12-06",
    "v1",
    "v2",
}

_NUMBER_RE = re.compile(r"\d+(?:[.,]\d+)?[kK]?")
_PATH_RE = re.compile(r"[\w./%-]+\.md\b|\bdata/[\w./-]+|`[^`]*`|https?://\S+")
_LUCENE_RE = re.compile(r"\blucene\b")
_OURS_RE = re.compile(r"\b(?:our|ours|shipped|product)\b")
_STOPWORDS = frozenset(
    {
        "a",
        "an",
        "the",
        "of",
        "on",
        "in",
        "at",
        "for",
        "to",
        "vs",
        "and",
        "with",
        "by",
        "from",
        "or",
        "not",
        "is",
        "are",
        "as",
        "it",
        "its",
        "be",
        "this",
        "that",
        "than",
        "per",
        "was",
        "were",
        "has",
        "have",
        "had",
        "but",
        "if",
        "then",
        "so",
        "we",
        "our",
        "ours",
    }
)


@dataclasses.dataclass(frozen=True)
class HeadlineRow:
    label: str
    value: str


@dataclasses.dataclass(frozen=True)
class EvidenceLine:
    number: int
    text: str
    numbers: frozenset[str]
    words: frozenset[str]
    lucene_only: bool


@dataclasses.dataclass(frozen=True)
class ClaimFailure:
    row: str
    token: str
    roles: tuple[str, ...]
    reason: str


@dataclasses.dataclass
class CheckReport:
    checked: int
    distinct_tokens: int
    failures: list[ClaimFailure]
    error: str | None = None


def headline_block(text: str) -> str:
    """Return the README section that holds the headline numbers."""
    start = text.find("## Headline numbers")
    if start == -1:
        return ""
    end = text.find("\n## ", start + 5)
    return text[start : end if end != -1 else len(text)]


def headline_rows(block: str) -> list[HeadlineRow]:
    """Parse the lead-cell label and value cells of the headline table."""
    rows: list[HeadlineRow] = []
    for line in block.splitlines():
        stripped = line.strip()
        if not stripped.startswith("|"):
            continue
        cells = [cell.strip() for cell in stripped.strip("|").split("|")]
        if len(cells) < 2:
            continue
        if (
            all(set(cell) <= set("-: ") for cell in cells)
            or cells[0].lower() == "metric"
        ):
            continue
        rows.append(HeadlineRow(label=cells[0], value=" | ".join(cells[1:])))
    return rows


def _normalize_number(raw: str) -> str:
    raw = raw.replace(",", "")
    if raw[-1] in "kK":
        value = float(raw[:-1]) * 1000
        return str(int(value)) if value.is_integer() else str(value)
    return raw


def numbers_in(text: str) -> set[str]:
    """Numeric tokens, including decimals, thousands separators and k shorthand."""
    return {_normalize_number(m.group(0)) for m in _NUMBER_RE.finditer(text)}


def _number_matches(claim: str, evidence: str) -> bool:
    """True if evidence equals claim, or rounds to it at the claim's precision."""
    if claim == evidence:
        return True
    try:
        claimed = float(claim)
        measured = float(evidence)
    except ValueError:
        return False
    if "." in claim:
        places = len(claim.split(".", 1)[1])
        return round(measured, places) == round(claimed, places)
    return round(measured) == claimed


def _words(text: str) -> frozenset[str]:
    """Lower-case context words with paths, code spans and stopwords removed."""
    cleaned = _PATH_RE.sub(" ", text).lower().replace("**", " ")
    return frozenset(
        word
        for word in re.findall(r"[a-z][a-z0-9]*", cleaned)
        if word not in _STOPWORDS
    )


def parse_evidence(text: str) -> list[EvidenceLine]:
    """Split canonical evidence into lines carrying their heading context."""
    lines: list[EvidenceLine] = []
    headings: list[tuple[int, str]] = []
    for number, line in enumerate(text.splitlines(), 1):
        heading = re.match(r"^(#{1,6})\s+(.*)$", line)
        if heading:
            level = len(heading.group(1))
            headings = [(lv, title) for lv, title in headings if lv < level]
            headings.append((level, heading.group(2)))
        context = " ".join(title for _, title in headings)
        visible = _PATH_RE.sub(" ", line).lower()
        lines.append(
            EvidenceLine(
                number=number,
                text=line,
                numbers=frozenset(numbers_in(line)),
                words=_words(context + " " + line),
                lucene_only=bool(_LUCENE_RE.search(visible))
                and not bool(_OURS_RE.search(visible)),
            )
        )
    return lines


def _token_spans(text: str):
    for match in _NUMBER_RE.finditer(text):
        yield _normalize_number(match.group(0)), match.start(), match.end()


def _roles_for_token(text: str, token: str, mentions_lucene: bool) -> frozenset[str]:
    """Attribution roles a token takes in the README row: ours, other, neutral."""
    if not mentions_lucene:
        return frozenset({"neutral"})
    roles: set[str] = set()
    for normalized, start, end in _token_spans(text):
        if normalized != token:
            continue
        before = text[max(0, start - 16) : start].lower()
        after = text[end : end + 16].lower()
        if re.match(r"^\s*\**\s*vs\b", after):
            roles.add("ours")
        elif re.search(r"(?:\blucene'?s?|\bvs)\s*\**\s*$", before):
            roles.add("other")
        else:
            roles.add("neutral")
    return frozenset(roles) if roles else frozenset({"neutral"})


def _role_satisfied(role: str, candidates: list[EvidenceLine]) -> bool:
    if role == "neutral":
        return bool(candidates)
    if role == "ours":
        return any(not line.lucene_only for line in candidates)
    if role == "other":
        return any(line.lucene_only for line in candidates)
    return False


def run_check(readme_text: str, evidence_texts: Sequence[str]) -> CheckReport:
    """Check every headline claim against the canonical evidence texts."""
    block = headline_block(readme_text)
    if not block:
        return CheckReport(0, 0, [], "no '## Headline numbers' section found")

    rows = headline_rows(block)
    if not rows:
        return CheckReport(0, 0, [], "no headline table rows found")

    evidence: list[EvidenceLine] = []
    for text in evidence_texts:
        evidence.extend(parse_evidence(text))

    failures: list[ClaimFailure] = []
    checked = 0
    seen_tokens: set[str] = set()

    for row in rows:
        combined = f"{row.label} {row.value}"
        row_words = _words(row.label)
        mentions_lucene = bool(_LUCENE_RE.search(combined.lower()))
        tokens = sorted((numbers_in(row.label) | numbers_in(row.value)) - IGNORE)
        for token in tokens:
            checked += 1
            seen_tokens.add(token)
            roles = _roles_for_token(combined, token, mentions_lucene)
            candidates = [
                line
                for line in evidence
                if any(_number_matches(token, number) for number in line.numbers)
                and (row_words & line.words)
            ]
            missing_roles = [
                role for role in sorted(roles) if not _role_satisfied(role, candidates)
            ]
            if not candidates:
                reason = (
                    f"no docs/benchmarks/summary.md line has {token} and shares "
                    f"a label word with '{row.label}'"
                )
            elif missing_roles:
                reason = (
                    f"no evidence line satisfies attribution role(s) "
                    f"{', '.join(missing_roles)} for {token}"
                )
            else:
                continue
            failures.append(
                ClaimFailure(
                    row=row.label,
                    token=token,
                    roles=tuple(sorted(roles)),
                    reason=reason,
                )
            )

    return CheckReport(checked, len(seen_tokens), failures)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--verbose", action="store_true")
    parser.add_argument("--readme", type=pathlib.Path, default=README)
    parser.add_argument("--summary", type=pathlib.Path, default=SUMMARY)
    args = parser.parse_args(argv)

    if not args.readme.exists():
        print(f"{args.readme} missing")
        return 1
    if not args.summary.exists():
        print(f"{args.summary} missing")
        return 1

    report = run_check(
        args.readme.read_text(encoding="utf-8"),
        [args.summary.read_text(encoding="utf-8")],
    )
    if report.error:
        print(report.error)
        return 1

    attributed = report.checked - len(report.failures)
    print(
        f"headline numbers checked: {report.checked} ({report.distinct_tokens} distinct)"
    )
    print(f"attributed to docs/benchmarks/summary.md: {attributed}")
    print(f"unattributed: {len(report.failures)}")

    if report.failures:
        print("\nUnattributed numbers (add a measurement or remove the claim):")
        for failure in report.failures:
            roles = ",".join(failure.roles)
            print(f"  {failure.token:>8}  row={failure.row[:60]!r}  roles={roles}")
            print(f"            {failure.reason}")
    elif args.verbose:
        print("\nEvery headline number is attributed to a measured summary line.")

    return 0 if not report.failures else 1


if __name__ == "__main__":
    sys.exit(main())
