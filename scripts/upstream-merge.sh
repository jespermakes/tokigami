#!/usr/bin/env bash
# Merge FilmCraft (upstream) into the current branch, resolve the files we know, stop on the rest.
#
#   git fetch upstream
#   git switch -c upstream/sync-YYYY-MM-DD origin/next
#   scripts/upstream-merge.sh [--id ID] [REF]        REF defaults to upstream/main
#
# What it does (DEVELOPMENT.md, "Upstream sync"):
#   1. git merge --no-ff --no-commit REF
#   2. "Keep ours" for the files that are Tokigami's own, or that we left out on purpose: everything
#      under .github/ (a file upstream adds there is removed), .coderabbit.yaml,
#      sonar-project.properties, omastore.toml, README.md, CONTRIBUTING.md, ROADMAP.md, SECURITY.md,
#      CHANGELOG.md, CLAUDE.md and AGENTS.md. Ours means: as on this branch, or absent if none.
#   3. AGENTS.md is ours. If upstream changed its own, it prints that diff for the PR: read it and
#      adopt what we want in a normal PR (an RFC for a rule). Nothing there binds us until then.
#   4. It stops if upstream adds an AGENTS.md, CLAUDE.md or GEMINI.md below the root: agents would
#      load it as rules. Delete it (git rm) unless we want it, then git commit.
#   5. Any other conflict: it stops with the list and leaves the merge open. Fix those files,
#      `git add` them and `git commit`. Otherwise it commits the merge.
# The summary (upstream commit, conflicts, how many it resolved) goes in the PR description.
# Exit 0 = merged and committed; 1 = stopped, merge left open; 2 = could not start.
set -euo pipefail

usage() { sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; }

ID=""
REF="upstream/main"
while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --id) ID="${2:?--id needs a value, like #42}"; shift 2 ;;
    -*) echo "upstream-merge: unknown option $1" >&2; exit 2 ;;
    *) REF="$1"; shift ;;
  esac
done

cd "$(git rev-parse --show-toplevel)"

KEEP_OURS_FILES=(.coderabbit.yaml sonar-project.properties omastore.toml README.md CONTRIBUTING.md
  ROADMAP.md SECURITY.md CHANGELOG.md CLAUDE.md AGENTS.md)
KEEP_OURS_DIRS=(.github/)

die() { echo "upstream-merge: $*" >&2; exit 2; }

git rev-parse -q --verify "$REF^{commit}" >/dev/null || die "$REF not found (git fetch upstream first?)"
git symbolic-ref -q HEAD >/dev/null || die "not on a branch"
[ -e "$(git rev-parse --git-path MERGE_HEAD)" ] && die "a merge is already in progress"
[ -z "$(git status --porcelain --untracked-files=no)" ] || die "commit or put away your changes first"

UP_SHA=$(git rev-parse --short=12 "$REF^{commit}")
BRANCH=$(git symbolic-ref --short HEAD)
if git merge-base --is-ancestor "$REF" HEAD; then
  echo "upstream-merge: $REF ($UP_SHA) is already merged into $BRANCH"
  exit 0
fi
NEW=$(git rev-list --count "HEAD..$REF")

echo "upstream-merge: merging $REF ($UP_SHA, $NEW new commits) into $BRANCH"
git merge --no-ff --no-commit "$REF" >/dev/null 2>&1 || true
[ -e "$(git rev-parse --git-path MERGE_HEAD)" ] || die "git merge did not start (see: git merge $REF)"

mapfile -t CONFLICTS < <(git diff --name-only --diff-filter=U)
# Every path the merge changed against our side, conflicted or not.
mapfile -t CHANGED < <({ git diff --name-only --cached HEAD; printf '%s\n' "${CONFLICTS[@]}"; } | sed '/^$/d' | sort -u)

is_keep_ours() {
  local p="$1" f d
  for f in "${KEEP_OURS_FILES[@]}"; do [ "$p" = "$f" ] && return 0; done
  for d in "${KEEP_OURS_DIRS[@]}"; do case "$p" in "$d"*) return 0 ;; esac; done
  return 1
}

in_ours() { git cat-file -e "HEAD:$1" 2>/dev/null; }

RESOLVED=()
for p in "${CHANGED[@]}"; do
  is_keep_ours "$p" || continue
  if in_ours "$p"; then
    git checkout -q HEAD -- "$p"
  else
    git rm -q -f --ignore-unmatch -- "$p" >/dev/null
    rm -f -- "$p"
  fi
  RESOLVED+=("$p")
done

STOP=()
# Upstream's own AGENTS.md: show what changed since the last sync, for a person to read.
BASE=$(git merge-base HEAD "$REF")
RULES_DIFF=$(git diff "$BASE" "$REF" -- AGENTS.md)

# A new instruction file below the root would be loaded by agents as rules.
for p in "${CHANGED[@]}"; do
  case "$p" in
    */AGENTS.md|*/CLAUDE.md|*/GEMINI.md)
      if ! in_ours "$p" && [ -e "$p" ]; then
        STOP+=("$p (upstream added an agent instruction file; git rm it unless we want it)")
      fi ;;
  esac
done

mapfile -t LEFT < <(git diff --name-only --diff-filter=U)
for p in "${LEFT[@]}"; do STOP+=("$p"); done

KNOWN_CONFLICTS=0
for p in "${CONFLICTS[@]}"; do
  [ -z "$p" ] && continue
  if is_keep_ours "$p"; then KNOWN_CONFLICTS=$((KNOWN_CONFLICTS + 1)); fi
done
N_CONFLICTS=0
for p in "${CONFLICTS[@]}"; do [ -n "$p" ] && N_CONFLICTS=$((N_CONFLICTS + 1)); done

SUMMARY="upstream $UP_SHA ($NEW commits), $N_CONFLICTS conflicts: $KNOWN_CONFLICTS known and resolved by the script, $((N_CONFLICTS - KNOWN_CONFLICTS)) other; ${#RESOLVED[@]} paths kept as ours or fixed up"
echo "upstream-merge: $SUMMARY"
if [ "${#RESOLVED[@]}" -gt 0 ]; then
  printf '  resolved: %s\n' "${RESOLVED[@]}"
fi

if [ -n "$RULES_DIFF" ]; then
  echo "upstream-merge: upstream changed its own AGENTS.md. Paste this in the PR and decide what to adopt:"
  printf '%s\n' "$RULES_DIFF"
fi

if [ "${#STOP[@]}" -gt 0 ]; then
  echo "upstream-merge: stopped, fix these by hand, git add them, then git commit:" >&2
  printf '  %s\n' "${STOP[@]}" >&2
  exit 1
fi

SUBJECT="Upstream sync $(date +%F)"
[ -n "$ID" ] && SUBJECT="$ID: $SUBJECT"
git commit -q -m "$SUBJECT" -m "Merge $REF ($UP_SHA) into $BRANCH: $SUMMARY."
echo "upstream-merge: committed $(git rev-parse --short HEAD). Open the PR into next; merge it with a merge commit."
