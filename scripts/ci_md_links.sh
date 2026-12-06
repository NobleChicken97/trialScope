#!/bin/sh
# ci_md_links.sh - verify that relative links in Markdown files resolve.
#
# Scope: every *.md file under docs/ plus README.md by default, or the
# directories/files given as arguments. No network: external links (anything
# with a URL scheme, protocol-relative //) and pure anchors (#...) are skipped.
# A relative target is resolved against the directory of the file that
# contains it, after stripping any #fragment or ?query suffix.
#
# Usage: scripts/ci_md_links.sh [PATH...]
# Exit: 0 when every relative link resolves, 1 on any broken link, 2 on a
# missing input path.
#
# This is deliberately a plain grep/sed parser, not a Markdown library: it
# checks the links this repository actually writes, and a false negative is
# caught by review, while a false positive fails loudly and is fixed here.

set -eu
LC_ALL=C
export LC_ALL

roots=${*:-"docs README.md"}

tmp_links=$(mktemp)
tmp_bad=$(mktemp)
# shellcheck disable=SC2064
trap "rm -f '$tmp_links' '$tmp_bad'" EXIT INT TERM HUP

for root in $roots; do
  if [ -d "$root" ]; then
    find "$root" -name '*.md' -type f | sort
  elif [ -f "$root" ]; then
    printf '%s\n' "$root"
  else
    printf 'ci_md_links: no such file or directory: %s\n' "$root" >&2
    exit 2
  fi
done > "$tmp_links.files"

while IFS= read -r f; do
  # One "[text](target)" occurrence per line, reduced to the target.
  grep -oE '\]\([^)]*\)' "$f" 2>/dev/null \
    | sed -e 's/^](//' -e 's/)$//' \
    | while IFS= read -r target; do
        case $target in
          *://* | //* | mailto:* | '#'*) continue ;;
        esac
        # Drop an optional "title" and any fragment/query before checking.
        t=${target%% *}
        t=${t%%#*}
        t=${t%%\?*}
        [ -n "$t" ] || continue
        dir=$(dirname -- "$f")
        if [ ! -e "$dir/$t" ]; then
          printf 'BROKEN %s -> %s\n' "$f" "$target"
        fi
      done
done < "$tmp_links.files" > "$tmp_bad"

checked=$(wc -l < "$tmp_links.files")
if [ -s "$tmp_bad" ]; then
  cat "$tmp_bad"
  printf 'ci_md_links: %s file(s) scanned, broken link(s) above\n' "$checked" >&2
  exit 1
fi

printf 'ci_md_links: OK - %s Markdown file(s) scanned, every relative link resolves\n' "$checked"
