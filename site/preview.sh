#!/usr/bin/env bash
# Builds one design in its own copy and puts it on a Vercel PREVIEW address (never tokigami.org).
#
#   site/preview.sh DESIGN            build designs/DESIGN, check, deploy a preview, print its URL
#   site/preview.sh DESIGN --build    build and check only; prints the folder with the static site
#
# Each design builds in site/.previews/DESIGN (gitignored), so several can build at once.
# Node finds site/node_modules by walking up; the scripts read the repo from TG_REPO.
set -euo pipefail

SITE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$SITE/.." && pwd)
DESIGN=${1:?usage: preview.sh DESIGN [--build]}
[[ -f $SITE/designs/$DESIGN/design.mjs ]] || { echo "preview: no design $DESIGN (designs/$DESIGN/design.mjs)" >&2; exit 1; }
LINK=${TOKIGAMI_VERCEL_LINK:-}
for c in "$SITE/.vercel/project.json" "$HOME/sites/tokigami.org/.vercel/project.json"; do
  [[ -z $LINK && -f $c ]] && LINK=$c
done

WORK="$SITE/.previews/$DESIGN"
rm -rf "$WORK"
mkdir -p "$WORK"
tar -C "$SITE" --exclude=./node_modules --exclude=./dist --exclude=./.astro --exclude=./src/content/docs \
  --exclude=./.vercel --exclude=./.previews --exclude=./home-live.png -cf - . | tar -C "$WORK" -xf -

# The home page imports its pictures from docs/ by a relative path (../../../docs from the design
# folder), which from the copy is site/.previews/docs.
ln -sfn "$REPO/docs" "$SITE/.previews/docs"

cd "$WORK"
if ! TG_REPO=$REPO TG_DESIGN=$DESIGN ASTRO_TELEMETRY_DISABLED=1 npm run build --silent >"$WORK/build.log" 2>&1; then
  tail -30 "$WORK/build.log" >&2
  echo "preview: build of $DESIGN failed or a check refused it (log: $WORK/build.log)" >&2
  exit 1
fi
grep '^check:' "$WORK/build.log"
if [[ ${2:-} == --build ]]; then echo "built: $WORK/dist"; exit 0; fi

[[ -n $LINK && -f $LINK ]] || { echo "preview: no Vercel link found" >&2; exit 1; }
OUT="$WORK/out"
mkdir -p "$OUT/.vercel"
cp -r dist/. "$OUT/"
cp vercel.json "$OUT/"
cp "$LINK" "$OUT/.vercel/project.json"
URL=$(vercel deploy "$OUT" --yes 2>/dev/null | grep -o 'https://[^ "]*vercel\.app' | tail -1)
[[ -n $URL ]] || { echo "preview: deploy gave no URL" >&2; exit 1; }
echo "preview $DESIGN: $URL"
