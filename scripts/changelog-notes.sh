#!/usr/bin/env bash
# Print the CHANGELOG.md section for a given version (used for release notes).
#
# Usage: scripts/changelog-notes.sh 0.1.0
set -euo pipefail

version="${1:-}"
if [[ -z "$version" ]]; then
  echo "usage: $0 <version>" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

notes="$(
  awk -v ver="$version" '
    $0 ~ "^## \\[" ver "\\]" { in_section = 1; next }
    in_section && /^## \[/ { exit }
    in_section && /^\[/ { exit }
    in_section && !started && /^[[:space:]]*$/ { next }
    in_section { started = 1; print }
  ' "$root/CHANGELOG.md" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
)"
if [[ -z "${notes//[[:space:]]/}" ]]; then
  echo "error: no CHANGELOG.md section found for $version" >&2
  exit 1
fi

printf '%s\n' "$notes"
