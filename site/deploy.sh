#!/usr/bin/env bash
# Builds tokigami.org from this checkout and puts it live (Vercel project tokigami-site).
#
#   site/deploy.sh            build, check, deploy to production, then curl every page
#   site/deploy.sh --dry-run  build and check only
#
# Refuses to deploy if the build fails or a page of the map is missing (scripts/check.mjs).
# The Vercel link (project id, no secret): $TOKIGAMI_VERCEL_LINK, else site/.vercel/project.json
# (from `vercel link`), else ~/sites/tokigami.org/.vercel/project.json; the CLI's own login does
# the rest. What goes up is dist/ and vercel.json, nothing else.
set -euo pipefail

SITE=$(cd "$(dirname "$0")" && pwd)
LINK=${TOKIGAMI_VERCEL_LINK:-}
for c in "$SITE/.vercel/project.json" "$HOME/sites/tokigami.org/.vercel/project.json"; do
  [[ -z $LINK && -f $c ]] && LINK=$c
done
DRY=0
[[ ${1:-} == --dry-run ]] && DRY=1

cd "$SITE"
echo "== build ($(git -C "$SITE" rev-parse --short HEAD) on $(git -C "$SITE" branch --show-current))"
if [[ ! -d node_modules ]] || [[ package-lock.json -nt node_modules ]]; then npm ci --no-audit --no-fund; fi
rm -rf dist
if ! npm run build; then
  echo "deploy: the build failed or a check refused it. nothing was deployed." >&2
  exit 1
fi

if (( DRY )); then echo "dry run: built and checked, not deployed."; exit 0; fi

[[ -n $LINK && -f $LINK ]] || { echo "deploy: no Vercel link found (run vercel link in site/, or set TOKIGAMI_VERCEL_LINK)" >&2; exit 1; }
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
cp -r dist/. "$OUT/"
cp vercel.json "$OUT/"
mkdir -p "$OUT/.vercel"
cp "$LINK" "$OUT/.vercel/project.json"

echo "== deploy"
vercel deploy "$OUT" --prod --yes

echo "== live check"
sleep 3
fail=0
for path in / /manual /manual/start /manual/record /vo-cut /rough-cut /agents /tips /videos \
  /install /faq /about /people /philosophy /roadmap /contribute; do
  code=$(curl -s -o /dev/null -w '%{http_code}' "https://tokigami.org$path")
  printf '%s %s\n' "$code" "$path"
  [[ $code == 200 ]] || fail=1
done
code=$(curl -s -o /dev/null -w '%{http_code}' "https://tokigami.org/no-such-page")
printf '%s %s (should be 404)\n' "$code" /no-such-page
[[ $code == 404 ]] || fail=1
(( fail )) && { echo "deploy: live, but a page did not answer as it should." >&2; exit 1; }
echo "live: https://tokigami.org"
