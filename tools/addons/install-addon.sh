#!/usr/bin/env bash
# Tokigami: installs or updates one add-on (vocut, roughcut) from its newest tagged release.
# Design: our design notes on installing workflows, 17 Dec 2026, §2.4 and §4. Compiled into the editor
# (crates/engine/src/hyprcut_addons.rs), which writes it to <addons>/install-addon.sh and runs it in
# a terminal the user sees, after they press Enter:
#
#   bash install-addon.sh TOOL REPO ADDONS_DIR
#
# What it does, in order: refuses while a job of TOOL runs; checks git, curl, uv and ffmpeg and
# offers the pacman line for what is missing (pacman asks its own password); finds the newest
# release tag; clones it into ADDONS_DIR/TOOL/releases/TAG; runs the tool's own bin/setup; asks the
# tool's about --json and runs its selftest job when it has one; only then points current at the
# new release and writes installed.json. Old releases stay (a rough cut film room may use one).
# It always ends by writing last-install.json, which the editor watches.
#
# TOKIGAMI_ADDON_TAG installs that tag instead of the newest (the lab's tests).
set -uo pipefail

tool="${1:?tool}"
repo="${2:?repo}"
addons="${3:?addons folder}"
case "$tool" in vocut | roughcut) ;; *) echo "no add-on called $tool" >&2; exit 2 ;; esac
contracts="${TOKIGAMI_CONTRACTS:-1}"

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
if [ -n "${TOKIGAMI_ADDON_TAG:-}" ]; then
  tag="$TOKIGAMI_ADDON_TAG"
else
  echo "  Asking $repo for its newest release..."
  tag=$(git ls-remote --tags --refs --sort=-version:refname "$repo" | head -n1 | sed 's#.*refs/tags/##')
fi
[ -n "$tag" ] || fail "no release of $tool found at $repo"
case "$tag" in .* | *[!A-Za-z0-9._-]*) fail "a release with an odd name: $tag" ;; esac
rel="$home/releases/$tag"

if [ "$(readlink "$home/current" 2>/dev/null)" = "releases/$tag" ] && [ -f "$rel/.tokigami-ok" ]; then
  echo "  $tool $tag is installed and current already."
  ok=1
  exit 0
fi

step=download
if [ ! -d "$rel" ]; then
  echo "  Downloading $tool $tag..."
  rm -rf "$rel.part"
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$repo" "$rel.part" || fail "the download of $tool $tag failed"
  mv "$rel.part" "$rel" || fail "could not keep $rel"
fi
commit=$(git -C "$rel" rev-parse --short HEAD 2>/dev/null)
echo "  $tool $tag, commit $commit"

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
# prints the selftest job's arguments, one a line; exit 3 not ready, 4 a contract we do not speak
selftest=$(printf '%s' "$about" | "$py" -c '
import json, sys
tool, contracts, out = sys.argv[1], sys.argv[2].split(","), sys.argv[3]
a = json.load(sys.stdin)
if a.get("tool") != tool: print("it answers as %r" % a.get("tool"), file=sys.stderr); sys.exit(5)
if str(a.get("contract")) not in contracts: print("contract %s, this Tokigami speaks %s" % (a.get("contract"), ",".join(contracts)), file=sys.stderr); sys.exit(4)
if not a.get("ready"):
    for m in a.get("missing") or []: print("needs %s: %s" % (m.get("what"), m.get("fix") or m.get("why")), file=sys.stderr)
    sys.exit(3)
job = (a.get("jobs") or {}).get("selftest")
for arg in (job or {}).get("argv", []): print(arg.replace("{out}", out))
' "$tool" "$contracts" "$out")
case $? in
  0) ;;
  3) fail "$tool says it is not ready (see above)" ;;
  4) fail "$tool $tag speaks a contract this Tokigami does not; update Tokigami" ;;
  *) fail "$tool's answer was not what Tokigami reads" ;;
esac

step=selftest
if [ -n "$selftest" ]; then
  mapfile -t args <<<"$selftest"
  echo "  Self-test: $tool ${args[*]}"
  (cd "$rel" && "$rel/bin/$tool" "${args[@]}") || fail "the self-test of $tool $tag failed: it stays installed but not current"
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
printf '{"tag": %s, "commit": %s, "date": %s, "selftest": %s}\n' "$(json "$tag")" "$(json "$commit")" "$(json "$(date -Iseconds)")" "$(json "$tested")" >"$home/installed.json"
echo "  $tool $tag is current."
ok=1
