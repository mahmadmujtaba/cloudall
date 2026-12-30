#!/usr/bin/env bash
# Package release binaries for macOS as a tar.gz (and a DMG when hdiutil exists).
#
# Expects `cargo build --workspace --release --locked` to have been run first.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$("$script_dir/version.sh" --root)"
version="$("$script_dir/version.sh")"
dist="${DIST_DIR:-$root/dist}"
bin_dir="${BIN_DIR:-$root/target/release}"

case "$(uname -m)" in
  arm64 | aarch64) arch="arm64" ;;
  x86_64 | amd64) arch="x86_64" ;;
  *) arch="$(uname -m)" ;;
esac

for binary in cloudalld cloudall; do
  [[ -x "$bin_dir/$binary" ]] || {
    echo "error: $bin_dir/$binary not found; run 'cargo build --workspace --release --locked' first" >&2
    exit 1
  }
done

name="cloudall-$version-macos-$arch"
stage="$dist/$name"
rm -rf "$stage"
install -d "$stage"
install -m 0755 "$bin_dir/cloudalld" "$stage/cloudalld"
install -m 0755 "$bin_dir/cloudall" "$stage/cloudall"
install -m 0644 "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" "$stage/"

tarball="$dist/$name.tar.gz"
tar -C "$dist" -czf "$tarball" "$name"
echo "built $tarball"

if command -v hdiutil >/dev/null 2>&1; then
  dmg="$dist/$name.dmg"
  rm -f "$dmg"
  hdiutil create -quiet -volname "CloudAll $version" \
    -srcfolder "$stage" -ov -format UDZO "$dmg"
  echo "built $dmg"
fi
