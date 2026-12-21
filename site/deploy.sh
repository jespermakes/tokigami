#!/usr/bin/env bash
# Builds tokigami.org from this checkout and deploys it (Vercel project tokigami-site).
#
#   site/deploy.sh            build, check, deploy a PREVIEW (never tokigami.org), print its URL
#   site/deploy.sh --prod     build, check, put it live on tokigami.org, then curl every page
#   site/deploy.sh --dry-run  build and check only
#
# --prod refuses unless the checkout is clean and HEAD is origin/main (it fetches first): the site
# is the released one, not whatever branch happens to be checked out. To deploy production from
# anything else (rolling back to an older commit, say), set TOKIGAMI_DEPLOY_OK to the reason:
#
#   TOKIGAMI_DEPLOY_OK="roll back to 1a2b3c4, the install page broke" site/deploy.sh --prod
#
# Every deploy appends one line to site/.deploy-log (gitignored): time, mode, commit, URL and the
# override's reason. The footer of the built site names the commit (TG_COMMIT, Footer.astro).
#
# Refuses to deploy if the build fails or a page of the map is missing (scripts/check.mjs).
# The Vercel link (project id, no secret): $TOKIGAMI_VERCEL_LINK, else site/.vercel/project.json
# (from `vercel link`), else ~/sites/tokigami.org/.vercel/project.json; the CLI's own login does
# the rest. What goes up is dist/ and vercel.json, nothing else.
set -euo pipefail

usage() { sed -n '2,20s/^# \{0,1\}//p' "$0"; }

SITE=$(cd "$(dirname "$0")" && pwd)
MODE=preview
case "${1:-}" in
  "") ;;
  --prod) MODE=prod ;;
  --dry-run) MODE=dry ;;
  -h | --help) usage; exit 0 ;;
  *) echo "deploy: unknown argument $1" >&2; usage >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || { echo "deploy: one argument at most" >&2; exit 2; }

LINK=${TOKIGAMI_VERCEL_LINK:-}
for c in "$SITE/.vercel/project.json" "$HOME/sites/tokigami.org/.vercel/project.json"; do
  [[ -z $LINK && -f $c ]] && LINK=$c
done
REASON=${TOKIGAMI_DEPLOY_OK:-}
LOG="$SITE/.deploy-log"

cd "$SITE"
COMMIT=$(git rev-parse HEAD)
BRANCH=$(git branch --show-current)
DIRTY=$(git status --porcelain)

if [[ $MODE == prod ]]; then
  if [[ -n $REASON ]]; then
    echo "deploy: production checks overridden: $REASON"
  else
    if [[ -n $DIRTY ]]; then
      echo "deploy: the checkout has changes that are not committed; production is built from a clean one:" >&2
      printf '%s\n' "$DIRTY" | head -n 20 >&2
      exit 1
    fi
    git fetch --quiet origin main || { echo "deploy: could not fetch origin main to compare" >&2; exit 1; }
    MAIN=$(git rev-parse origin/main)
    if [[ $COMMIT != "$MAIN" ]]; then
      echo "deploy: HEAD is ${COMMIT:0:9} (${BRANCH:-detached}), origin/main is ${MAIN:0:9}." >&2
      echo "  Production comes from main: git switch main && git pull --ff-only" >&2
      echo "  Or say why not: TOKIGAMI_DEPLOY_OK=\"reason\" site/deploy.sh --prod" >&2
      exit 1
    fi
  fi
fi

echo "== build (${COMMIT:0:9} on ${BRANCH:-detached HEAD}${DIRTY:+, with uncommitted changes}) for $MODE"
if [[ ! -d node_modules ]] || [[ package-lock.json -nt node_modules ]]; then npm ci --no-audit --no-fund; fi
rm -rf dist
if ! TG_COMMIT=${COMMIT:0:9}${DIRTY:+-dirty} npm run build; then
  echo "deploy: the build failed or a check refused it. nothing was deployed." >&2
  exit 1
fi

if [[ $MODE == dry ]]; then echo "dry run: built and checked, not deployed."; exit 0; fi

[[ -n $LINK && -f $LINK ]] || { echo "deploy: no Vercel link found (run vercel link in site/, or set TOKIGAMI_VERCEL_LINK)" >&2; exit 1; }
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
cp -r dist/. "$OUT/"
cp vercel.json "$OUT/"
mkdir -p "$OUT/.vercel"
cp "$LINK" "$OUT/.vercel/project.json"

record() {
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -Iseconds)" "$MODE" "$COMMIT${DIRTY:+ (dirty)}" \
    "${BRANCH:-detached}" "$1" "${REASON:+override: $REASON}" >>"$LOG"
}

echo "== deploy $MODE of ${COMMIT:0:9}"
if [[ $MODE == prod ]]; then
  url=$(vercel deploy "$OUT" --prod --yes)
else
  url=$(vercel deploy "$OUT" --yes)
fi
record "$url"
echo "deployed ${COMMIT:0:9}: $url (logged in site/.deploy-log)"

if [[ $MODE == preview ]]; then
  echo "preview only; tokigami.org is unchanged. Production: site/deploy.sh --prod from main."
  exit 0
fi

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
echo "live: https://tokigami.org (${COMMIT:0:9})"
