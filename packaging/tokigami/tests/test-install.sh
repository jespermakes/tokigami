#!/usr/bin/env bash
# Test packaging/tokigami/install.sh the way a new user meets it: a fresh temporary HOME, a bare
# PATH, and a local stand-in for GitHub's release pages (fake_github.py beside this script). It
# never touches your own HOME, never opens a window and needs no network.
#
#   bash packaging/tokigami/tests/test-install.sh
#       builds tiny fake release archives itself (shell scripts in place of the programs): runs
#       anywhere in seconds
#   bash packaging/tokigami/tests/test-install.sh --archive-dir DIR
#       uses the real archive for this machine from DIR, as build-release.sh writes it
#       (tokigami-<version>-linux-<arch>.tar.gz and SHA256SUMS)
#   --installer FILE   test another copy of install.sh (default: the one in this tree)
#
# Covers: fresh install, a rerun that repairs the launcher entry or a lost program, update, going back with
# --version, a release from before the rename (only bin/filmcraft*, as v0.1.0) and going back to
# it, a corrupted download, a release without SHA256SUMS, a --version that is not a version,
# missing libraries in either program, the build-record check with and without gh, the
# tokigami-cli link, the launcher entry and .tokigami file type, removal, the install lines of
# the README pasted into a terminal in one go, a release candidate packed by build-release.sh, and
# the archive names in the packaging README. The missing-library cases need a C compiler (cc) and
# are skipped without one. Exits 1 if any check fails.
# shellcheck disable=SC2016  # single-quoted $1, $2: they belong to the generated stand-ins and inner sh -c
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
INSTALL="$ROOT/packaging/tokigami/install.sh"
ARCHIVE_DIR=""
while [ $# -gt 0 ]; do
    case "$1" in
        --archive-dir) ARCHIVE_DIR=$(cd "${2:?--archive-dir needs a folder}" && pwd); shift 2 ;;
        --installer) INSTALL=$(cd "$(dirname "${2:?--installer needs a file}")" && pwd)/$(basename "$2"); shift 2 ;;
        -h|--help) sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "test-install: unknown option $1 (try --help)" >&2; exit 2 ;;
    esac
done
[ -f "$INSTALL" ] || { echo "test-install: no installer at $INSTALL" >&2; exit 2; }

ARCH=$(uname -m)
T=$(mktemp -d)
SERVER=""
cleanup() {
    if [ -n "$SERVER" ]; then kill "$SERVER" 2>/dev/null || true; fi
    rm -rf "$T"
}
trap cleanup EXIT

passed=0 failed=0 skipped=0
ok() { echo "  PASS $*"; passed=$((passed + 1)); }
bad() { echo "  FAIL $*"; failed=$((failed + 1)); }
skip() { echo "  SKIP $*"; skipped=$((skipped + 1)); }
check() {  # check DESCRIPTION COMMAND...: PASS when the command succeeds
    local what=$1; shift
    if "$@"; then ok "$what"; else bad "$what"; fi
}
has() { printf '%s' "$1" | grep -q -- "$2"; }
lacks() { [ ! -e "$1" ] && [ ! -L "$1" ]; }
current_of() { readlink "$1/.local/lib/tokigami/current" 2>/dev/null || true; }

