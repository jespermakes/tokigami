#!/usr/bin/env bash
# The required CI checks on this machine, for when GitHub Actions cannot run them (an account
# block, an outage). Same recipe as .github/workflows/tokigami-ci.yml, for this machine's
# architecture only: run it on an x86_64 and on an aarch64 machine to cover both.
#
#   scripts/ci_local.sh                   # what this branch changes on top of origin/next
#   scripts/ci_local.sh --base origin/main
#   scripts/ci_local.sh --all             # the whole workspace, as a push to next or main does
#
# Checks, named like the required ones: fmt (and xtask layers), clippy (ARCH), test (ARCH, plus
# the keyboard tests with the accessibility tree on demand), leak guard, workflows (the policy
# script, a shell lint, and actionlint when it is installed; the record says when it was not).
# The record goes to target/ci-local/<commit>-<arch>.txt: commit, tree, machine, each check and
# its result. Paste it into the PR. It covers this architecture only, and it counts for merging
# into next only while Actions is off (DEVELOPMENT.md, "When CI cannot run").
# Exit 0 when every check passed, 1 otherwise.
set -uo pipefail
base=""
all=0
while [ $# -gt 0 ]; do
  case "$1" in
    --base) base="$2"; shift 2 ;;
    --all) all=1; shift ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "ci_local: unknown argument $1" >&2; exit 2 ;;
  esac
done
top="$(git rev-parse --show-toplevel)" || exit 2
cd "$top" || exit 2
if [ -z "$base" ]; then
  base=origin/next
  git rev-parse -q --verify "$base^{commit}" >/dev/null || base=origin/main
fi
arch="$(uname -m)"
sha="$(git rev-parse HEAD)"
out="target/ci-local/${sha:0:12}-$arch.txt"
mkdir -p target/ci-local
dirty=""
[ -z "$(git status --porcelain --untracked-files=no)" ] || dirty=" (uncommitted changes: this record does not match the commit)"
{
  echo "tokigami ci_local $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "commit $sha$dirty"
  echo "tree   $(git rev-parse 'HEAD^{tree}')"
  echo "base   $base ($(git rev-parse --short "$base" 2>/dev/null || echo unknown))"
  echo "arch   $arch, $(rustc --version 2>/dev/null)"
} > "$out"
status=0
check() {  # check NAME COMMAND...: run, record pass or FAIL with the time it took
  local name="$1"; shift
  local t0=$SECONDS
  echo "== $name: $*"
  if "$@"; then
    printf '%-20s pass  (%ss)\n' "$name" $((SECONDS - t0)) >> "$out"
  else
    printf '%-20s FAIL  (%ss)  %s\n' "$name" $((SECONDS - t0)) "$*" >> "$out"
    status=1
  fi
}
if [ "$all" = 1 ]; then
  members=all
else
  members="$(python3 scripts/ci_select.py --base "$base" --head HEAD)" || members=all
fi
echo "members $members" >> "$out"
case "$members" in
  none) sel=() ;;
  all) sel=(--workspace) ;;
  *) sel=(); for m in $members; do sel+=(-p "$m"); done ;;
esac
check fmt cargo fmt --check
check layers cargo xtask layers
if [ "${#sel[@]}" -gt 0 ]; then
  check "clippy ($arch)" cargo clippy "${sel[@]}" --all-targets --locked -- -D warnings
  check "test ($arch)" env HYPRCUT_ACCESS_TREE=always FILMCRAFT_REQUIRE_GPU="${FILMCRAFT_REQUIRE_GPU:-0}" \
    cargo nextest run "${sel[@]}" --lib --bins --tests --no-fail-fast --locked
  if [ "$members" = all ] || [[ " $members " == *" filmcraft-ui-egui "* ]]; then
    check "keyboard (a11y on demand)" env HYPRCUT_ACCESS_TREE= cargo nextest run -p filmcraft-ui-egui --test it \
      --no-fail-fast --locked -E 'test(/dialog|keyboard|_key|keys|shortcut|focus/)'
  fi
else
  echo "clippy ($arch)        none reached" >> "$out"
  echo "test ($arch)          none reached" >> "$out"
fi
# The allowlist and the guard of the base, as in CI: the branch cannot excuse its own lines.
check "leak guard" scripts/leak-guard.sh --trusted "$base" --base "$base" --head HEAD \
  --exclude 27a5053933d95fa2d1ca2ce350c752cb34b85292
check "workflows policy" python3 scripts/ci_workflow_policy.py .github/workflows
check "shellcheck" shellcheck -S warning scripts/*.sh packaging/tokigami/*.sh
if command -v actionlint >/dev/null; then
  check actionlint actionlint
else
  echo "actionlint           NOT RUN (not installed here)" >> "$out"
fi
echo "result $([ $status = 0 ] && echo pass || echo FAIL)" >> "$out"
echo
cat "$out"
echo "(record: $top/$out)"
exit $status
