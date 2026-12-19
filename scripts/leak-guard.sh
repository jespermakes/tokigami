#!/usr/bin/env bash
# Leak guard: refuse a change that adds a private path (any user's home folder, a mounted drive, a
# network share), a secret, a personal email address or a media file. CI runs it on every pull
# request; run it yourself before you push:
#
#   scripts/leak-guard.sh                      # what this branch adds on top of origin/main
#   scripts/leak-guard.sh --base origin/next   # a branch for next
#   scripts/leak-guard.sh --base B --head H [--exclude REF]... [--text FILE]...
#   scripts/leak-guard.sh --install            # run it before every push (a git pre-push hook)
#
# --install writes .git/hooks/pre-push in this clone (worktrees share it). It never replaces a
# pre-push hook it did not write; move yours aside first, or chain ours from it.
#
# It reads the lines the commits add, the file names and the commit messages, not whole files.
# --exclude REF leaves out commits reachable from REF (upstream FilmCraft in a sync).
# A false hit: add "GLOB RULE  # why" to scripts/leak-guard-allow.txt in the same change.
# Exit 0 clean, 1 hits, 2 git or usage error.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ "${1:-}" = --install ]; then
  hook="$(git rev-parse --git-common-dir)/hooks/pre-push"
  mark="# tokigami leak-guard hook"
  if [ -e "$hook" ] && ! grep -qF "$mark" "$hook"; then
    echo "leak guard: $hook exists and is not ours; not replacing it" >&2; exit 2
  fi
  mkdir -p "$(dirname "$hook")"
  cat > "$hook" <<'HOOK'
#!/usr/bin/env bash
# tokigami leak-guard hook (written by scripts/leak-guard.sh --install)
# For each ref pushed: scan what it adds on top of the remote's copy, or of origin/main.
set -euo pipefail
top="$(git rev-parse --show-toplevel)"
zero=0000000000000000000000000000000000000000
status=0
while read -r _lref lsha _rref rsha; do
  [ "$lsha" = "$zero" ] && continue
  if [ "$rsha" != "$zero" ] && git cat-file -e "$rsha^{commit}" 2>/dev/null; then base="$rsha"; else base=origin/main; fi
  ex=()
  git rev-parse -q --verify refs/remotes/upstream/main >/dev/null && ex=(--exclude refs/remotes/upstream/main)
  "$top/scripts/leak-guard.sh" --base "$base" --head "$lsha" "${ex[@]}" || status=1
done
exit $status
HOOK
  chmod +x "$hook"
  echo "leak guard: installed $hook"
  exit 0
fi
args=("$@")
case " $* " in
  *" --base "*|*" --base="*) ;;
  *) args=(--base origin/main "${args[@]}") ;;
esac
exec python3 "$here/leak_guard.py" "${args[@]}"
