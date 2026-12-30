#!/usr/bin/env bash
# Build an RPM package from release binaries.
#
# Expects `cargo build --workspace --release --locked` to have been run first.
# Output: dist/cloudall-<version>-<release>.<arch>.rpm
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$("$script_dir/version.sh" --root)"
version="$("$script_dir/version.sh")"
dist="${DIST_DIR:-$root/dist}"
bin_dir="${BIN_DIR:-$root/target/release}"

command -v rpmbuild >/dev/null 2>&1 || {
  echo "error: rpmbuild is required (install rpm-build or rpm)" >&2
  exit 1
}

for binary in cloudalld cloudall; do
  [[ -x "$bin_dir/$binary" ]] || {
    echo "error: $bin_dir/$binary not found; run 'cargo build --workspace --release --locked' first" >&2
    exit 1
  }
done

# RPM Version cannot contain '-'; split semver pre-release into Release.
rpm_version="$version"
rpm_release="1"
if [[ "$version" == *-* ]]; then
  rpm_version="${version%%-*}"
  rpm_release="${version#*-}"
fi

top="$dist/rpmbuild"
rm -rf "$top"
install -d "$top/BUILD" "$top/RPMS" "$top/SOURCES" "$top/SPECS" "$top/SRPMS"

stage="$top/SOURCES/cloudall-$rpm_version"
install -d "$stage"
install -m 0755 "$bin_dir/cloudalld" "$stage/cloudalld"
install -m 0755 "$bin_dir/cloudall" "$stage/cloudall"
install -m 0644 "$root/packaging/systemd/cloudalld.service" "$stage/cloudalld.service"
install -m 0644 "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" "$stage/"

tar -C "$top/SOURCES" -czf "$top/SOURCES/cloudall-$rpm_version.tar.gz" "cloudall-$rpm_version"
rm -rf "$stage"

build_date="$(LC_ALL=C date '+%a %b %d %Y')"

cat > "$top/SPECS/cloudall.spec" <<EOF
Name: cloudall
Version: $rpm_version
Release: $rpm_release
Summary: Cross-platform bidirectional cloud and network storage synchronization engine
License: MIT
URL: https://github.com/mahmadmujtaba/cloudall
Source0: cloudall-$rpm_version.tar.gz
%global debug_package %{nil}

%description
CloudAll provides a headless sync daemon (cloudalld), a CLI client (cloudall),
and provider adapters for Google Drive, OneDrive/Microsoft 365, S3-compatible
storage, SFTP, SMB, WebDAV, and FTP/FTPS.

%prep
%setup -q

%install
install -d %{buildroot}%{_bindir}
install -d %{buildroot}%{_prefix}/lib/systemd/user
install -d %{buildroot}%{_datadir}/doc/cloudall
install -m 0755 cloudalld %{buildroot}%{_bindir}/cloudalld
install -m 0755 cloudall %{buildroot}%{_bindir}/cloudall
install -m 0644 cloudalld.service %{buildroot}%{_prefix}/lib/systemd/user/cloudalld.service
install -m 0644 LICENSE README.md CHANGELOG.md %{buildroot}%{_datadir}/doc/cloudall/

%files
%defattr(-,root,root,-)
%{_bindir}/cloudalld
%{_bindir}/cloudall
%{_prefix}/lib/systemd/user/cloudalld.service
%{_datadir}/doc/cloudall/LICENSE
%{_datadir}/doc/cloudall/README.md
%{_datadir}/doc/cloudall/CHANGELOG.md

%changelog
* $build_date CloudAll contributors <noreply@example.com> - $rpm_version-$rpm_release
- Release $version
EOF

rpmbuild --define "_topdir $top" -bb "$top/SPECS/cloudall.spec" >/dev/null

rpm_file="$(find "$top/RPMS" -name '*.rpm' -print -quit)"
[[ -n "$rpm_file" ]] || {
  echo "error: rpmbuild did not produce an RPM" >&2
  exit 1
}
mv "$rpm_file" "$dist/"
rm -rf "$top"

echo "built $dist/$(basename "$rpm_file")"
