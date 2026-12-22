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
#   3. checks the download against SHA256SUMS and stops if they differ; with the gh command signed
#      in, it also checks GitHub's record of which build made the file (see below)
#   4. unpacks it beside the releases you have, checks that the libraries both programs need are on
#      this machine (and names the pacman line for the missing ones), tries the new build, and only
#      then points ~/.local/lib/tokigami/current at it
#   5. puts the tokigami command in ~/.local/bin, the icon in ~/.local/share/icons, the launcher
#      entry in ~/.local/share/applications (Omarchy's app launcher, Super+Space, reads it there)
#      and the .tokigami file type in ~/.local/share/mime
# It never runs pacman or sudo itself.
#
# Run it again to update. The release before stays on disk, so an editor that is open keeps working
# and you can go back with --version. Your films and settings (~/.local/share/tokigami) are never touched.
#
# Where the files come from. SHA256SUMS proves the download is the file the release lists, not who
# made the release. Each release's files also carry a build record from GitHub that names the
# workflow run in jespermakes/tokigami that built them. When `gh` is installed and signed in, this
# script checks it (`gh attestation verify FILE --repo jespermakes/tokigami`) and says so; without
# gh it tells you the line to run yourself. Set TOKIGAMI_REQUIRE_ATTESTATION=1 to refuse an install
# whose record cannot be checked.
#
# This script is a release file too: every release has install.sh beside the archives, and its
# line is in that release's SHA256SUMS. To check the copy you have before running it, download
# install.sh and SHA256SUMS from the same release page, then
#     sha256sum -c --ignore-missing SHA256SUMS
#     gh attestation verify install.sh --repo jespermakes/tokigami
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
PACMAN_LINE="sudo pacman -S --needed alsa-lib libpulse wayland libxkbcommon vulkan-icd-loader"
# The repository whose build records count. Only a github.com download has them.
case "$REPO_URL" in
    https://github.com/*) ATTEST_REPO=${TOKIGAMI_ATTEST_REPO:-${REPO_URL#https://github.com/}} ;;
    *) ATTEST_REPO=${TOKIGAMI_ATTEST_REPO:-} ;;
esac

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
# The editor and the command line tool of the release in DIR: bin/tokigami and bin/tokigami-cli,
# or bin/filmcraft and bin/filmcraft-cli in releases up to v0.1.0, which have only those (so
# --version v0.1.0 still installs). Prints nothing when DIR has neither.
editor_in() {
    if [ -x "$1/bin/tokigami" ]; then echo "$1/bin/tokigami"
    elif [ -x "$1/bin/filmcraft" ]; then echo "$1/bin/filmcraft"; fi
}
cli_in() {
    if [ -x "$1/bin/tokigami-cli" ]; then echo "$1/bin/tokigami-cli"
    elif [ -x "$1/bin/filmcraft-cli" ]; then echo "$1/bin/filmcraft-cli"; fi
}
# The libraries the programs in DIR/bin load that this machine does not have, one per line.
missing_libs() {
    command -v ldd >/dev/null 2>&1 || return 0
    local b
    for b in "$(editor_in "$1")" "$(cli_in "$1")"; do
        if [ -n "$b" ]; then ldd "$b" 2>/dev/null || true; fi
    done | awk '/not found/ {print $1}' | sort -u
}
tell_missing() {
    say "these libraries are missing: $(echo "$1" | tr '\n' ' ')"
    say "on Arch or Omarchy: $PACMAN_LINE"
}
# Check GitHub's build record for FILE. Never fails just because gh is missing.
attest() {
    local file=$1 by_hand
    if [ -z "$ATTEST_REPO" ]; then
        return 0
    fi
    by_hand="gh attestation verify $(basename "$file") --repo $ATTEST_REPO"
    if ! command -v gh >/dev/null 2>&1; then
        [ "${TOKIGAMI_REQUIRE_ATTESTATION:-}" = 1 ] && die "TOKIGAMI_REQUIRE_ATTESTATION=1 but the gh command is not installed. Nothing was installed."
        say "build record not checked (no gh command). To check it yourself, with gh signed in: $by_hand"
        return 0
    fi
    local out
    if out=$(gh attestation verify "$file" --repo "$ATTEST_REPO" 2>&1); then
        say "build record ok: made by a workflow run in $ATTEST_REPO"
    else
        [ "${TOKIGAMI_REQUIRE_ATTESTATION:-}" = 1 ] && die "the build record of $(basename "$file") does not check out ($(echo "$out" | head -n1)). Nothing was installed."
        say "build record not checked: $(echo "$out" | head -n1)"
        say "(gh must be signed in, and releases before build records began have none; to retry: $by_hand)"
    fi
}

