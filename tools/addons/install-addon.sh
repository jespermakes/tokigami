#!/usr/bin/env bash
# Tokigami: installs or updates one add-on (vocut, roughcut) at the release this editor was
# reviewed with. docs/hyprcut/workflow-install-2026-12-17.md §2.4 and §4. Compiled into the editor
# (crates/engine/src/hyprcut_addons.rs), which writes it to <addons>/install-addon.sh and runs it in
# a terminal the user sees, after they press Enter:
#
#   bash install-addon.sh TOOL REPO ADDONS_DIR [--newest]
#
# What it does, in order: refuses while a job of TOOL runs; checks git, curl, uv and ffmpeg and
# offers the pacman line for what is missing (pacman asks its own password); takes TOOL's pinned
# release from PINS below; clones it into ADDONS_DIR/TOOL/releases/TAG and refuses unless the clone
# is exactly the pinned commit; runs the tool's own bin/setup; asks the tool's about --json and,
# when it has a selftest job, runs `bin/TOOL selftest OUT`; only then points current at the new
# release and writes installed.json. Old releases stay (a rough cut film room may use one).
# It always ends by writing last-install.json, which the editor watches.
#
# --newest (or TOKIGAMI_ADDON_NEWEST=1) installs the newest release tag instead: code nobody
# reviewed for this editor, so it says so, and installed.json records "reviewed": false.
# TOKIGAMI_ADDON_TAG installs that tag, also unreviewed (the lab's tests).
set -uo pipefail

tool="${1:?tool}"
repo="${2:?repo}"
addons="${3:?addons folder}"
newest="${TOKIGAMI_ADDON_NEWEST:-0}"
case "${4:-}" in
  "") ;;
  --newest) newest=1 ;;
  *) echo "unknown option ${4}: the only one is --newest" >&2; exit 2 ;;
esac
case "$tool" in vocut | roughcut) ;; *) echo "no add-on called $tool" >&2; exit 2 ;; esac
contracts="${TOKIGAMI_CONTRACTS:-1}"

# The manifest: the add-on releases reviewed for this editor. One line each: tool, release tag, the
# full commit that tag points at, its repo. A release whose commit is not written here in full is
# not installed (only --newest can). Raise a pin in the same change as the review of that release:
#   git ls-remote REPO 'refs/tags/TAG^{}'   gives the commit an annotated tag points at.
PINS='
vocut     v0.1.0  474d005e3fa46b6002b20521ccc81cef28a4eb99  https://github.com/jespermakes/tokigami-vocut
roughcut  v0.1.0  b0a750625faac26fa05805c29f66be28f8beead1  https://github.com/jespermakes/tokigami-roughcut
'

home="$addons/$tool"
mkdir -p "$home/releases" || exit 1
log="$home/install.log"
exec > >(tee "$log") 2>&1

step=start
tag=""
ok=0
error=""

