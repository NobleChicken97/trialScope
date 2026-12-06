#!/bin/sh
# ci_secret_scan.sh - block obvious secrets from entering the repository.
#
# A grep-based scan with an explicit, documented pattern list. It is not a
# replacement for a dedicated scanner (gitleaks et al.) but it has no network
# dependency, no install step and no third-party action, and it runs in the
# same form locally and in CI.
#
# Scanned: text files under the tree. Skipped: VCS metadata, build output,
# dependencies, the local virtualenv, and binary/data payloads (data/ holds
# downloaded registries; the .gitattributes binary list is mirrored here).
#
# Pattern list (extend with care, each entry needs a false-positive story):
#   1. PEM private key headers (RSA/EC/OPENSSH/DSA/PGP)
#   2. AWS access key id (AKIA + 16 uppercase alnum) and secret assignments
#   3. GitHub tokens (ghp_/gho_/ghu_/ghs_/ghr_ and github_pat_)
#   4. Slack tokens (xox[baprs]-)
#   5. Provider-style API keys (sk-...) of realistic length
#   6. JWTs (three base64url segments starting with eyJ)
#   7. Generic "secret = '<long value>'" assignments in code/config
#
# Usage: scripts/ci_secret_scan.sh [PATH...]   (default: the repository root)
# Exit: 0 clean, 1 findings (printed with file:line), 2 usage error.
#
# Allowlist: a line ending in "# ci-secret-scan: allow" is ignored. Use it
# only for a documented fake value, never for a real secret.

set -eu
LC_ALL=C
export LC_ALL

pattern_pem='-----BEGIN (RSA|EC|OPENSSH|DSA|PGP) PRIVATE KEY-----'
pattern_aws='AKIA[0-9A-Z]{16}'
pattern_aws_secret='aws_secret_access_key[[:space:]]*[:=][[:space:]]*[A-Za-z0-9/+]{40}'
pattern_github='gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}'
pattern_slack='xox[baprs]-[0-9A-Za-z-]{10,}'
pattern_sk='sk-[A-Za-z0-9_-]{32,}'
pattern_jwt='eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}'
pattern_assign='(api[_-]?key|secret|token|password|passwd)[[:space:]]*[:=][[:space:]]*['"'"'"][A-Za-z0-9+/=_-]{20,}['"'"'"]'

patterns="$pattern_pem
$pattern_aws
$pattern_aws_secret
$pattern_github
$pattern_slack
$pattern_sk
$pattern_jwt
$pattern_assign"

roots=${*:-.}

# shellcheck disable=SC2086
files=$(find $roots -type f \
  -not -path '*/.git/*' \
  -not -path '*/target/*' \
  -not -path '*/node_modules/*' \
  -not -path '*/.venv/*' \
  -not -path '*/__pycache__/*' \
  -not -path '*/.ruff_cache/*' \
  -not -path '*/.pytest_cache/*' \
  -not -path '*/web/dist/*' \
  -not -path '*/data/*' \
  -not -name '*.zst' \
  -not -name '*.zip' \
  -not -name '*.bin' \
  -not -name '*.idx' \
  -not -name '*.parquet' \
  -not -name '*.gz' \
  -not -name '*.png' \
  -not -name '*.jpg' \
  -not -name '*.pdf' \
  -not -name '*.so' \
  -not -name '*.dylib' \
  -not -name '*.rlib' | sort)

if [ -z "$files" ]; then
  printf 'ci_secret_scan: no files to scan under: %s\n' "$roots" >&2
  exit 2
fi

findings=0
while IFS= read -r p; do
  [ -n "$p" ] || continue
  # -I skips binaries; the allowlist comment is filtered out below.
  hits=$(printf '%s\n' "$files" | xargs grep -nIE -- "$p" 2>/dev/null \
    | grep -v 'ci-secret-scan: allow' || true)
  if [ -n "$hits" ]; then
    printf '%s\n' "$hits"
    findings=$((findings + 1))
  fi
done <<EOF
$patterns
EOF

count=$(printf '%s\n' "$files" | wc -l)
if [ "$findings" -gt 0 ]; then
  printf 'ci_secret_scan: FAIL - %s pattern group(s) matched (see above)\n' "$findings" >&2
  exit 1
fi
printf 'ci_secret_scan: OK - %s file(s) scanned, no secret patterns matched\n' "$count"
