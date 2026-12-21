#!/usr/bin/env bash
# Makes the eight tone clips craft-audio's own tests read (vendor/craft-libs/crates/audio/tests/
# fixtures/tone.{aac,m4a,mkv,mov,mp3,ogg,opus,webm}). They were left out of the import because our
# push checks refuse media files, so they are made here from the recipe in that folder's README.md:
# a 0.1 s mono 440 Hz sine from ffmpeg's own generator, nothing recorded. The files are ignored by
# git (vendor/craft-libs/.gitignore). Needs ffmpeg with libmp3lame, libvorbis and libopus.
#
#   scripts/vendor-fixtures.sh          make the missing ones
#   scripts/vendor-fixtures.sh --force  make all eight again
set -euo pipefail
ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
DIR="$ROOT/vendor/craft-libs/crates/audio/tests/fixtures"
command -v ffmpeg >/dev/null || { echo "vendor-fixtures: ffmpeg not found" >&2; exit 1; }
F=(-hide_banner -loglevel error -y -f lavfi -i sine=frequency=440:duration=0.1 -ac 1 -bitexact -map_metadata -1)
make() { # name, then ffmpeg output arguments
  local name=$1; shift
  if [ "${FORCE:-}" = 1 ] || [ ! -s "$DIR/$name" ]; then
    ffmpeg "${F[@]}" "$@" "$DIR/$name"
    echo "made $name"
  fi
}
[ "${1:-}" = "--force" ] && FORCE=1
make tone.mp3  -ar 8000  -c:a libmp3lame -b:a 16k
make tone.ogg  -ar 8000  -c:a libvorbis -q:a -1
make tone.m4a  -ar 8000  -c:a aac -b:a 16k
make tone.aac  -ar 8000  -c:a aac -b:a 16k -f adts
make tone.mkv  -ar 8000  -c:a pcm_s16le
make tone.webm -ar 8000  -c:a libvorbis -q:a -1
make tone.mov  -ar 8000  -c:a pcm_s16le
make tone.opus -ar 48000 -c:a libopus -b:a 16k