# A bare PATH holding only the tools a plain Arch install has, linked one by one, so a tool of
# ours (or gh) on this machine cannot leak into the test.
SB="$T/path"
mkdir -p "$SB"
for t in bash sh env curl tar gzip sha256sum grep sed awk sort mktemp readlink basename dirname ln mv \
         rm mkdir cp chmod find ls tail head id uname ldd tr cat touch \
         update-desktop-database update-mime-database gtk-update-icon-cache; do
    p=$(command -v "$t" 2>/dev/null || true)
    case "$p" in /*) ln -s "$p" "$SB/$t" ;; esac
done

next_version() {  # next_version VERSION N: the patch number plus N, pre-release dropped
    local core=${1%%-*} a b c
    IFS=. read -r a b c <<<"$core"
    echo "$a.$b.$((c + $2))"
}

# --- the releases -----------------------------------------------------------------------------
REL="$T/rel"
mkdir -p "$REL"
fake_tree() {  # fake_tree DIR VERSION [old]: a release tree whose programs are shell scripts
    # The layout build-release.sh packs: bin/tokigami and bin/tokigami-cli, and bin/filmcraft and
    # bin/filmcraft-cli as relative links to them. With "old", the v0.1.0 layout: only bin/filmcraft*.
    local d=$1 v=$2 editor=tokigami cli=tokigami-cli
    [ "${3:-}" != old ] || { editor=filmcraft; cli=filmcraft-cli; }
    mkdir -p "$d/bin" "$d/share/applications" "$d/share/mime/packages" "$d/share/icons/hicolor/256x256/apps"
    printf '#!/bin/sh\ncase "$1" in --version|-V) echo "tokigami %s" ;; *) echo "a stand-in for the editor" ;; esac\n' "$v" > "$d/bin/$editor"
    printf '#!/bin/sh\ncase "$1" in --version|-V) echo "tokigami-cli %s" ;; *) echo "usage: tokigami-cli COMMAND" ;; esac\n' "$v" > "$d/bin/$cli"
    chmod +x "$d/bin/$editor" "$d/bin/$cli"
    if [ "${3:-}" != old ]; then
        ln -s tokigami "$d/bin/filmcraft"
        ln -s tokigami-cli "$d/bin/filmcraft-cli"
    fi
    cp "$ROOT/packaging/tokigami/com.jespermakes.tokigami.desktop" "$d/share/applications/"
    cp "$ROOT/packaging/tokigami/com.jespermakes.tokigami.mime.xml" "$d/share/mime/packages/com.jespermakes.tokigami.xml"
    cp "$ROOT/design/tokigami-logo/icons/png/256-apps-tokigami.png" "$d/share/icons/hicolor/256x256/apps/com.jespermakes.tokigami.png"
    cp "$ROOT"/LICENSE-* "$ROOT/NOTICE" "$d/"
    echo "$v" > "$d/VERSION"
}
publish() {  # publish VERSION TREE_PARENT: pack TREE_PARENT/tokigami-VERSION-linux-ARCH as release vVERSION
    local v=$1 parent=$2 n="tokigami-$1-linux-$ARCH"
    mkdir -p "$REL/v$v"
    tar -C "$parent" -czf "$REL/v$v/$n.tar.gz" "$n"
    (cd "$REL/v$v" && sha256sum "$n.tar.gz" > SHA256SUMS)
}
derive() {  # derive NEW_VERSION: unpack release v1 as tokigami-NEW_VERSION-..., ready to change and publish
    local d="$T/tree-$1"
    rm -rf "$d" && mkdir -p "$d"
    tar -xzf "$REL/v$v1/tokigami-$v1-linux-$ARCH.tar.gz" -C "$d"
    mv "$d/tokigami-$v1-linux-$ARCH" "$d/tokigami-$1-linux-$ARCH"
    echo "$1" > "$d/tokigami-$1-linux-$ARCH/VERSION"
    echo "$d"
}

echo "== 0. the release archive"
if [ -n "$ARCHIVE_DIR" ]; then
    shopt -s nullglob
    found=("$ARCHIVE_DIR"/tokigami-*-linux-"$ARCH".tar.gz)
    shopt -u nullglob
    [ ${#found[@]} -eq 1 ] || { echo "test-install: want one tokigami-*-linux-$ARCH.tar.gz in $ARCHIVE_DIR, found ${#found[@]}" >&2; exit 2; }
    src=${found[0]}
    v1=$(basename "$src" | sed "s/^tokigami-\(.*\)-linux-$ARCH\.tar\.gz\$/\1/")
    if (cd "$ARCHIVE_DIR" && grep " $(basename "$src")\$" SHA256SUMS | sha256sum -c --quiet -); then
        ok "$(basename "$src") matches $ARCHIVE_DIR/SHA256SUMS"
    else
        bad "$(basename "$src") does not match SHA256SUMS"
    fi
    if [ -f "$ARCHIVE_DIR/install.sh" ]; then
        check "install.sh beside it matches SHA256SUMS" \
            sh -c "cd '$ARCHIVE_DIR' && grep ' install.sh\$' SHA256SUMS | sha256sum -c --quiet -"
    fi
    listing=$(tar -tzf "$src")
    for f in bin/tokigami bin/tokigami-cli bin/filmcraft bin/filmcraft-cli LICENSE-MIT LICENSE-APACHE NOTICE VERSION \
             share/applications/com.jespermakes.tokigami.desktop share/mime/packages/com.jespermakes.tokigami.xml \
             share/icons/hicolor/256x256/apps/com.jespermakes.tokigami.png; do
        check "archive holds $f" has "$listing" "^tokigami-$v1-linux-$ARCH/$f\$"
    done
    # tar -tv lists a link as "l... NAME -> TARGET": the old names must point at the new ones.
    long=$(tar -tvzf "$src")
    check "bin/filmcraft is a link to tokigami" has "$long" "^l.* tokigami-$v1-linux-$ARCH/bin/filmcraft -> tokigami\$"
    check "bin/filmcraft-cli is a link to tokigami-cli" has "$long" "^l.* tokigami-$v1-linux-$ARCH/bin/filmcraft-cli -> tokigami-cli\$"
    check "bin/tokigami is a file, not a link" has "$long" "^-.* tokigami-$v1-linux-$ARCH/bin/tokigami\$"
    if [ -f "$ROOT/THIRD_PARTY_NOTICES.md" ]; then
        check "archive holds THIRD_PARTY_NOTICES.md" has "$listing" "/THIRD_PARTY_NOTICES.md\$"
    fi
    mkdir -p "$REL/v$v1"
    cp "$src" "$REL/v$v1/"
    (cd "$REL/v$v1" && sha256sum "$(basename "$src")" > SHA256SUMS)
else
    v1=1.0.0
    fake_tree "$T/tree-$v1/tokigami-$v1-linux-$ARCH" "$v1"
    publish "$v1" "$T/tree-$v1"
    ok "fake release v$v1 built (stand-in programs)"
fi
v2=$(next_version "$v1" 1)
publish "$v2" "$(derive "$v2")"
vbad=$(next_version "$v1" 2)      # its archive is damaged after the checksum was taken
publish "$vbad" "$(derive "$vbad")"
printf 'x' >> "$REL/v$vbad/tokigami-$vbad-linux-$ARCH.tar.gz"
vnosums=$(next_version "$v1" 3)   # published without SHA256SUMS
publish "$vnosums" "$(derive "$vnosums")"
rm "$REL/v$vnosums/SHA256SUMS"

serve() {  # serve TAG...: (re)start the fake GitHub with these releases published
    if [ -n "$SERVER" ]; then kill "$SERVER" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; fi
    rm -f "$T/port"
    python3 -I "$HERE/fake_github.py" "$REL" "$T/port" "$@" &
    SERVER=$!
    for _ in $(seq 50); do [ -s "$T/port" ] && break; sleep 0.1; done
    [ -s "$T/port" ] || { echo "test-install: the fake GitHub did not start" >&2; exit 2; }
    PORT=$(cat "$T/port")
}
EXTRA=()
run() {  # run HOME [ARGS...]: install.sh in a stranger's shell (EXTRA holds added NAME=value pairs)
    local h=$1; shift
    mkdir -p "$h"
    env -i HOME="$h" PATH="${RUN_PATH:-$SB}" LANG=C.UTF-8 \
        TOKIGAMI_REPO_URL="http://127.0.0.1:$PORT/jespermakes/tokigami" \
        ${EXTRA[@]+"${EXTRA[@]}"} bash "$INSTALL" "$@" 2>&1
}

H="$T/home"
D="$H/.local/share/applications/com.jespermakes.tokigami.desktop"
MIMEPKG="$H/.local/share/mime/packages/com.jespermakes.tokigami.xml"

echo "== 1. fresh install of the newest release (v$v1)"
serve "v$v1"
mkdir -p "$H" && touch "$T/before"
out=$(run "$H") || true
check "current is $v1" [ "$(current_of "$H")" = "releases/$v1" ]
check "tokigami command" [ -x "$H/.local/bin/tokigami" ]
if said=$(env -i HOME="$H" PATH="$SB" "$H/.local/bin/tokigami" --version 2>&1); then
    ok "tokigami --version answers: $(echo "$said" | head -n1)"
else
    bad "tokigami --version: $said"
fi
check "tokigami-cli links to current/bin/tokigami-cli" \
    [ "$(readlink "$H/.local/bin/tokigami-cli")" = "$H/.local/lib/tokigami/current/bin/tokigami-cli" ]
check "tokigami starts current/bin/tokigami" grep -q "/current/bin/tokigami\"" "$H/.local/bin/tokigami"
check "tokigami-cli answers --help" sh -c "env -i HOME='$H' PATH='$SB' '$H/.local/bin/tokigami-cli' --help >/dev/null 2>&1"
check "desktop entry Exec is the absolute command" grep -q "^Exec=$H/.local/bin/tokigami %F\$" "$D"
if command -v desktop-file-validate >/dev/null 2>&1; then
    check "desktop entry validates" desktop-file-validate "$D"
else
    skip "desktop-file-validate is not installed"
fi
check "desktop entry opens .tokigami films" grep -q '^MimeType=.*application/x-tokigami;' "$D"
check ".tokigami file type installed" grep -q 'type="application/x-tokigami"' "$MIMEPKG"
if [ -e "$SB/update-mime-database" ]; then
    check "file type database refreshed" [ -f "$H/.local/share/mime/application/x-tokigami.xml" ]
else
    skip "update-mime-database is not installed"
fi
check "icon" [ -f "$H/.local/share/icons/hicolor/256x256/apps/com.jespermakes.tokigami.png" ]
outside=$(find "$H" -newer "$T/before" -type f | grep -v "^$H/.local/" || true)
check "wrote only under ~/.local" [ -z "$outside" ]
has "$out" "done: Tokigami $v1" || echo "$out" | tail -n 5

echo "== 2. second run, same release: nothing downloaded, a lost launcher entry comes back"
rm -f "$D" "$H/.local/bin/tokigami"
out=$(run "$H") || true
check "no download" has "$out" "nothing to download"
check "current untouched" [ "$(current_of "$H")" = "releases/$v1" ]
check "launcher entry and command repaired" sh -c '[ -f "$1" ] && [ -x "$2" ]' _ "$D" "$H/.local/bin/tokigami"

echo "== 2b. second run, same release, but a program is gone from it: downloaded again"
for gone in tokigami-cli tokigami; do
    rm "$H/.local/lib/tokigami/releases/$v1/bin/$gone"
    rc=0; out=$(run "$H") || rc=$?
    check "without bin/$gone: the run succeeds and says what it did" sh -c '[ "$1" = 0 ] && printf "%s" "$2" | grep -q "downloading it again"' _ "$rc" "$out"
    check "without bin/$gone: the program is back" [ -x "$H/.local/lib/tokigami/releases/$v1/bin/$gone" ]
done
check "current is still $v1" [ "$(current_of "$H")" = "releases/$v1" ]

echo "== 3. a newer release appears: the next run updates"
serve "v$v1" "v$v2" "v$vbad" "v$vnosums"
out=$(run "$H" --version "v$v2") || true
check "updated to $v2" [ "$(current_of "$H")" = "releases/$v2" ]
check "previous release kept" [ -d "$H/.local/lib/tokigami/releases/$v1" ]

echo "== 4. --version goes back"
out=$(run "$H" --version "$v1") || true
check "back on $v1 (tag given without v)" [ "$(current_of "$H")" = "releases/$v1" ]

echo "== 4b. a release from before the rename (only bin/filmcraft*, as v0.1.0) installs, and going back to it works"
vold=0.0.1
fake_tree "$T/tree-$vold/tokigami-$vold-linux-$ARCH" "$vold" old
publish "$vold" "$T/tree-$vold"
serve "v$v1" "v$v2" "v$vbad" "v$vnosums" "v$vold"
HO="$T/home-old"
out=$(run "$HO" --version "v$vold") || true
check "old layout: fresh install" [ "$(current_of "$HO")" = "releases/$vold" ]
check "old layout: tokigami starts current/bin/filmcraft" grep -q "/current/bin/filmcraft\"" "$HO/.local/bin/tokigami"
check "old layout: tokigami --version answers" sh -c "env -i HOME='$HO' PATH='$SB' '$HO/.local/bin/tokigami' --version | grep -q 'tokigami $vold'"
check "old layout: tokigami-cli links to current/bin/filmcraft-cli" \
    [ "$(readlink "$HO/.local/bin/tokigami-cli")" = "$HO/.local/lib/tokigami/current/bin/filmcraft-cli" ]
out=$(run "$H" --version "v$vold") || true
check "rolled back from $v1 to $vold" [ "$(current_of "$H")" = "releases/$vold" ]
check "rolled back: tokigami --version says $vold" sh -c "env -i HOME='$H' PATH='$SB' '$H/.local/bin/tokigami' --version | grep -q 'tokigami $vold'"
check "rolled back: tokigami-cli answers" sh -c "env -i HOME='$H' PATH='$SB' '$H/.local/bin/tokigami-cli' --help >/dev/null 2>&1"
out=$(run "$H" --version "v$v1") || true
check "forward again to $v1" [ "$(current_of "$H")" = "releases/$v1" ]
check "forward again: tokigami starts current/bin/tokigami" grep -q "/current/bin/tokigami\"" "$H/.local/bin/tokigami"
check "forward again: tokigami-cli links to current/bin/tokigami-cli" \
    [ "$(readlink "$H/.local/bin/tokigami-cli")" = "$H/.local/lib/tokigami/current/bin/tokigami-cli" ]

echo "== 5. a corrupted download is refused and changes nothing"
out=$(run "$H" --version "v$vbad") || true
check "checksum mismatch refused" has "$out" "checksum mismatch"
check "current untouched" [ "$(current_of "$H")" = "releases/$v1" ]
check "nothing unpacked" lacks "$H/.local/lib/tokigami/releases/$vbad"

echo "== 6. a release without SHA256SUMS is refused"
out=$(run "$H" --version "v$vnosums") || true
check "unchecked download refused" has "$out" "no SHA256SUMS"
check "current untouched" [ "$(current_of "$H")" = "releases/$v1" ]

echo "== 7. a --version that is not a version is refused before it reaches a folder name"
mkdir -p "$H/.local/lib/keep-me"
for bogus in "../../keep-me" "v1.0" "v$v1/../../../keep-me" "v1.0.0;rm"; do
    out=$(run "$H" --version "$bogus") || true
    check "refused --version $bogus" has "$out" "not a release version"
done
check "nothing outside the releases folder removed" [ -d "$H/.local/lib/keep-me" ]
check "current untouched" [ "$(current_of "$H")" = "releases/$v1" ]

echo "== 8. a library the new build needs is missing"
CC=$(command -v cc || command -v gcc || true)
if [ -n "$CC" ]; then
    # A program linked against a library that is not shipped: ldd reports it "not found".
    mkdir -p "$T/cc"
    echo 'int tokigami_test_missing(void) { return 0; }' > "$T/cc/lib.c"
    echo 'int tokigami_test_missing(void); int main(void) { return tokigami_test_missing(); }' > "$T/cc/main.c"
    "$CC" -shared -fPIC -o "$T/cc/libtokigami-test-missing.so" "$T/cc/lib.c"
    "$CC" -o "$T/cc/needs-missing" "$T/cc/main.c" -L"$T/cc" -ltokigami-test-missing
    vlib1=$(next_version "$v1" 4)    # the editor cannot load
    d=$(derive "$vlib1"); cp "$T/cc/needs-missing" "$d/tokigami-$vlib1-linux-$ARCH/bin/tokigami"; publish "$vlib1" "$d"
    vlib2=$(next_version "$v1" 5)    # the editor loads, the command line tool cannot
    d=$(derive "$vlib2"); cp "$T/cc/needs-missing" "$d/tokigami-$vlib2-linux-$ARCH/bin/tokigami-cli"; publish "$vlib2" "$d"
    serve "v$v1" "v$v2" "v$vlib1" "v$vlib2"

    out=$(run "$H" --version "v$vlib1") || true
    check "names the missing library (editor)" has "$out" "libraries are missing: libtokigami-test-missing.so"
    check "gives the pacman line" has "$out" "sudo pacman -S --needed"
    check "says the old version still starts" has "$out" "Tokigami $v1 is still the one that starts"
    check "current untouched" [ "$(current_of "$H")" = "releases/$v1" ]
    check "the broken release is not left on disk" lacks "$H/.local/lib/tokigami/releases/$vlib1"
    check "no half-unpacked folder left" lacks "$H/.local/lib/tokigami/releases/.$vlib1.new"

    H2="$T/home-lib"
    out=$(run "$H2" --version "v$vlib2") || true
    check "names the missing library (command line tool)" has "$out" "libraries are missing: libtokigami-test-missing.so"
    check "fresh machine: nothing installed" has "$out" "Nothing was installed"
    check "fresh machine: no current" lacks "$H2/.local/lib/tokigami/current"
    check "fresh machine: no command written" lacks "$H2/.local/bin/tokigami"
else
    skip "no C compiler (cc): the missing-library cases need one"
fi

echo "== 9. the build record (gh attestation verify)"
serve "v$v1"
mkdir -p "$T/ghbin"
cat > "$T/ghbin/gh" <<'EOF'
#!/bin/sh
# Stands in for gh: records its arguments, answers as FAKE_GH_RC says.
echo "$*" >> "$GH_LOG"
[ "${FAKE_GH_RC:-0}" = 0 ] || { echo "no attestations found for the file" >&2; exit 1; }
echo "Verification succeeded"
EOF
chmod +x "$T/ghbin/gh"
GH_LOG="$T/gh.log"
EXTRA=(TOKIGAMI_ATTEST_REPO=jespermakes/tokigami)
out=$(run "$T/home-att1") || true
check "without gh: installs anyway" [ "$(current_of "$T/home-att1")" = "releases/$v1" ]
check "without gh: says how to check by hand" has "$out" "gh attestation verify tokigami-$v1-linux-$ARCH.tar.gz --repo jespermakes/tokigami"

EXTRA=(TOKIGAMI_ATTEST_REPO=jespermakes/tokigami GH_LOG="$GH_LOG" FAKE_GH_RC=0)
out=$(RUN_PATH="$T/ghbin:$SB" run "$T/home-att2") || true
check "with gh: build record checked" has "$out" "build record ok"
check "with gh: asked about the downloaded archive" grep -q "^attestation verify .*/tokigami-$v1-linux-$ARCH.tar.gz --repo jespermakes/tokigami\$" "$GH_LOG"
check "with gh: installed" [ "$(current_of "$T/home-att2")" = "releases/$v1" ]

