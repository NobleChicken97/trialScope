#!/usr/bin/env bash
# disk_check.sh - storage gate for the TrialScope project (PRD section 4.2).
#
# Runs the same ledger as scripts/disk_report.sh (which owns the category
# table - one source of truth) and gates on its TOTAL_GB:
#   default: exits 1 when total > CI_THRESHOLD_GB (from disk_report.sh)
#   --hard:  exits 1 when total > TOTAL_CAP_GB (from disk_report.sh)
#
# The thresholds are read from scripts/disk_report.sh --machine so there is
# exactly one definition of the cap; this script no longer hardcodes them.
#
# Usage: disk_check.sh [--hard]
#
# Environment is passed through to disk_report.sh: WSL_VHDX, DOCKER_VHDX,
# CARGO_TARGET_DIR (see disk_report.sh for their meaning).

set -eu
LC_ALL=C
export LC_ALL

MODE='ci'
case ${1:-} in
  '') ;;
  --hard)
    MODE='hard'
    ;;
  -h | --help)
    printf 'usage: %s [--hard]\n' "$0"
    exit 0
    ;;
  *)
    printf 'disk_check: unknown argument: %s\n' "$1" >&2
    exit 2
    ;;
esac

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

if ! OUT=$("$SCRIPT_DIR/disk_report.sh" --machine); then
  printf 'disk_check: disk_report.sh failed\n' >&2
  exit 2
fi

TOTAL_GB=$(printf '%s\n' "$OUT" | awk -F= '$1 == "TOTAL_GB" { print $2 }')
CI_GB=$(printf '%s\n' "$OUT" | awk -F= '$1 == "CI_THRESHOLD_GB" { print $2 }')
CAP_GB=$(printf '%s\n' "$OUT" | awk -F= '$1 == "TOTAL_CAP_GB" { print $2 }')

if [ -z "$TOTAL_GB" ] || [ -z "$CI_GB" ] || [ -z "$CAP_GB" ]; then
  printf 'disk_check: could not read TOTAL_GB/CI_THRESHOLD_GB/TOTAL_CAP_GB from disk_report.sh --machine\n' >&2
  exit 2
fi

if [ "$MODE" = 'hard' ]; then
  THRESHOLD_GB=$CAP_GB
  THRESHOLD_NAME='hard cap'
else
  THRESHOLD_GB=$CI_GB
  THRESHOLD_NAME='CI threshold'
fi

if [ "$(awk -v t="$TOTAL_GB" -v l="$THRESHOLD_GB" 'BEGIN { print (t > l) ? "yes" : "no" }')" = yes ]; then
  printf 'FAIL: storage ledger total %s GB exceeds the %s GB %s\n' \
    "$TOTAL_GB" "$THRESHOLD_GB" "$THRESHOLD_NAME"
  exit 1
fi

printf 'PASS: storage ledger total %s GB is within the %s GB %s\n' \
  "$TOTAL_GB" "$THRESHOLD_GB" "$THRESHOLD_NAME"
exit 0
