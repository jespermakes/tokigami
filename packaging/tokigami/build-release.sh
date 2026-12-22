#!/usr/bin/env bash
# Build a Tokigami release archive from this source tree, for the machine it runs on.
#
#   packaging/tokigami/build-release.sh [--tag vX.Y.Z] [--prebuilt DIR] [--out] OUT_DIR
#
# Writes OUT_DIR/tokigami-<version>-linux-<arch>.tar.gz, copies install.sh beside it and puts the
# lines of both in OUT_DIR/SHA256SUMS (other lines already there are kept, so the two architectures
# can share one OUT_DIR).
#
# <version> is the --tag without its v, or without a --tag `version` under [workspace.package] in
# the root Cargo.toml. They differ only for a release candidate: v0.2.0-rc.1 packs a tree that says
# 0.2.0, and install.sh looks for the archive under the tag's name. check-version.sh runs first and
# stops the build when CHANGELOG.md, crates/time/src/hyprcut_app.rs, the PKGBUILD or the --tag say
# something else. <arch> is `uname -m` (x86_64 or aarch64).
#
# The archive holds the programs as bin/tokigami and bin/tokigami-cli; cargo still builds them as
# filmcraft and filmcraft-cli (the crate names).
#
# --prebuilt DIR (or TOKIGAMI_PREBUILT_DIR=DIR) packs the filmcraft and filmcraft-cli already in DIR
# and does not run cargo: a quick way to try the packaging into a scratch folder. They must be built
# from this tree for this machine; the archive's COMMIT says which commit the tree was on, not the
# binaries.
#
# Without --prebuilt it needs Rust (rustup reads rust-toolchain.toml), pkg-config and the alsa,
# wayland, libxkbcommon and libpulse headers (on Arch they come with the libraries). Installs
# nothing. Set CARGO_TARGET_DIR to reuse a build folder.
set -euo pipefail

usage() { echo "usage: build-release.sh [--tag vX.Y.Z] [--prebuilt DIR] [--out] OUT_DIR" >&2; exit 2; }
OUT="" TAG="" PREBUILT=${TOKIGAMI_PREBUILT_DIR:-}
while [ $# -gt 0 ]; do
    case "$1" in
        --out) OUT=${2:-}; [ -n "$OUT" ] || usage; shift 2 ;;
        --tag) TAG=${2:-}; [ -n "$TAG" ] || usage; shift 2 ;;
        --prebuilt) PREBUILT=${2:-}; [ -n "$PREBUILT" ] || usage; shift 2 ;;
        -h|--help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) usage ;;
        *) [ -z "$OUT" ] || usage; OUT=$1; shift ;;
    esac
done
[ -n "$OUT" ] || usage

HERE=$(cd "$(dirname "$0")" && pwd)
SRC=$(cd "$HERE/../.." && pwd)
VERSION=$("$HERE/check-version.sh" --cargo)
"$HERE/check-version.sh" ${TAG:+"$TAG"} || { echo "build-release: fix the versions first" >&2; exit 1; }
ARCH=$(uname -m)
RELEASE=${TAG:-$VERSION}
RELEASE=${RELEASE#v}   # the name of the release; VERSION is what the programs say
NAME="tokigami-$RELEASE-linux-$ARCH"
APP_ID=com.jespermakes.tokigami

mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
echo "build-release: Tokigami $RELEASE for $ARCH"
if [ -n "$PREBUILT" ]; then
    BINDIR=$(cd "$PREBUILT" && pwd)
    echo "build-release: packing the binaries in $BINDIR (no cargo build)"
else
    (cd "$SRC" && cargo build --release --locked -p filmcraft -p filmcraft-cli)
    BINDIR=${CARGO_TARGET_DIR:-$SRC/target}/release
fi
for b in filmcraft filmcraft-cli; do
    [ -x "$BINDIR/$b" ] || { echo "build-release: no $BINDIR/$b" >&2; exit 1; }
done

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
D="$STAGE/$NAME"
mkdir -p "$D/bin" "$D/share/applications"
install -m 755 "$BINDIR/filmcraft" "$D/bin/tokigami"
install -m 755 "$BINDIR/filmcraft-cli" "$D/bin/tokigami-cli"
strip "$D/bin/tokigami" "$D/bin/tokigami-cli" 2>/dev/null || true
# The old names stay as relative links, for two readers: the editor finds its command line tool as
# filmcraft-cli beside its own executable (crates/ui-egui/src/hyprcut_agent.rs,
# crates/engine/src/hyprcut_workflow.rs), and an install.sh from v0.1.0 or older (also when it is
# used to roll back) starts bin/filmcraft. They go once the editor looks for tokigami-cli (an app
# follow-up) and no supported install.sh reads bin/filmcraft.
ln -s tokigami "$D/bin/filmcraft"
ln -s tokigami-cli "$D/bin/filmcraft-cli"
for png in "$SRC"/design/tokigami-logo/icons/png/*-apps-tokigami.png; do
    size=$(basename "$png" | cut -d- -f1)
    mkdir -p "$D/share/icons/hicolor/${size}x${size}/apps"
    cp "$png" "$D/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
done
mkdir -p "$D/share/icons/hicolor/scalable/apps"
cp "$SRC/design/tokigami-logo/icons/tokigami-app.svg" "$D/share/icons/hicolor/scalable/apps/$APP_ID.svg"
cp "$SRC/packaging/tokigami/$APP_ID.desktop" "$D/share/applications/"
mkdir -p "$D/share/mime/packages" && cp "$SRC/packaging/tokigami/$APP_ID.mime.xml" "$D/share/mime/packages/$APP_ID.xml"
# The licence texts and notices go with every copy: LICENSE-* and NOTICE must be there,
# THIRD_PARTY_NOTICES.md is added when the tree has one.
for f in "$SRC"/LICENSE* "$SRC/NOTICE"; do
    [ -f "$f" ] || { echo "build-release: missing $(basename "$f") in $SRC" >&2; exit 1; }
    cp "$f" "$D/"
done
for f in THIRD_PARTY_NOTICES.md README.md CHANGELOG.md; do
    if [ -f "$SRC/$f" ]; then cp "$SRC/$f" "$D/"; fi
done
echo "$RELEASE" > "$D/VERSION"
git -C "$SRC" rev-parse HEAD > "$D/COMMIT" 2>/dev/null || true

said=$("$D/bin/tokigami" --version 2>/dev/null) || { echo "build-release: the binary does not answer --version" >&2; exit 1; }
[ "$said" = "tokigami $VERSION" ] || { echo "build-release: --version says '$said', Cargo.toml says $VERSION (VERSION in crates/time/src/hyprcut_app.rs, or binaries from another tree)" >&2; exit 1; }

tar -C "$STAGE" -czf "$OUT/$NAME.tar.gz" "$NAME"
# install.sh is published with the archives and listed in SHA256SUMS, so a downloaded copy can be checked.
install -m 644 "$HERE/install.sh" "$OUT/install.sh"
cd "$OUT"
touch SHA256SUMS
grep -v -e " $NAME.tar.gz\$" -e " install.sh\$" SHA256SUMS > SHA256SUMS.new || true
sha256sum "$NAME.tar.gz" install.sh >> SHA256SUMS.new
sort -k2 SHA256SUMS.new > SHA256SUMS && rm SHA256SUMS.new
echo "build-release: $OUT/$NAME.tar.gz"
grep -e " $NAME.tar.gz\$" -e " install.sh\$" SHA256SUMS
