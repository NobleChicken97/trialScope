"""Segment eligibility criteria text into individual criteria.

The input is the free-text ``eligibility_text`` field of a normalized record
(see ``ingest/schema.py``). The output is an ordered list of
:class:`Segment` values, each carrying the criterion text, its character span
in the source text and the section polarity (inclusion or exclusion).

Sections are detected from header lines ("Inclusion Criteria:", "Key
Exclusion Criteria", "INCLUSION CRITERIA", "**Inclusion Criteria:**", ...).
Inside a section, criteria are split from bullets, numbered items, semicolons
and sentence boundaries. Text with no recognizable structure is kept as a
segment instead of being dropped: every non-whitespace character of the source
is covered by either a segment or a section header line.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

#: Polarity of a criterion that a participant must satisfy.
INCLUSION = "inclusion"
#: Polarity of a criterion that disqualifies a participant.
EXCLUSION = "exclusion"

#: Pieces shorter than this are merged into a neighbour instead of becoming
#: their own criterion (a stray "or", a lone number, a leftover dash).
MIN_PIECE_CHARS = 8

#: A header line: optional decoration ("*", "**", ">"), optional qualifier
#: ("Key", "Main", "Study", ...), the section word, optional "criteria" and
#: trailing words, then a colon or end of line. Applied per line.
_HEADER_PREFIX = re.compile(
    r"""(?ix)
    ^[\s\#\*_>\-–•·▪◦‣]*
    (?:(?:key|main|primary|major|general|study|specific|additional|secondary|other)\s+)*
    (inclusion|exclusion)\b
    (?:\s+(?:criteria|criterion))?
    (?:\s+(?:are|is|were|as\s+follows|below|listed))?
    \s*(?::|$)
    """
)

#: Fallback header form: a line that ends with "Inclusion Criteria:" after
#: other words ("The patient must meet the following Inclusion Criteria:").
_HEADER_SUFFIX = re.compile(r"(?i)\b(inclusion|exclusion)\s+(?:criteria|criterion)\s*:?\s*$")

#: Longest line accepted by the suffix fallback; longer lines are prose.
_HEADER_SUFFIX_MAX_LEN = 100

#: Bullet, numbered ("1.", "2)", "(3)") or lettered ("a.", "b)") item marker.
_MARKER = re.compile(
    r"^[ \t]*(?:"
    r"[\u2022\u00b7\u25aa\u25e6\u25cb\u2023\u2219\u2013\u2014*+\-]"
    r"|\(?\d{1,3}[.)]"
    r"|\(?[A-Za-z][.)](?=[ \t])"
    r")[ \t]+"
)

#: Clause separator used before sentence splitting.
_SEMICOLON = re.compile(r";")

#: Sentence boundary: terminal punctuation, whitespace, then a new sentence.
_SENTENCE_BREAK = re.compile(r"(?<=[.!?])\s+(?=[A-Z0-9(\[])")

#: Tokens whose trailing period does not end a sentence.
_ABBREVIATIONS = frozenset(
    {
        "al.",
        "approx.",
        "ca.",
        "cm.",
        "co.",
        "dr.",
        "e.g.",
        "etc.",
        "fig.",
        "i.e.",
        "inc.",
        "jr.",
        "kg.",
        "ltd.",
        "max.",
        "mg.",
        "min.",
        "ml.",
        "mm.",
        "mo.",
        "mos.",
        "no.",
        "sr.",
        "st.",
        "u.s.",
        "vs.",
        "wk.",
        "wks.",
        "yr.",
        "yrs.",
    }
)


@dataclass(frozen=True)
class Segment:
    """One criterion candidate and where it came from.

    Attributes:
        start: Character offset of the first character in the source text.
        end: Character offset just past the last character.
        text: The criterion text, exactly ``source[start:end]``.
        polarity: :data:`INCLUSION` or :data:`EXCLUSION`, from its section.
    """

    start: int
    end: int
    text: str
    polarity: str


@dataclass(frozen=True)
class _Header:
    """A section header found in the source text."""

    line_start: int
    body_start: int
    polarity: str


def segment(text: str) -> list[Segment]:
    """Split ``text`` into criteria, in source order.

    Returns an empty list for empty or whitespace-only input. When no section
    header is present the whole text is treated as one inclusion section.
    """
    if not text or not text.strip():
        return []
    headers = _find_headers(text)
    if not headers:
        return _split_region(text, 0, len(text), INCLUSION)
    segments: list[Segment] = []
    if headers[0].line_start > 0:
        segments.extend(_split_region(text, 0, headers[0].line_start, INCLUSION))
    for index, header in enumerate(headers):
        end = headers[index + 1].line_start if index + 1 < len(headers) else len(text)
        segments.extend(_split_region(text, header.body_start, end, header.polarity))
    return segments


def _find_headers(text: str) -> list[_Header]:
    """Locate section headers, keeping their spans out of the criteria."""
    headers: list[_Header] = []
    offset = 0
    for raw in text.splitlines(keepends=True):
        line = raw.rstrip("\r\n")
        match = _HEADER_PREFIX.match(line)
        if match:
            polarity = EXCLUSION if match.group(1).casefold() == EXCLUSION else INCLUSION
            body_start = _skip_decorations(text, offset + match.end())
            headers.append(_Header(offset, body_start, polarity))
        elif len(line) <= _HEADER_SUFFIX_MAX_LEN:
            suffix = _HEADER_SUFFIX.search(line)
            if suffix:
                polarity = EXCLUSION if suffix.group(1).casefold() == EXCLUSION else INCLUSION
                headers.append(_Header(offset, offset + len(line), polarity))
        offset += len(raw)
    return headers


def _skip_decorations(text: str, position: int) -> int:
    """Skip markdown-ish decoration right after a header colon ("**", "##")."""
    while position < len(text) and text[position] in "*_# \t":
        position += 1
    return position


def _split_region(text: str, start: int, end: int, polarity: str) -> list[Segment]:
    """Split one section body into criteria."""
    if start >= end or not text[start:end].strip():
        return []
    pieces: list[tuple[int, int]] = []
    for item_start, item_end in _line_items(text, start, end):
        pieces.extend(_split_punctuation(text, item_start, item_end))
    segments: list[Segment] = []
    for piece_start, piece_end in pieces:
        piece_start, piece_end = _trim(text, piece_start, piece_end)
        if piece_start < piece_end:
            segments.append(
                Segment(piece_start, piece_end, text[piece_start:piece_end], polarity)
            )
    return segments


def _line_items(text: str, start: int, end: int) -> list[tuple[int, int]]:
    """Group lines into items: a marker starts one, prose lines continue it."""
    items: list[list[int]] = []
    current: list[int] | None = None
    after_blank = False
    position = start
    for raw in text[start:end].splitlines(keepends=True):
        line = raw.rstrip("\r\n")
        line_start = position
        position += len(raw)
        stripped = line.strip()
        if not stripped:
            after_blank = True
            continue
        marker = _MARKER.match(line)
        if marker:
            current = [line_start + marker.end(), line_start + len(line.rstrip())]
            items.append(current)
        elif current is None:
            begin = line_start + (len(line) - len(line.lstrip()))
            current = [begin, line_start + len(line.rstrip())]
            items.append(current)
        elif _starts_new_item(stripped, text[current[0] : current[1]], after_blank):
            begin = line_start + (len(line) - len(line.lstrip()))
            current = [begin, line_start + len(line.rstrip())]
            items.append(current)
        else:
            current[1] = line_start + len(line.rstrip())
        after_blank = False
    return [(item[0], item[1]) for item in items]


def _starts_new_item(stripped: str, previous: str, after_blank: bool) -> bool:
    """Decide whether an unmarked line begins a new item or continues one."""
    first = stripped[0]
    if first in "([":
        return False
    if first.islower() or first.isdigit():
        return False
    if after_blank:
        return True
    return previous.rstrip().endswith((".", ";", ":", ")", "?"))


def _split_punctuation(text: str, start: int, end: int) -> list[tuple[int, int]]:
    """Split one item on semicolons and sentence boundaries."""
    semicolon_pieces: list[tuple[int, int]] = []
    cursor = start
    for match in _SEMICOLON.finditer(text, start, end):
        semicolon_pieces.append((cursor, match.start()))
        cursor = match.end()
    semicolon_pieces.append((cursor, end))
    sentences: list[tuple[int, int]] = []
    for piece_start, piece_end in semicolon_pieces:
        sentences.extend(_split_sentences(text, piece_start, piece_end))
    return _merge_short(text, sentences)


def _split_sentences(text: str, start: int, end: int) -> list[tuple[int, int]]:
    """Split a span on sentence boundaries, protecting abbreviations."""
    span = text[start:end]
    cuts: list[int] = []
    for match in _SENTENCE_BREAK.finditer(span):
        before = span[: match.start()].rstrip()
        word = before.rsplit(maxsplit=1)[-1] if before else ""
        word = word.lstrip("([{")
        if word.casefold() in _ABBREVIATIONS:
            continue
        if len(word) == 2 and word[0].isalpha() and word[1] == ".":
            continue
        cuts.append(match.start())
    pieces: list[tuple[int, int]] = []
    cursor = 0
    for cut in cuts:
        pieces.append((start + cursor, start + cut))
        cursor = cut
    pieces.append((start + cursor, end))
    return pieces


def _merge_short(text: str, pieces: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """Merge fragments shorter than :data:`MIN_PIECE_CHARS` into a neighbour."""
    merged: list[list[int]] = []
    pending_start: int | None = None
    last_end: int | None = None
    for piece_start, piece_end in pieces:
        start, end = _trim(text, piece_start, piece_end)
        if start >= end:
            continue
        last_end = end
        if end - start < MIN_PIECE_CHARS:
            if merged:
                merged[-1][1] = end
            elif pending_start is None:
                pending_start = start
            continue
        if pending_start is not None:
            start = pending_start
            pending_start = None
        merged.append([start, end])
    if pending_start is not None:
        if merged:
            merged[-1][0] = pending_start
        elif last_end is not None:
            merged.append([pending_start, last_end])
    return [(start, end) for start, end in merged]


def _trim(text: str, start: int, end: int) -> tuple[int, int]:
    """Trim whitespace off both ends of a span."""
    while start < end and text[start].isspace():
        start += 1
    while end > start and text[end - 1].isspace():
        end -= 1
    return start, end
