#!/usr/bin/env bash
# Upstream watch. Tokigami no longer merges FilmCraft; we read it now and then and take
# the fixes we want by hand. This lists what upstream changed since our last look, only where it
# can matter to us: FilmCraft's engine-side crates, and the craft-libs crates we vendored.
# Noise (debug prints, fmt, CI, test-only, lockfile and pin bumps) is left out.
#
#   scripts/upstream-watch.sh            list the commits since the last look
#   scripts/upstream-watch.sh --all      the same, noise included
#   scripts/upstream-watch.sh --mark     move the last-look marker to upstream's heads (commit it)
#
# Reads only. Fetches into a git remote (filmcraft) and a bare mirror (craft-libs); never merges.
set -euo pipefail
ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
MARK="$ROOT/scripts/upstream-last-look.txt"
MIRROR=${CRAFT_LIBS_MIRROR:-${XDG_CACHE_HOME:-$HOME/.cache}/tokigami/craft-libs.git}
NOISE='\bDIAG\b|cargo fmt|^ci[(:]|^ci\b|^test[(:]|^tests?:|Cargo\.lock|^Pin |^Resolve the craft|^Update Cargo|^chore|^merge-[0-9]|^cycle |^sync:|remove the DIAG|CodeRabbit'

mode=${1:-}
fc_last=$(awk '$1=="filmcraft"{print $2}' "$MARK")
cl_last=$(awk '$1=="craft-libs"{print $2}' "$MARK")

git -C "$ROOT" remote get-url upstream >/dev/null 2>&1 ||
  git -C "$ROOT" remote add upstream https://github.com/storytold/filmcraft.git
git -C "$ROOT" fetch -q --no-tags upstream main
if [ ! -d "$MIRROR" ]; then
  mkdir -p "$(dirname "$MIRROR")"
  git clone -q --bare --filter=blob:none https://github.com/storytold/craft-libs.git "$MIRROR"
fi
git -c core.warnAmbiguousRefs=false -C "$MIRROR" fetch -q origin "+refs/heads/main:refs/heads/main"
fc_head=$(git -C "$ROOT" rev-parse upstream/main)
cl_head=$(git -c core.warnAmbiguousRefs=false -C "$MIRROR" rev-parse refs/heads/main)

if [ "$mode" = "--mark" ]; then
  printf '# Last look at upstream (scripts/upstream-watch.sh --mark). Commit this file.\nfilmcraft %s\ncraft-libs %s\n' \
    "$fc_head" "$cl_head" > "$MARK"
  echo "marked: filmcraft ${fc_head:0:10}, craft-libs ${cl_head:0:10} ($(date +%F)); commit $MARK"
  exit 0
fi

filter() { if [ "$mode" = "--all" ]; then cat; else grep -v -i -E "$NOISE" || true; fi; }

# FilmCraft: the parts we kept as a base. UI, packaging and suite plumbing are left out on purpose.
fc_paths=(crates/engine crates/codecs crates/export crates/render crates/audio-dsp crates/project
  crates/edit crates/media crates/format crates/interchange crates/platform crates/color crates/gpu
  crates/time crates/recovery crates/automation)
existing=()
for p in "${fc_paths[@]}"; do [ -d "$ROOT/$p" ] && existing+=("$p"); done

# craft-libs: the media and engine crates we vendored. Its UI framework, documents, PDF and suite
# crates are left out on purpose (it moves by hundreds of commits a day).
cl_engine=(aaf audio captions cfb cms color color-transform dpx exr fcproj-format gpu hdr
  image-codecs imaging jpeg media media-source platform png prproj psd raw sniff stream-codecs tga
  tiff time timeline video xml y4m zip)
cl_paths=()
for c in "${cl_engine[@]}"; do
  [ -d "$ROOT/vendor/craft-libs/crates/$c" ] && cl_paths+=("crates/$c")
done

fc_n=$(git -C "$ROOT" rev-list --count --no-merges "$fc_last..$fc_head")
cl_n=$(git -c core.warnAmbiguousRefs=false -C "$MIRROR" rev-list --count --no-merges "$cl_last..$cl_head")
echo "== FilmCraft: $fc_n commits since ${fc_last:0:10}; engine-side ones below (upstream/main ${fc_head:0:10})"
git -C "$ROOT" log --no-merges --format='%h %cs %s' "$fc_last..$fc_head" -- "${existing[@]}" \
  ':!**/tests/**' ':!**/*_tests.rs' | filter
echo
echo "== craft-libs: $cl_n commits since ${cl_last:0:10}; ones in crates we vendored below (main ${cl_head:0:10})"
git -c core.warnAmbiguousRefs=false -C "$MIRROR" log --no-merges --format='%h %cs %s' "$cl_last..$cl_head" -- "${cl_paths[@]}" \
  ':!**/tests/**' | filter
echo
echo "Read a commit: git -C $ROOT show HASH (FilmCraft) or git -C $MIRROR show HASH (craft-libs)."
echo "Take a fix by hand into vendor/craft-libs or our crates, credit it in the commit, then --mark."
