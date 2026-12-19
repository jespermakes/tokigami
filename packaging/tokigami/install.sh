#!/usr/bin/env bash
# Install or update Tokigami for this user. No sudo, nothing outside your home folder.
#
#   bash install.sh              install the newest release, or update to it
#   bash install.sh --version v0.1.0     install that release instead
#   bash install.sh --uninstall  remove the program (your films and settings stay)
#
# What it does, in order:
#   1. asks GitHub which release is the newest (one small request)
#   2. downloads tokigami-<version>-linux-<arch>.tar.gz and SHA256SUMS from that release
#   3. checks the download against SHA256SUMS and stops if they differ
#   4. unpacks it to ~/.local/lib/tokigami/releases/<version>/ and points "current" at it
#   5. puts the tokigami command in ~/.local/bin, the icon in ~/.local/share/icons and the launcher
#      entry in ~/.local/share/applications (Omarchy's app launcher, Super+Space, reads it there)
#   6. checks that the libraries it needs are on this machine and says which pacman line adds the
#      missing ones. It never runs pacman or sudo itself.
#
# Run it again to update. The release before stays on disk, so an editor that is open keeps working
# and you can go back with --version. Your films and settings (~/.local/share/tokigami) are never touched.
set -euo pipefail
# It never asks anything, so nothing in it reads the keyboard: lines pasted after this one stay for
# the shell to run next, instead of being swallowed by a program in here.
exec </dev/null

REPO_URL=${TOKIGAMI_REPO_URL:-https://github.com/jespermakes/tokigami}
APP_ID=com.jespermakes.tokigami
DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}
LIB="$HOME/.local/lib/tokigami"
BIN="$HOME/.local/bin"
APPS="$DATA_HOME/applications"
ICONS="$DATA_HOME/icons/hicolor"
KEEP=2

say() { printf 'tokigami: %s\n' "$*"; }
die() { printf 'tokigami: %s\n' "$*" >&2; exit 1; }
refresh_menus() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$APPS" 2>/dev/null || true
    fi
    if command -v update-mime-database >/dev/null 2>&1 && [ -d "$DATA_HOME/mime/packages" ]; then
        update-mime-database "$DATA_HOME/mime" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$ICONS" ]; then
        gtk-update-icon-cache -q -t "$ICONS" 2>/dev/null || true
    fi
}

want=""
mode=install
while [ $# -gt 0 ]; do
    case "$1" in
        --version) want=${2:?--version needs a tag, like v0.1.0}; shift 2 ;;
        --uninstall) mode=uninstall; shift ;;
        -h|--help) sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown option $1 (try --help)" ;;
    esac
done

if [ "$(id -u)" = 0 ]; then
    die "run this as yourself, not as root: it installs into your own home folder"
fi

if [ "$mode" = uninstall ]; then
    rm -f "$BIN/tokigami" "$BIN/tokigami-cli" "$APPS/$APP_ID.desktop" "$DATA_HOME/mime/packages/$APP_ID.xml"
    find "$ICONS" -name "$APP_ID.*" -delete 2>/dev/null || true
    rm -rf "$LIB"
    refresh_menus
    say "removed. Your films and settings are still in $DATA_HOME/tokigami; delete that folder too if you want them gone."
    exit 0
fi

[ "$(uname -s)" = Linux ] || die "Tokigami runs on Linux only (this is $(uname -s))"
arch=$(uname -m)
case "$arch" in
    x86_64|aarch64) ;;
    *) die "no Tokigami build for $arch" ;;
esac
for tool in curl tar sha256sum; do
    command -v "$tool" >/dev/null 2>&1 || die "needs $tool (on Arch: sudo pacman -S --needed ${tool/sha256sum/coreutils})"
done