EXTRA=(TOKIGAMI_ATTEST_REPO=jespermakes/tokigami GH_LOG="$GH_LOG" FAKE_GH_RC=1)
out=$(RUN_PATH="$T/ghbin:$SB" run "$T/home-att3") || true
check "record does not check out: still installs by default" [ "$(current_of "$T/home-att3")" = "releases/$v1" ]
check "record does not check out: says so" has "$out" "build record not checked: no attestations found"

EXTRA=(TOKIGAMI_ATTEST_REPO=jespermakes/tokigami GH_LOG="$GH_LOG" FAKE_GH_RC=1 TOKIGAMI_REQUIRE_ATTESTATION=1)
out=$(RUN_PATH="$T/ghbin:$SB" run "$T/home-att4") || true
check "required and does not check out: refused" has "$out" "does not check out"
check "required and does not check out: nothing installed" lacks "$T/home-att4/.local/lib/tokigami/current"

EXTRA=(TOKIGAMI_ATTEST_REPO=jespermakes/tokigami TOKIGAMI_REQUIRE_ATTESTATION=1)
out=$(run "$T/home-att5") || true
check "required without gh: refused" has "$out" "the gh command is not installed"
check "required without gh: nothing installed" lacks "$T/home-att5/.local/lib/tokigami/current"
EXTRA=()

