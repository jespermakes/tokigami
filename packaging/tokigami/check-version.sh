#!/usr/bin/env bash
# Check that every place that carries Tokigami's version says the same thing.
#
#   packaging/tokigami/check-version.sh            compare the files below
#   packaging/tokigami/check-version.sh v0.2.0     and the release tag too (the leading v is optional)
#   packaging/tokigami/check-version.sh --cargo    print the version and nothing else
#
# The version itself lives in one place: `version` under [workspace.package] in the root
# Cargo.toml (`cargo xtask version set X.Y.Z` changes it). These must agree with it:
#   - the first "## vX.Y.Z" heading of CHANGELOG.md
#   - VERSION in crates/time/src/hyprcut_app.rs (what `tokigami --version` prints)
#   - pkgver in packaging/tokigami/aur/PKGBUILD ("-" in a pre-release becomes "_" there)
#   - the tag, when one is given. A release candidate is tagged on the commit that becomes the
#     release (docs/releasing.md), so vX.Y.Z-SUFFIX is also right when Cargo.toml says X.Y.Z
# Prints each value and exits 1 if any differs, 2 if one cannot be read.
set -euo pipefail

SRC=$(cd "$(dirname "$0")/../.." && pwd)

cargo_version() {
    awk '
        /^[[:space:]]*\[/ { in_pkg = ($0 ~ /^[[:space:]]*\[workspace\.package\][[:space:]]*$/); next }
        in_pkg && /^[[:space:]]*version[[:space:]]*=/ {
            v = $0; sub(/^[^=]*=[[:space:]]*"/, "", v); sub(/".*$/, "", v); print v; exit
        }' "$SRC/Cargo.toml"
}

if [ "${1:-}" = "--cargo" ]; then
    v=$(cargo_version)
    [ -n "$v" ] || { echo "check-version: no version under [workspace.package] in Cargo.toml" >&2; exit 2; }
    echo "$v"
    exit 0
fi
tag=${1:-}

cargo=$(cargo_version)
changelog=$(sed -n 's/^## v\([0-9][0-9A-Za-z.-]*\).*/\1/p' "$SRC/CHANGELOG.md" 2>/dev/null | head -n1)
app=$(sed -n 's/^pub const VERSION: &str = "\([^"]*\)";.*/\1/p' "$SRC/crates/time/src/hyprcut_app.rs" 2>/dev/null | head -n1)
pkgver=$(sed -n 's/^pkgver=\([^[:space:]#]*\).*/\1/p' "$SRC/packaging/tokigami/aur/PKGBUILD" 2>/dev/null | head -n1)

status=0
row() {  # row LABEL VALUE [WANT]
    local label=$1 value=$2 want=${3:-$cargo}
    if [ -z "$value" ]; then
        printf '  %-44s %-14s MISSING\n' "$label" "-"
        [ "$status" = 1 ] || status=2
    elif [ "$value" = "$want" ]; then
        printf '  %-44s %-14s ok\n' "$label" "$value"
    else
        printf '  %-44s %-14s DIFFERS (want %s)\n' "$label" "$value" "$want"
        status=1
    fi
}

echo "Tokigami version:"
row "Cargo.toml [workspace.package] version" "$cargo" "$cargo"
[ -n "$cargo" ] || { echo "check-version: no version under [workspace.package] in Cargo.toml" >&2; exit 2; }
row "CHANGELOG.md first ## vX.Y.Z heading" "$changelog"
row "crates/time/src/hyprcut_app.rs VERSION" "$app"
row "packaging/tokigami/aur/PKGBUILD pkgver" "$pkgver" "${cargo//-/_}"
if [ -n "$tag" ]; then
    t=${tag#v}
    want=$cargo
    # A candidate of this version: the rest of the tree already carries the final number.
    if [[ "$cargo" != *-* && "$t" =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9A-Za-z.-]+$ && "${t%%-*}" = "$cargo" ]]; then want=$t; fi
    row "tag $tag" "$t" "$want"
fi

case $status in
    0) echo "check-version: all agree on $cargo" ;;
    1) echo "check-version: versions differ; set them all to one version (Cargo.toml is the source)" >&2 ;;
    *) echo "check-version: a version could not be read" >&2 ;;
esac
exit "$status"
