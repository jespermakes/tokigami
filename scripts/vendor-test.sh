#!/usr/bin/env bash
# Runs the vendored crates' own tests. vendor/craft-libs is its own Cargo workspace, excluded from
# ours; its members (vendor/craft-libs/Cargo.toml) are the media and engine crates we keep up, and
# their test-only dependencies were restored from the source commit (vendor/craft-libs/TOKIGAMI.md).
# Run it for every change under vendor/craft-libs.
#
#   scripts/vendor-test.sh                    every member's tests
#   scripts/vendor-test.sh --changed [BASE]   only the members a change touches (BASE: origin/next)
#   scripts/vendor-test.sh -p craft-audio     cargo test arguments, passed through
set -euo pipefail
ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
V="$ROOT/vendor/craft-libs"
"$ROOT/scripts/vendor-fixtures.sh"
members() { python3 -c 'import sys,tomllib; print("\n".join(tomllib.load(open(sys.argv[1],"rb"))["workspace"]["members"]))' "$V/Cargo.toml"; }
pkg() { python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["package"]["name"])' "$V/$1/Cargo.toml"; }
args=()
if [ "${1:-}" = "--changed" ]; then
  base=${2:-origin/next}
  mapfile -t touched < <(git -C "$ROOT" diff --name-only "$base"...HEAD -- vendor/craft-libs/crates |
    sed -n 's|^vendor/craft-libs/\(crates/[^/]*\)/.*|\1|p' | sort -u)
  [ "${#touched[@]}" -eq 0 ] && { echo "vendor-test: no vendored crate changed since $base"; exit 0; }
  mapfile -t mem < <(members)
  for c in "${touched[@]}"; do
    if printf '%s\n' "${mem[@]}" | grep -qx "$c"; then args+=(-p "$(pkg "$c")")
    else echo "vendor-test: $c changed but is not a member of vendor/craft-libs/Cargo.toml: add it, then run again" >&2; exit 1; fi
  done
elif [ "$#" -gt 0 ]; then
  args=("$@")
else
  # Path dependencies inside vendor/craft-libs count as members too, so name ours one by one.
  while read -r c; do args+=(-p "$(pkg "$c")"); done < <(members)
fi
cd "$V"
exec cargo test --locked "${args[@]}"
