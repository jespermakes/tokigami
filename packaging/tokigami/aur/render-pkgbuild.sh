#!/usr/bin/env bash
# Print the PKGBUILD for one release, with its real checksums, from the template beside this script.
#
#   packaging/tokigami/aur/render-pkgbuild.sh [--partial] VERSION SHA256SUMS > PKGBUILD
#
# VERSION is the release's version (0.1.0 or v0.1.0); SHA256SUMS is that release's file. Both
# tokigami-VERSION-linux-x86_64.tar.gz and -aarch64.tar.gz must be listed in it; with --partial a
# missing architecture is left out of arch=() instead (for trying it out, never for the AUR).
# It only writes text: nothing is downloaded, built or submitted.
set -euo pipefail

partial=0
if [ "${1:-}" = "--partial" ]; then partial=1; shift; fi
[ $# -eq 2 ] || { echo "usage: render-pkgbuild.sh [--partial] VERSION SHA256SUMS" >&2; exit 2; }
version=${1#v}
sums=$2
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "render-pkgbuild: '$1' is not a version like 0.1.0" >&2; exit 2; }
[ -r "$sums" ] || { echo "render-pkgbuild: cannot read $sums" >&2; exit 2; }
template="$(cd "$(dirname "$0")" && pwd)/PKGBUILD"

sum_for() {  # the checksum SHA256SUMS lists for ARCH's archive, or nothing
    awk -v f="tokigami-$version-linux-$1.tar.gz" '($2 == f || $2 == "*" f) && $1 ~ /^[0-9a-f]{64}$/ { print $1; exit }' "$sums"
}
x86=$(sum_for x86_64)
arm=$(sum_for aarch64)
arches=()
[ -n "$x86" ] && arches+=("'x86_64'")
[ -n "$arm" ] && arches+=("'aarch64'")
if [ ${#arches[@]} -eq 0 ]; then
    echo "render-pkgbuild: $sums lists no tokigami-$version-linux-*.tar.gz" >&2; exit 1
fi
if [ ${#arches[@]} -lt 2 ] && [ "$partial" = 0 ]; then
    echo "render-pkgbuild: $sums lists only ${arches[*]}; a release needs both (or pass --partial to try it out)" >&2; exit 1
fi

out=$(mktemp)
trap 'rm -f "$out"' EXIT
# pkgver may not hold "-": a pre-release 0.2.0-rc.1 is 0.2.0_rc.1 (the template turns it back).
awk -v pkgver="${version//-/_}" -v x86="$x86" -v arm="$arm" -v arches="${arches[*]}" '
    /^pkgver=/ { print "pkgver=" pkgver; next }
    /^arch=/ { print "arch=(" arches ")"; next }
    /^source_x86_64=/ && x86 == "" { next }
    /^sha256sums_x86_64=/ { if (x86 != "") print "sha256sums_x86_64=(\x27" x86 "\x27)"; next }
    /^source_aarch64=/ && arm == "" { next }
    /^sha256sums_aarch64=/ { if (arm != "") print "sha256sums_aarch64=(\x27" arm "\x27)"; next }
    /^# This file is the template/ { skip = 1 }
    skip && /^# Before submitting/ { skip = 0 }
    skip { next }
    { print }
' "$template" > "$out"
if grep -q '@SHA256_' "$out"; then
    echo "render-pkgbuild: a checksum placeholder is left in the output" >&2; exit 1
fi
cat "$out"