echo "== 10. uninstall"
mkdir -p "$H/.local/share/tokigami" && echo keep > "$H/.local/share/tokigami/settings-marker"
out=$(run "$H" --uninstall) || true
check "names the data folder it keeps" has "$out" "$H/.local/share/tokigami;"
check "program removed" lacks "$H/.local/lib/tokigami"
check "command removed" lacks "$H/.local/bin/tokigami"
check "CLI link removed" lacks "$H/.local/bin/tokigami-cli"
check "launcher entry removed" lacks "$D"
check "file type removed" lacks "$MIMEPKG"
check "films and settings kept" [ -f "$H/.local/share/tokigami/settings-marker" ]

echo "== 11. the README's install lines, pasted into a terminal in one go"
# A terminal without bracketed paste hands the shell the whole paste at once; a program in the
# installer that read the keyboard would eat the lines after it and the install would never run.
lines=$(sed -n '/^## Install$/,$p' "$ROOT/README.md" 2>/dev/null | awk '/^```bash$/ {f=1; next} f && /^```$/ {exit} f')
raw=https://raw.githubusercontent.com/jespermakes/tokigami/main/packaging/tokigami/install.sh
if [ -z "$lines" ] || ! has "$lines" "$raw"; then
    skip "README.md has no install block that fetches $raw"