# 1. The newest release: GitHub sends /releases/latest on to /releases/tag/<tag>.
if [ -z "$want" ]; then
    url=$(curl -fsSL -o /dev/null -w '%{url_effective}' "$REPO_URL/releases/latest") \
        || die "could not reach $REPO_URL (offline?)"
    want=${url##*/tag/}
    if [ "$want" = "$url" ] || [ -z "$want" ]; then
        die "no release found at $REPO_URL/releases"
    fi
fi
case "$want" in v*) ;; *) want="v$want" ;; esac
version=${want#v}
name="tokigami-$version-linux-$arch"

current=""
[ -L "$LIB/current" ] && current=$(basename "$(readlink "$LIB/current")")
if [ "$current" = "$version" ] && [ -x "$LIB/releases/$version/bin/filmcraft" ]; then
    # nothing to download, but the command, icons and launcher entry are written again (step 5):
    # a rerun is how a lost or broken launcher entry is repaired
    say "Tokigami $version is installed and current: nothing to download, repairing the launcher entry"
    R="$LIB/releases/$version"
else
if [ -n "$current" ]; then say "updating $current to $version"; else say "installing Tokigami $version"; fi

# 2 and 3. Download and check.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
dl="$REPO_URL/releases/download/$want"
say "downloading $name.tar.gz"
curl -fL --progress-bar -o "$tmp/$name.tar.gz" "$dl/$name.tar.gz" \
    || die "release $want has no build for $arch ($dl/$name.tar.gz)"
curl -fsSL -o "$tmp/SHA256SUMS" "$dl/SHA256SUMS" || die "release $want has no SHA256SUMS: not installing an unchecked download"
grep " $name.tar.gz\$" "$tmp/SHA256SUMS" > "$tmp/want.sum" || die "SHA256SUMS does not list $name.tar.gz"
(cd "$tmp" && sha256sum -c --quiet want.sum) || die "checksum mismatch: the download is not what the release says. Nothing was installed."
say "checksum ok"

# 4. Unpack beside the others, then switch "current" in one step.
mkdir -p "$LIB/releases"
rm -rf "$LIB/releases/.$version.new"
mkdir "$LIB/releases/.$version.new"
tar -xzf "$tmp/$name.tar.gz" -C "$LIB/releases/.$version.new" --strip-components=1
rm -rf "$LIB/releases/$version"
mv "$LIB/releases/.$version.new" "$LIB/releases/$version"
R="$LIB/releases/$version"
"$R/bin/filmcraft" --version >/dev/null 2>&1 || die "the new build does not start here (try: $R/bin/filmcraft --version). Your old version is still current."
ln -sfn "releases/$version" "$LIB/.current.new"
mv -T "$LIB/.current.new" "$LIB/current"
fi

# 5. Command, icon, launcher entry.
mkdir -p "$BIN" "$APPS"
cat > "$BIN/.tokigami.new" <<EOF
#!/bin/sh
# Start Tokigami (written by install.sh; a second run of it updates the program).
exec "$LIB/current/bin/filmcraft" "\$@"
EOF
chmod +x "$BIN/.tokigami.new" && mv -f "$BIN/.tokigami.new" "$BIN/tokigami"
ln -sfn "$LIB/current/bin/filmcraft-cli" "$BIN/tokigami-cli"
if [ -d "$R/share/icons/hicolor" ]; then
    mkdir -p "$ICONS"
    cp -r "$R/share/icons/hicolor/." "$ICONS/"
fi
sed "s|^Exec=.*|Exec=$BIN/tokigami %F|" "$R/share/applications/$APP_ID.desktop" > "$APPS/.$APP_ID.desktop.new"
mv -f "$APPS/.$APP_ID.desktop.new" "$APPS/$APP_ID.desktop"
if [ -f "$R/share/mime/packages/$APP_ID.xml" ]; then  # .tokigami films open in Tokigami
    mkdir -p "$DATA_HOME/mime/packages" && cp "$R/share/mime/packages/$APP_ID.xml" "$DATA_HOME/mime/packages/"
fi
refresh_menus

# Keep the newest $KEEP releases (the running one is never removed: it is current or the one before).
# shellcheck disable=SC2012
ls -1t "$LIB/releases" | tail -n +$((KEEP + 1)) | while read -r old; do
    [ "$old" = "$version" ] || rm -rf "${LIB:?}/releases/$old"
done

# 6. Libraries the program loads. Missing ones are named, with the line that adds them.
if command -v ldd >/dev/null 2>&1; then
    missing=$(ldd "$R/bin/filmcraft" 2>/dev/null | awk '/not found/ {print $1}' | sort -u)
    if [ -n "$missing" ]; then
        say "these libraries are missing: $(echo "$missing" | tr '\n' ' ')"
        say "on Arch or Omarchy: sudo pacman -S --needed alsa-lib libpulse wayland libxkbcommon vulkan-icd-loader"
    fi
fi

say "done: Tokigami $version"
case ":$PATH:" in
    *":$BIN:"*) say "start it from the app launcher (Super+Space, type tokigami) or run: tokigami" ;;
    *) say "start it from the app launcher (Super+Space, type tokigami) or run: $BIN/tokigami" ;;
esac