json() {
  local s=${1//\\/\\\\}
  s=${s//\"/\\\"}
  s=${s//$'\n'/ }
  s=${s//$'\t'/ }
  printf '"%s"' "$s"
}

finish() {
  local code=$?
  [ "$ok" = 1 ] || [ -n "$error" ] || error="stopped at $step (exit $code)"
  {
    printf '{"ok": %s, "tag": %s, "step": %s, "error": %s, "log": %s, "at": %s}\n' \
      "$([ "$ok" = 1 ] && echo true || echo false)" "$(json "$tag")" "$(json "$step")" \
      "$(json "$error")" "$(json "$log")" "$(json "$(date -Iseconds)")"
  } >"$home/last-install.json.part" && mv -f "$home/last-install.json.part" "$home/last-install.json"
  echo
  if [ "$ok" = 1 ]; then
    echo "  Done. Tokigami checks $tool again by itself; you can close this window."
  else
    echo "  The install did not finish: $error"
    echo "  The whole log: $log"
    echo "  Tokigami can hand this to your agent: press the $tool tile again."
  fi
}
trap finish EXIT

fail() {
  error="$*"
  echo
  echo "  x $*"
  exit 1
}

busy() {
  local pid
  [ -f "$home/busy" ] || return 1
  pid=$(head -n1 "$home/busy" 2>/dev/null)
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}

echo "  Tokigami: installing $tool"
echo

step=busy
busy && fail "a $tool job is running. Let it finish, then press update again."

step=packages
missing=()
for p in git curl uv ffmpeg; do
  command -v "$p" >/dev/null 2>&1 || missing+=("$p")
done
if [ "${#missing[@]}" -gt 0 ]; then
  echo "  This machine lacks: ${missing[*]}"
  if command -v pacman >/dev/null 2>&1; then
    echo "  They install with:"
    echo
    echo "      sudo pacman -S --needed ${missing[*]}"
    echo
    read -rp "  Install them now? pacman asks for your password. [y/N] " answer || answer=""
    case "$answer" in
      [yY]*) sudo pacman -S --needed "${missing[@]}" || fail "pacman did not install ${missing[*]}" ;;
      *) fail "needs ${missing[*]} first" ;;
    esac
  else
    fail "needs ${missing[*]}, and this machine has no pacman: install them with your package manager, then install again"
  fi
fi

step=release
export GIT_TERMINAL_PROMPT=0
pin=""
if [ -n "${TOKIGAMI_ADDON_TAG:-}" ]; then
  tag="$TOKIGAMI_ADDON_TAG"
  echo "  Installing $tool $tag as asked (TOKIGAMI_ADDON_TAG): not a release reviewed for this Tokigami."
elif [ "$newest" = 1 ]; then
  echo "  Asking $repo for its newest release (--newest: not reviewed for this Tokigami)..."
  tag=$(git ls-remote --tags --refs --sort=-version:refname "$repo" | head -n1 | sed 's#.*refs/tags/##')
else
  read -r _ tag pin pinrepo < <(printf '%s\n' "$PINS" | awk -v t="$tool" '$1 == t')
  if [ "${#pin}" != 40 ] || [ -n "${pin//[0-9a-f]/}" ]; then
    fail "this Tokigami has no reviewed release of $tool pinned (the pin reads '${pin:-nothing}'); --newest installs its newest release unreviewed, if you trust it"
  fi
  echo "  Installing $tool $tag, the release reviewed for this Tokigami (commit ${pin:0:12})."
  [ "$repo" = "$pinrepo" ] || echo "  From $repo instead of $pinrepo: the commit must still match the pin."
fi
[ -n "$tag" ] || fail "no release of $tool found at $repo"
case "$tag" in .* | *[!A-Za-z0-9._-]*) fail "a release with an odd name: $tag" ;; esac
rel="$home/releases/$tag"

# the commit a release folder holds, in full, or nothing
head_of() { git -C "$1" rev-parse --verify --quiet 'HEAD^{commit}' 2>/dev/null; }

if [ "$(readlink "$home/current" 2>/dev/null)" = "releases/$tag" ] && [ -f "$rel/.tokigami-ok" ] \
  && { [ -z "$pin" ] || [ "$(head_of "$rel")" = "$pin" ]; }; then
  echo "  $tool $tag is installed and current already."
  ok=1
  exit 0
fi

step=download
if [ ! -d "$rel" ]; then
  echo "  Downloading $tool $tag..."
  rm -rf "$rel.part"
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$repo" "$rel.part" || fail "the download of $tool $tag failed"
  if [ -n "$pin" ] && [ "$(head_of "$rel.part")" != "$pin" ]; then
    got=$(head_of "$rel.part")
    rm -rf "$rel.part"
    fail "$tool $tag at $repo is commit ${got:-unknown}, not the reviewed $pin. Nothing was set up. The tag may have been moved: tell the Tokigami maintainers."
  fi
  mv "$rel.part" "$rel" || fail "could not keep $rel"
fi
commit=$(head_of "$rel")
if [ -n "$pin" ] && [ "$commit" != "$pin" ]; then
  fail "$rel holds commit ${commit:-unknown}, not the reviewed $pin. Nothing was set up. Move that folder away and install again."
fi
reviewed=$([ -n "$pin" ] && echo true || echo false)
echo "  $tool $tag, commit ${commit:0:12}$([ -n "$pin" ] && echo ", matches the pin")"

step=setup
export UV_TORCH_BACKEND=cpu
if [ "$tool" = roughcut ]; then
  export VOCUT_SRC="$addons/vocut/current"
  [ -d "$VOCUT_SRC" ] || fail "rough cut needs vo cut installed first"
fi
echo "  Running $tool's own setup (bin/setup)..."
(cd "$rel" && bin/setup) || fail "$tool's own setup failed (see above)"

step=check
echo
echo "  Asking $tool about itself..."
about=$("$rel/bin/$tool" about --json) || fail "$tool about --json did not answer"
py="$rel/.venv/bin/python"
[ -x "$py" ] || py=python3
out="$home/selftest"
rm -rf "$out"
mkdir -p "$out"
# prints "yes" when the tool has a selftest job; exit 3 not ready, 4 a contract we do not speak.
# The job's argv is not run: the self-test always starts the same way, `bin/TOOL selftest OUT`.
selftest=$(printf '%s' "$about" | "$py" -c '
import json, sys
tool, contracts, out = sys.argv[1], sys.argv[2].split(","), sys.argv[3]
a = json.load(sys.stdin)
if a.get("tool") != tool: print("it answers as %r" % a.get("tool"), file=sys.stderr); sys.exit(5)
if str(a.get("contract")) not in contracts: print("contract %s, this Tokigami speaks %s" % (a.get("contract"), ",".join(contracts)), file=sys.stderr); sys.exit(4)
if not a.get("ready"):
    for m in a.get("missing") or []: print("needs %s: %s" % (m.get("what"), m.get("fix") or m.get("why")), file=sys.stderr)
    sys.exit(3)
if (a.get("jobs") or {}).get("selftest"): print("yes")
' "$tool" "$contracts" "$out")
case $? in
  0) ;;
  3) fail "$tool says it is not ready (see above)" ;;
  4) fail "$tool $tag speaks a contract this Tokigami does not; update Tokigami" ;;
  *) fail "$tool's answer was not what Tokigami reads" ;;
esac

step=selftest
if [ "$selftest" = yes ]; then
  echo "  Self-test: $tool selftest $out"
  (cd "$rel" && "$rel/bin/$tool" selftest "$out") || fail "the self-test of $tool $tag failed: it stays installed but not current"
  tested=passed
else
  echo "  $tool $tag has no self-test; its own check said ready."
  tested=none
fi

step=switch
busy && fail "a $tool job started meanwhile; $tag is ready and becomes current on the next update"
touch "$rel/.tokigami-ok"
if ! { ln -sfn "releases/$tag" "$home/current.new" && mv -Tf "$home/current.new" "$home/current"; }; then
  fail "could not make $tag current"
fi
printf '{"tag": %s, "commit": %s, "reviewed": %s, "date": %s, "selftest": %s}\n' "$(json "$tag")" "$(json "$commit")" "$reviewed" \
  "$(json "$(date -Iseconds)")" "$(json "$tested")" >"$home/installed.json"
echo "  $tool $tag is current."
ok=1
