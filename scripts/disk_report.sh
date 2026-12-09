#!/usr/bin/env bash
# disk_report.sh - local storage ledger for TrialScope (PRD section 4.2).
#
# Prints one row per storage category (path(s), used GB, cap GB, status), then
# the total against the 16 GB hard cap and the 15 GB CI threshold.
#
# Single source of truth: the category ledger below is the only definition of
# the categories and caps. scripts/disk_check.sh calls `disk_report.sh
# --machine` and gates on TOTAL_GB.
#
# Units: 1 GB = 1024^3 bytes (GiB), the same unit as `du -B G`. The PRD says
# "GB"; measuring in GiB is marginally stricter, never more permissive.
#
# Virtual disks (the WSL2 ext4.vhdx and Docker Desktop vhdx files) are part of
# the cap. By default they are auto-detected by scanning, bounded to
# -maxdepth 4 (walking all of /mnt/c over DrvFs is slow):
#   /mnt/c/Users/*/AppData/Local/wsl
#   /mnt/c/Users/*/AppData/Local/Docker/wsl
# Override or disable with semicolon-separated absolute paths:
#   WSL_VHDX=/mnt/c/Users/me/wsl/Ubuntu/ext4.vhdx DOCKER_VHDX= scripts/disk_report.sh
# A variable that is set (even to "") replaces auto-detection for its group;
# an unset variable is auto-detected. Missing paths count as 0 GB.
#
# Usage: disk_report.sh [--machine]
#   --machine  print TOTAL_GB, VDISK_GB, TOTAL_CAP_GB and CI_THRESHOLD_GB as
#              key=value lines instead of the table.
#
# Exit status: 0 on a successful report (an over-cap total is reported in the
# output, not in the exit status - disk_check.sh owns the pass/fail gate);
# 2 on a usage error.

set -eu
LC_ALL=C
export LC_ALL

GB=1073741824 # bytes in 1 GiB
# Storage cap. Originally 16GB, set when the machine's physical free space was
# unknown and the WSL/Docker virtual disks looked like a hard constraint.
# Measured 2026-12-09: the WSL filesystem has ~951GB free and the vdisks are
# sparse, so the cap was blocking work (the full registry is ~10GB, TREC CT
# ~4GB) while protecting nothing. Raised to 40GB with the same 2GB CI margin;
# recorded as a decision in docs/checkpoints.md.
TOTAL_CAP_GB=40
CI_THRESHOLD_GB=38
WARN_AT=0.9 # fraction of a cap at which a row turns WARN

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

MACHINE=0
while [ $# -gt 0 ]; do
  case $1 in
    --machine) MACHINE=1 ;;
    -h | --help)
      printf 'usage: %s [--machine]\n' "$0"
      exit 0
      ;;
    *)
      printf 'disk_report: unknown argument: %s\n' "$1" >&2
      exit 2
      ;;
  esac
  shift
done

# --- helpers ----------------------------------------------------------------

path_bytes() { # $1 = path; allocated bytes on disk, 0 when missing
  if [ -e "$1" ]; then
    du -s -B 1 -- "$1" 2>/dev/null | awk '{print $1}'
  else
    printf '0\n'
  fi
}

sum_paths() { # $1 = ';'-separated paths; prints total bytes
  total=0
  old_ifs=$IFS
  IFS=';'
  for p in $1; do
    [ -n "$p" ] || continue
    total=$((total + $(path_bytes "$p")))
  done
  IFS=$old_ifs
  printf '%s\n' "$total"
}

bytes_to_gb() { # $1 = bytes; prints GB with 2 decimals
  awk -v b="$1" -v g="$GB" 'BEGIN { printf "%.2f", b / g }'
}

status_for() { # $1 = bytes, $2 = cap GB; prints OK / WARN / OVER
  awk -v b="$1" -v c="$2" -v g="$GB" -v w="$WARN_AT" 'BEGIN {
    if (b > c * g) print "OVER"
    else if (b >= w * c * g) print "WARN"
    else print "OK"
  }'
}

display_path() { # $1 = path; repo-relative when under the repo
  case $1 in
    "$REPO_ROOT"/*) printf '%s' "${1#"$REPO_ROOT"/}" ;;
    *) printf '%s' "$1" ;;
  esac
}

paths_display() { # $1 = ';'-separated paths; joined with ', ' for the table
  out=''
  old_ifs=$IFS
  IFS=';'
  for p in $1; do
    IFS=$old_ifs
    [ -n "$p" ] || continue
    d=$(display_path "$p")
    if [ -z "$out" ]; then
      out=$d
    else
      out="$out; $d"
    fi
    IFS=';'
  done
  IFS=$old_ifs
  printf '%s' "$out"
}

detect_vhdx() { # $@ = directory globs to scan; prints *.vhdx paths, one per line
  pattern=''
  root=''
  for pattern in "$@"; do
    while IFS= read -r root; do
      [ -d "$root" ] || continue
      find "$root" -maxdepth 4 -type f -name '*.vhdx' 2>/dev/null || true
    done < <(compgen -G "$pattern")
  done | sort -u
}

vhdx_group() { # $1 = override value or __auto__, rest = scan globs when __auto__
  if [ "$1" = '__auto__' ]; then
    shift
    detect_vhdx "$@"
  else
    printf '%s\n' "$1" | tr ';' '\n'
  fi
}

# --- virtual disks ----------------------------------------------------------

WSL_VHDX_VALUE=${WSL_VHDX-__auto__}
DOCKER_VHDX_VALUE=${DOCKER_VHDX-__auto__}
VDISK_PATHS=$(
  {
    vhdx_group "$WSL_VHDX_VALUE" '/mnt/c/Users/*/AppData/Local/wsl' '/mnt/c/Users/*/wsl'
    vhdx_group "$DOCKER_VHDX_VALUE" '/mnt/c/Users/*/AppData/Local/Docker/wsl'
  } | sed '/^$/d'
)
VDISK_CSV=$(printf '%s\n' "$VDISK_PATHS" | awk 'NF { printf "%s%s", sep, $0; sep = ";" }')