want=""
mode=install
while [ $# -gt 0 ]; do
    case "$1" in
        --version) want=${2:?--version needs a tag, like v0.1.0}; shift 2 ;;
        --uninstall) mode=uninstall; shift ;;
        -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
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
# The version becomes a folder name that is replaced and removed below: only a plain version passes.
[[ "$want" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] \
    || die "'$want' is not a release version (like v0.1.0 or 0.2.0-rc.1)"
case "$want" in v*) ;; *) want="v$want" ;; esac
version=${want#v}
name="tokigami-$version-linux-$arch"

current=""
[ -L "$LIB/current" ] && current=$(basename "$(readlink "$LIB/current")")
if [ "$current" = "$version" ] && [ -n "$(editor_in "$LIB/releases/$version")" ] \
    && [ -n "$(cli_in "$LIB/releases/$version")" ]; then
    # nothing to download, but the command, icons and launcher entry are written again (step 5):
    # a rerun is how a lost or broken launcher entry is repaired
    say "Tokigami $version is installed and current: nothing to download, repairing the launcher entry"
    R="$LIB/releases/$version"
    missing=$(missing_libs "$R")
    [ -z "$missing" ] || tell_missing "$missing"
else
if [ "$current" = "$version" ]; then
    say "Tokigami $version is installed, but one of its programs is gone: downloading it again"
elif [ -n "$current" ]; then
    say "updating $current to $version"
else
    say "installing Tokigami $version"
fi

# 2 and 3. Download and check.
tmp=$(mktemp -d)
NEW="$LIB/releases/.$version.new"
trap 'rm -rf "$tmp" "$NEW"' EXIT
dl="$REPO_URL/releases/download/$want"
say "downloading $name.tar.gz"
curl -fL --progress-bar -o "$tmp/$name.tar.gz" "$dl/$name.tar.gz" \
    || die "release $want has no build for $arch ($dl/$name.tar.gz)"
curl -fsSL -o "$tmp/SHA256SUMS" "$dl/SHA256SUMS" || die "release $want has no SHA256SUMS: not installing an unchecked download"
grep " $name.tar.gz\$" "$tmp/SHA256SUMS" > "$tmp/want.sum" || die "SHA256SUMS does not list $name.tar.gz"
(cd "$tmp" && sha256sum -c --quiet want.sum) || die "checksum mismatch: the download is not what the release says. Nothing was installed."
say "checksum ok"
attest "$tmp/$name.tar.gz"

# 4. Unpack beside the others, check it can run here, then switch "current" in one step.
mkdir -p "$LIB/releases"
rm -rf "$NEW"
mkdir "$NEW"
tar -xzf "$tmp/$name.tar.gz" -C "$NEW" --strip-components=1
if [ -z "$(editor_in "$NEW")" ] || [ -z "$(cli_in "$NEW")" ]; then
    die "the archive has no bin/tokigami and bin/tokigami-cli. Nothing was installed."
fi
missing=$(missing_libs "$NEW")
if [ -n "$missing" ]; then
    tell_missing "$missing"
    if [ -n "$current" ]; then
        die "add them and run this again. Tokigami $current is still the one that starts."
    fi
    die "add them and run this again. Nothing was installed."
fi
"$(editor_in "$NEW")" --version >/dev/null 2>&1 || die "the new build does not start here (try: tar -xzf $name.tar.gz && $name/bin/tokigami --version). Your old version is still current."
rm -rf "$LIB/releases/$version"
mv "$NEW" "$LIB/releases/$version"
R="$LIB/releases/$version"
ln -sfn "releases/$version" "$LIB/.current.new"
mv -T "$LIB/.current.new" "$LIB/current"
fi

# 5. Command, icon, launcher entry, file type. The command and the link go through current, under
# the names this release has (bin/tokigami, or bin/filmcraft up to v0.1.0); every run writes them
# again, so going back to v0.1.0 and forward again both leave them right.
editor=$(basename "$(editor_in "$R")")
cli=$(basename "$(cli_in "$R")")
mkdir -p "$BIN" "$APPS"
cat > "$BIN/.tokigami.new" <<EOF
#!/bin/sh
# Start Tokigami (written by install.sh; a second run of it updates the program).
exec "$LIB/current/bin/$editor" "\$@"
EOF
chmod +x "$BIN/.tokigami.new" && mv -f "$BIN/.tokigami.new" "$BIN/tokigami"
ln -sfn "$LIB/current/bin/$cli" "$BIN/tokigami-cli"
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

say "done: Tokigami $version"
case ":$PATH:" in
    *":$BIN:"*) say "start it from the app launcher (Super+Space, type tokigami) or run: tokigami" ;;
    *) say "start it from the app launcher (Super+Space, type tokigami) or run: $BIN/tokigami" ;;
esac
