#!/usr/bin/env bash
# Read and validate the project version from the VERSION file.
#
# Usage:
#   scripts/version.sh            -> 0.1.0
#   scripts/version.sh --tag      -> v0.1.0
#   scripts/version.sh --root     -> repository root directory
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(tr -d '[:space:]' < "$root/VERSION")"

if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-.+][0-9A-Za-z.-]+)?$ ]]; then
  echo "error: VERSION is not a valid semantic version: '$version'" >&2
  exit 1
fi

case "${1:-}" in
  "") echo "$version" ;;
  --tag) echo "v$version" ;;
  --root) echo "$root" ;;
  *)
    echo "usage: $0 [--tag|--root]" >&2
    exit 2
    ;;
esac
