#!/usr/bin/env bash
# Build a Tokigami release archive from this source tree, for the machine it runs on.
#
#   packaging/tokigami/build-release.sh OUT_DIR
#
# Writes OUT_DIR/tokigami-<version>-linux-<arch>.tar.gz and adds its line to OUT_DIR/SHA256SUMS.
# <version> is the first "## vX.Y.Z" heading of CHANGELOG.md; <arch> is `uname -m` (x86_64 or
# aarch64). Needs Rust (rustup reads rust-toolchain.toml), pkg-config and the alsa, wayland,
# libxkbcommon and libpulse headers (on Arch they come with the libraries). Installs nothing.
# Set CARGO_TARGET_DIR to reuse a build folder.
set -euo pipefail

OUT=${1:?usage: build-release.sh OUT_DIR}
SRC=$(cd "$(dirname "$0")/../.." && pwd)
VERSION=$(sed -n 's/^## v\([0-9][0-9.]*\).*/\1/p' "$SRC/CHANGELOG.md" 2>/dev/null | head -n1)
[ -n "$VERSION" ] || VERSION=$(sed -n 's/^## v\([0-9][0-9.]*\).*/\1/p' "$SRC/packaging/tokigami/CHANGELOG.md" | head -n1)
[ -n "$VERSION" ] || { echo "build-release: no '## vX.Y.Z' in CHANGELOG.md" >&2; exit 2; }
ARCH=$(uname -m)
NAME="tokigami-$VERSION-linux-$ARCH"
TARGET=${CARGO_TARGET_DIR:-$SRC/target}
APP_ID=com.jespermakes.tokigami

mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
echo "build-release: Tokigami $VERSION for $ARCH"
(cd "$SRC" && cargo build --release --locked -p filmcraft -p filmcraft-cli)

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
D="$STAGE/$NAME"
mkdir -p "$D/bin" "$D/share/applications"
install -m 755 "$TARGET/release/filmcraft" "$TARGET/release/filmcraft-cli" "$D/bin/"
strip "$D/bin/filmcraft" "$D/bin/filmcraft-cli" 2>/dev/null || true
for png in "$SRC"/design/tokigami-logo/icons/png/*-apps-tokigami.png; do
    size=$(basename "$png" | cut -d- -f1)
    mkdir -p "$D/share/icons/hicolor/${size}x${size}/apps"
    cp "$png" "$D/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
done
mkdir -p "$D/share/icons/hicolor/scalable/apps"
cp "$SRC/design/tokigami-logo/icons/tokigami-app.svg" "$D/share/icons/hicolor/scalable/apps/$APP_ID.svg"
cp "$SRC/packaging/tokigami/$APP_ID.desktop" "$D/share/applications/"
mkdir -p "$D/share/mime/packages" && cp "$SRC/packaging/tokigami/$APP_ID.mime.xml" "$D/share/mime/packages/$APP_ID.xml"
for f in LICENSE-MIT LICENSE-APACHE NOTICE README.md CHANGELOG.md; do
    [ -f "$SRC/$f" ] && cp "$SRC/$f" "$D/"
done
echo "$VERSION" > "$D/VERSION"
git -C "$SRC" rev-parse HEAD > "$D/COMMIT" 2>/dev/null || true

said=$("$D/bin/filmcraft" --version 2>/dev/null) || { echo "build-release: the binary does not answer --version" >&2; exit 1; }
[ "$said" = "tokigami $VERSION" ] || { echo "build-release: --version says '$said', CHANGELOG says $VERSION (VERSION in crates/time/src/hyprcut_app.rs)" >&2; exit 1; }

tar -C "$STAGE" -czf "$OUT/$NAME.tar.gz" "$NAME"
cd "$OUT"
touch SHA256SUMS
grep -v " $NAME.tar.gz\$" SHA256SUMS > SHA256SUMS.new || true
sha256sum "$NAME.tar.gz" >> SHA256SUMS.new
sort -k2 SHA256SUMS.new > SHA256SUMS && rm SHA256SUMS.new
echo "build-release: $OUT/$NAME.tar.gz"
grep " $NAME.tar.gz\$" SHA256SUMS
