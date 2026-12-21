#!/usr/bin/env bash
# Takes FilmCraft's tags and remote out of a Tokigami clone. Older clones fetched FilmCraft into a
# remote called `upstream`, which brought its version tags (v0.1.1 to v0.21.1 and its nightlies) in
# beside ours: `git describe` gave wrong answers and one `git push --tags` would publish them all.
# scripts/upstream-watch.sh no longer needs that remote (it reads FilmCraft from a mirror in your
# cache folder), so this removes it and every version tag our GitHub repo does not have.
#
#   scripts/upstream-clean-clone.sh          show what it would do
#   scripts/upstream-clean-clone.sh --apply  do it
set -euo pipefail
ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
cd "$ROOT"
apply=${1:-}
ours=""
for r in $(git remote); do
  case "$(git remote get-url "$r")" in
    *jespermakes/tokigami*) ours=$r ;;
    *storytold/filmcraft*)
      echo "remote $r points at FilmCraft: remove it"
      [ "$apply" = --apply ] && git remote remove "$r" ;;
  esac
done
[ -n "$ours" ] || { echo "no remote points at jespermakes/tokigami; add it first" >&2; exit 1; }
mapfile -t keep < <(git ls-remote --tags --refs "$ours" | sed 's|.*refs/tags/||' | sort -u)
# Only FilmCraft's kind of tag (v1.2.3, v1.2.3-nightly...): a tag of our own that is not on GitHub
# (a save point such as hyprcut-before-upstream-2026-12-16) stays.
mapfile -t extra < <(comm -23 <(git tag -l 'v[0-9]*' | sort -u) <(printf '%s\n' "${keep[@]}"))
echo "${#extra[@]} tags are not on $ours: delete them locally${extra:+ (${extra[*]:0:5} ...)}"
if [ "$apply" = --apply ]; then
  [ "${#extra[@]}" -gt 0 ] && git tag -d "${extra[@]}" >/dev/null
  # A FilmCraft tag of the same name as one of ours (v0.1.0) is replaced by ours.
  git fetch -q --force --tags "$ours"
  echo "done: $(git tag -l | wc -l) tags left"
else
  echo "run with --apply to do it"
fi
