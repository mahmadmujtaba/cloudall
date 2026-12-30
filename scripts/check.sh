#!/usr/bin/env bash
# Run the full static verification suite: formatting, clippy, and rust-analyzer.
# Fails on any error, warning, or rust-analyzer diagnostic.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$("$script_dir/version.sh" --root)"
cd "$root"

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings

ra="$(command -v rust-analyzer || true)"
if [[ -z "$ra" && -x "$HOME/.cargo/bin/rust-analyzer" ]]; then
  ra="$HOME/.cargo/bin/rust-analyzer"
fi
[[ -n "$ra" ]] || {
  echo "error: rust-analyzer not found (install the rust-analyzer rustup component)" >&2
  exit 1
}

diag_file="$(mktemp)"
trap 'rm -f "$diag_file"' EXIT

if ! "$ra" diagnostics . >"$diag_file" 2>&1; then
  cat "$diag_file"
  echo "error: rust-analyzer reported errors" >&2
  exit 1
fi
if grep -qE '^at crate .*: ' "$diag_file"; then
  cat "$diag_file"
  echo "error: rust-analyzer reported warnings or errors" >&2
  exit 1
fi

echo "rust-analyzer: no diagnostics"
