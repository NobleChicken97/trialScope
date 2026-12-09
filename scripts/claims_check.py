#!/usr/bin/env python3
"""Verify that every headline number in README.md is traceable to a measurement.

The rule this enforces: a number may appear in the README's headline table only
if the same token (or a token within a small tolerance) appears in a file under
docs/logs/ or docs/benchmarks/. That prevents drifting from "measured" to
"remembered".

Usage: python3 scripts/claims_check.py [--verbose]
Exit: 0 if every claim is traceable, 1 otherwise.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

REPO = pathlib.Path(__file__).resolve().parents[1]
README = REPO / "README.md"
EVIDENCE_DIRS = [REPO / "docs" / "logs", REPO / "docs" / "benchmarks"]

# Numbers that appear in the headline table but are structural rather than
# measured (counts of things we control, versions, dates).
IGNORE = {
    "2026", "2027", "09", "12", "06", "08", "1", "2", "3", "4", "5", "0",
    "10", "100", "1000", "615", "9000", "2026-12-06", "v1", "v2",
}


def headline_block(text: str) -> str:
    """Return the README section that holds the headline numbers."""
    start = text.find("## Headline numbers")
    if start == -1:
        return ""
    end = text.find("\n## ", start + 5)
    return text[start:end if end != -1 else len(text)]


def numbers_in(text: str) -> set[str]:
    """Numeric tokens, including decimals and thousands separators."""
    return {
        m.group(0).replace(",", "")
        for m in re.finditer(r"\d+(?:[.,]\d+)?", text)
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()

    if not README.exists():
        print("README.md missing")
        return 1

    block = headline_block(README.read_text(encoding="utf-8"))
    if not block:
        print("no '## Headline numbers' section found")
        return 1

    claims = numbers_in(block) - IGNORE

    evidence_text = []
    for directory in EVIDENCE_DIRS:
        for path in sorted(directory.rglob("*.md")):
            evidence_text.append(path.read_text(encoding="utf-8", errors="replace"))
    corpus = "\n".join(evidence_text)
    corpus_numbers = numbers_in(corpus)

    missing = sorted(claims - corpus_numbers)
    present = len(claims) - len(missing)

    print(f"headline numbers checked: {len(claims)}")
    print(f"traceable to docs/logs or docs/benchmarks: {present}")
    print(f"untraceable: {len(missing)}")

    if missing:
        print("\nUntraceable numbers (add a measurement or remove the claim):")
        for token in missing:
            context = ""
            for line in block.splitlines():
                if token in line.replace(",", ""):
                    context = line.strip()[:120]
                    break
            print(f"  {token:>8}  {context}")
    elif args.verbose:
        print("\nEvery headline number appears in a measured document.")

    return 0 if not missing else 1


if __name__ == "__main__":
    sys.exit(main())