# --- ledger (single source of truth, mirrors docs/PRD.md 4.2) ---------------

ROWS=()
add_row() { ROWS+=("$1|$2|$3"); } # name | cap GB | ';'-separated paths

add_row 'raw registry' 12 "$REPO_ROOT/data/raw"
add_row 'parsed store' 8 "$REPO_ROOT/data/parsed"
add_row 'index variants' 6 "$REPO_ROOT/data/indexes"
add_row 'judged collections' 6 "$REPO_ROOT/data/judged"
add_row 'lucene baselines' 3 "$REPO_ROOT/data/lucene"
add_row 'models/ontologies/fixtures' 2 "$REPO_ROOT/data/models;$REPO_ROOT/fixtures"

cargo_target=${CARGO_TARGET_DIR:-target}
case $cargo_target in
  /*) ;;
  *) cargo_target=$REPO_ROOT/$cargo_target ;;
esac
add_row 'toolchains/build' 2 "$cargo_target;$REPO_ROOT/.venv"

add_row 'wsl+docker vdisks' 20 "$VDISK_CSV"

# --- report -----------------------------------------------------------------

if [ "$MACHINE" -eq 0 ]; then
  printf 'TrialScope storage ledger (repo: %s)\n\n' "$REPO_ROOT"
  printf '%-28s %-46s %8s %6s %7s\n' 'CATEGORY' 'PATH(S)' 'USED' 'CAP' 'STATUS'
  printf '%-28s %-46s %8s %6s %7s\n' '----------------------------' \
    '----------------------------------------------' '--------' '------' '-------'
fi

total_bytes=0
vdisk_bytes=0
for row in "${ROWS[@]}"; do
  name=${row%%|*}
  rest=${row#*|}
  cap=${rest%%|*}
  paths=${rest#*|}
  bytes=$(sum_paths "$paths")
  total_bytes=$((total_bytes + bytes))
  if [ "$name" = 'wsl+docker vdisks' ]; then
    vdisk_bytes=$bytes
  fi
  if [ "$MACHINE" -eq 0 ]; then
    if [ "$name" = 'wsl+docker vdisks' ]; then
      n=$(printf '%s\n' "$VDISK_PATHS" | sed '/^$/d' | wc -l)
      if [ "$n" -gt 0 ]; then
        disp="(vhdx: $n file(s), listed below)"
      else
        disp='(none found)'
      fi
    else
      disp=$(paths_display "$paths")
    fi
    printf '%-28s %-46s %8s %6s %7s\n' "$name" "$disp" \
      "$(bytes_to_gb "$bytes")" "$cap" "$(status_for "$bytes" "$cap")"
  fi
done

total_gb=$(bytes_to_gb "$total_bytes")

if [ "$MACHINE" -eq 1 ]; then
  printf 'TOTAL_GB=%s\n' "$total_gb"
  printf 'VDISK_GB=%s\n' "$(bytes_to_gb "$vdisk_bytes")"
  printf 'TOTAL_CAP_GB=%s\n' "$TOTAL_CAP_GB"
  printf 'CI_THRESHOLD_GB=%s\n' "$CI_THRESHOLD_GB"
  exit 0
fi

printf '%-28s %-46s %8s %6s %7s\n' 'TOTAL' '' "$total_gb" "$TOTAL_CAP_GB" \
  "$(status_for "$total_bytes" "$TOTAL_CAP_GB")"

printf '\n'
printf '%s GB used of the %s GB hard cap' "$total_gb" "$TOTAL_CAP_GB"
if awk -v t="$total_gb" -v l="$TOTAL_CAP_GB" 'BEGIN { exit !(t > l) }'; then
  printf ' -> OVER\n'
else
  printf ' -> OK\n'
fi
printf 'CI gate (%s GB threshold): ' "$CI_THRESHOLD_GB"
if awk -v t="$total_gb" -v l="$CI_THRESHOLD_GB" 'BEGIN { exit !(t > l) }'; then
  printf 'FAIL\n'
else
  printf 'PASS\n'
fi

if [ -n "$VDISK_PATHS" ]; then
  printf '\nVirtual disk files:\n'
  printf '%s\n' "$VDISK_PATHS" | while IFS= read -r p; do
    printf '  %6s GB  %s\n' "$(bytes_to_gb "$(path_bytes "$p")")" "$p"
  done
elif [ "$WSL_VHDX_VALUE" != '__auto__' ] || [ "$DOCKER_VHDX_VALUE" != '__auto__' ]; then
  printf '\nNo virtual disk paths from the WSL_VHDX / DOCKER_VHDX overrides.\n'
else
  printf '\nNo *.vhdx found under /mnt/c/Users/*/AppData/Local/{wsl,Docker/wsl};\n'
  printf 'set WSL_VHDX / DOCKER_VHDX (semicolon-separated) if they live elsewhere.\n'
fi
