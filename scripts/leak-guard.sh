#!/usr/bin/env bash
# Leak guard: refuse a change that adds a private path (any user's home folder, a mounted drive, a
# network share), a secret, a personal email address, a media file or a .env file. CI runs it on
# every pull request; run it yourself before you push:
#
#   scripts/leak-guard.sh                      # what this branch adds on top of the default base
#   scripts/leak-guard.sh --base origin/next   # against a branch you name
#   scripts/leak-guard.sh --base B --head H [--exclude REF]... [--text FILE]... [--base-allow FILE]
#   scripts/leak-guard.sh --trusted REF ...    # the allowlist and the guard as they are on REF
#   scripts/leak-guard.sh --manual-base [HEAD] # print the base for a run no PR or push started
#   scripts/leak-guard.sh --fingerprint TEXT   # sha256 for a narrow allowlist line
#   scripts/leak-guard.sh --install            # run it before every push (a git pre-push hook)
#
# The default base: $LEAK_GUARD_BASE if set; else the default branch of the remote
# ($LEAK_GUARD_REMOTE, default origin) as its HEAD ref names it; else <remote>/next if it exists;
# else <remote>/main.
#
# --trusted REF is what CI and scripts/ci_local.sh use: a change cannot widen its own exceptions,
# because the allowlist comes from REF (a new entry needs an exact path and a fingerprint), and so
# does leak_guard.py when REF has one that knows --base-allow.
#
# --manual-base: origin/next, or origin/main when next already holds HEAD (a run on next itself),
# so a run by hand scans all a branch adds and not its last commit alone; HEAD~1 when both hold it.
#
# --install writes .git/hooks/pre-push in this clone (worktrees share it). It never replaces a
# pre-push hook it did not write; move yours aside first, or chain ours from it. If the house
# pre-push hook is there, it already runs this guard, and --install does nothing.
#
# It reads the lines the commits add, the file names and the commit messages, not whole files.
# --exclude REF leaves out commits reachable from REF (upstream FilmCraft in a sync).
# A false hit: add "GLOB RULE sha256:HEX  # why" to scripts/leak-guard-allow.txt in the same change.
# Exit 0 clean, 1 hits, 2 git or usage error.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

default_base() {
  if [ -n "${LEAK_GUARD_BASE:-}" ]; then echo "$LEAK_GUARD_BASE"; return; fi
  local remote="${LEAK_GUARD_REMOTE:-origin}" head
  if head="$(git symbolic-ref -q --short "refs/remotes/$remote/HEAD" 2>/dev/null)"; then
    echo "$head"
  elif git rev-parse -q --verify "refs/remotes/$remote/next" >/dev/null 2>&1; then
    echo "$remote/next"
  else
    echo "$remote/main"
  fi
}

if [ "${1:-}" = --install ]; then
  hook="$(git rev-parse --git-common-dir)/hooks/pre-push"
  mark="# tokigami leak-guard hook"
  house="# tokigami house pre-push (runs scripts/leak_guard.py)"
  if [ -e "$hook" ] && ! grep -qF "$mark" "$hook"; then
    if grep -qxF "$house" "$hook"; then
      echo "leak guard: the house pre-push hook is installed and already runs this guard; nothing to do"
      exit 0
    fi
    echo "leak guard: $hook exists and is not ours; not replacing it" >&2; exit 2
  fi
  mkdir -p "$(dirname "$hook")"
  cat > "$hook" <<'HOOK'
#!/usr/bin/env bash
# tokigami leak-guard hook (written by scripts/leak-guard.sh --install)
# For each ref pushed: scan what it adds on top of the remote's copy, or else of the default base
# that scripts/leak-guard.sh picks ($LEAK_GUARD_BASE, the remote's default branch, next, main).
set -euo pipefail
top="$(git rev-parse --show-toplevel)"
zero=0000000000000000000000000000000000000000
status=0
while read -r _lref lsha _rref rsha; do
  [ "$lsha" = "$zero" ] && continue
  args=(--head "$lsha")
  if [ "$rsha" != "$zero" ] && git cat-file -e "$rsha^{commit}" 2>/dev/null; then args+=(--base "$rsha"); fi
  git rev-parse -q --verify refs/remotes/upstream/main >/dev/null && args+=(--exclude refs/remotes/upstream/main)
  "$top/scripts/leak-guard.sh" "${args[@]}" || status=1
done
exit $status
HOOK
  chmod +x "$hook"
  echo "leak guard: installed $hook"
  exit 0
fi
if [ "${1:-}" = --manual-base ]; then
  head="$(git rev-parse --verify "${2:-HEAD}^{commit}")"
  for ref in origin/next origin/main; do
    git rev-parse -q --verify "refs/remotes/$ref^{commit}" >/dev/null || continue
    mb="$(git merge-base "refs/remotes/$ref" "$head")" || continue
    if [ "$mb" != "$head" ]; then echo "$ref"; exit 0; fi
  done
  echo "$head~1"
  exit 0
fi

trusted=""
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --trusted) trusted="${2:?--trusted needs a ref}"; shift 2 ;;
    --trusted=*) trusted="${1#*=}"; shift ;;
    *) args+=("$1"); shift ;;
  esac
done
set -- "${args[@]}"
case " $* " in
  *" --base "*|*" --base="*|*" --fingerprint "*|*" --fingerprint="*) ;;
  *) args=(--base "$(default_base)" "${args[@]}") ;;
esac
if [ -z "$trusted" ]; then exec python3 "$here/leak_guard.py" "${args[@]}"; fi

git rev-parse -q --verify "$trusted^{commit}" >/dev/null || { echo "leak guard: no such ref: $trusted" >&2; exit 2; }
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
git show "$trusted:scripts/leak-guard-allow.txt" > "$tmp/allow-base.txt" 2>/dev/null || : > "$tmp/allow-base.txt"
guard="$here/leak_guard.py"
if git show "$trusted:scripts/leak_guard.py" > "$tmp/leak_guard.py" 2>/dev/null \
  && grep -q -- '--base-allow' "$tmp/leak_guard.py"; then
  guard="$tmp/leak_guard.py"
  echo "scanning with the guard as it is on $trusted"
fi
python3 "$guard" --allow "$here/leak-guard-allow.txt" --base-allow "$tmp/allow-base.txt" "${args[@]}"