else
    P="$T/paste-home"
    mkdir -p "$P"
    paste=$(printf '%s\necho PASTE-REACHED-END\n' "$lines" | sed "s#$raw#file://$INSTALL#")
    out=$(cd "$P" && env -i HOME="$P" PATH="$SB" LANG=C.UTF-8 TERM=xterm PS1='$ ' \
        TOKIGAMI_REPO_URL="http://127.0.0.1:$PORT/jespermakes/tokigami" PASTE="$paste" \
        "$(command -v python3)" -I -c '
import os, pty, select, sys, time
pid, fd = pty.fork()
if pid == 0:
    os.execv(os.path.join(os.environ["PATH"].split(":")[0], "bash"), ["bash", "--norc", "--noprofile", "-i"])
out, end = b"", time.time() + 60
def pump(until):
    global out
    while time.time() < end and until not in out:
        if select.select([fd], [], [], 0.2)[0]:
            try:
                out += os.read(fd, 65536)
            except OSError:
                break
pump(b"$ ")
os.write(fd, b"bind \"set enable-bracketed-paste off\"\n"); pump(b"$ ")
os.write(fd, (os.environ["PASTE"] + "\n").encode())   # one write: the whole paste at once
pump(b"\nPASTE-REACHED-END")
os.write(fd, b"\x04")
sys.stdout.write(out.decode(errors="replace"))
' 2>&1) || true
    check "pasted in one go: launcher entry written" [ -f "$P/.local/share/applications/com.jespermakes.tokigami.desktop" ]
    if has "$out" "done: Tokigami" && printf '%s' "$out" | grep -q "^PASTE-REACHED-END"; then
        ok "pasted in one go: the line after the installer still ran"
    else
        bad "a pasted line was swallowed"; printf '%s\n' "$out" | tail -n 15
    fi
fi

echo "== 12. a release candidate: build-release.sh names it from the tag, install.sh finds it under that name"
# docs/releasing.md tags v0.2.0-rc.1 and then v0.2.0 on one commit, so the programs in both say 0.2.0.
PKG="$ROOT/packaging/tokigami"
cargo_v=$(bash "$PKG/check-version.sh" --cargo)
core=${cargo_v%%-*}
case "$cargo_v" in *-*) rc_v=$cargo_v ;; *) rc_v="$cargo_v-rc.1" ;; esac
fake_tree "$T/prebuilt" "$cargo_v" old   # the names cargo gives the programs
if out=$(bash "$PKG/build-release.sh" --tag "v$rc_v" --prebuilt "$T/prebuilt/bin" "$REL/v$rc_v" 2>&1); then
    ok "build-release.sh --tag v$rc_v packs a tree that says $cargo_v"
