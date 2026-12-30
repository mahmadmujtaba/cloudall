#!/usr/bin/env bash
# Build a Debian package from release binaries.
#
# Expects `cargo build --workspace --release --locked` to have been run first.
# Output: dist/cloudall_<version>_<arch>.deb
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$("$script_dir/version.sh" --root)"
version="$("$script_dir/version.sh")"
dist="${DIST_DIR:-$root/dist}"
bin_dir="${BIN_DIR:-$root/target/release}"

arch="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
out="$dist/cloudall_${version}_${arch}.deb"

command -v dpkg-deb >/dev/null 2>&1 || {
  echo "error: dpkg-deb is required (install dpkg)" >&2
  exit 1
}

for binary in cloudalld cloudall; do
  [[ -x "$bin_dir/$binary" ]] || {
    echo "error: $bin_dir/$binary not found; run 'cargo build --workspace --release --locked' first" >&2
    exit 1
  }
done

pkg="$dist/deb-root"
rm -rf "$pkg"
install -d "$pkg/DEBIAN" \
  "$pkg/usr/bin" \
  "$pkg/usr/share/doc/cloudall" \
  "$pkg/usr/lib/systemd/user"

install -m 0755 "$bin_dir/cloudalld" "$pkg/usr/bin/cloudalld"
install -m 0755 "$bin_dir/cloudall" "$pkg/usr/bin/cloudall"
install -m 0644 "$root/packaging/systemd/cloudalld.service" \
  "$pkg/usr/lib/systemd/user/cloudalld.service"
install -m 0644 "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" \
  "$pkg/usr/share/doc/cloudall/"

cat > "$pkg/DEBIAN/control" <<EOF
Package: cloudall
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: CloudAll contributors <noreply@example.com>
Depends: libc6, ca-certificates
Description: Cross-platform bidirectional cloud and network storage synchronization engine
 CloudAll provides a headless sync daemon (cloudalld), a CLI client (cloudall),
 and provider adapters for Google Drive, OneDrive/Microsoft 365, S3-compatible
 storage, SFTP, SMB, WebDAV, and FTP/FTPS.
EOF

dpkg-deb --build --root-owner-group "$pkg" "$out" >/dev/null
rm -rf "$pkg"

echo "built $out"