else
    bad "build-release.sh --tag v$rc_v"; printf '%s\n' "$out" | tail -n 5
fi
check "the archive carries the tag's name" [ -f "$REL/v$rc_v/tokigami-$rc_v-linux-$ARCH.tar.gz" ]
serve "v$v1" "v$rc_v"
HR="$T/home-rc"
out=$(run "$HR" --version "v$rc_v") || true
check "installed under the candidate's name" [ "$(current_of "$HR")" = "releases/$rc_v" ]
check "its program says $cargo_v" sh -c "env -i HOME='$HR' PATH='$SB' '$HR/.local/bin/tokigami' --version | grep -qx 'tokigami $cargo_v'"
check "its VERSION file says $rc_v" grep -qxF "$rc_v" "$HR/.local/lib/tokigami/current/VERSION"
check "check-version.sh accepts the final tag v$cargo_v" sh -c 'bash "$1" "$2" >/dev/null 2>&1' _ "$PKG/check-version.sh" "v$cargo_v"
for wrong in "v$(next_version "$core" 1)-rc.1" "v$(next_version "$core" 1)" "v$core-" "v$core-rc 1" "v${core}rc1"; do
    check "check-version.sh refuses the tag '$wrong'" sh -c '! bash "$1" "$2" >/dev/null 2>&1' _ "$PKG/check-version.sh" "$wrong"
done

echo "== 13. the packaging README names archives the way build-release.sh does"
names=$(grep -oE 'tokigami-[^ `]*\.tar\.gz' "$PKG/README.md" || true)
check "every archive name has -linux-ARCH" sh -c '[ -n "$1" ] && ! printf "%s\n" "$1" | grep -qvE -- "-linux-(x86_64|aarch64|<arch>)\.tar\.gz$"' _ "$names"

echo "== $passed passed, $failed failed, $skipped skipped ($(basename "$INSTALL"), ${ARCHIVE_DIR:-fake archives})"
[ "$failed" = 0 ]
