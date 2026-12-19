#!/usr/bin/env bash
# Tokigami lab: a made-up add-on repo for testing the install script and the tiles, with nothing
# real installed (never install for real on a machine someone works on).
#
#   stub-addon.sh DIR TOOL MODE [TAG]
#
# makes DIR a git repo with one release tag (default v0.1.0) whose bin/setup does nothing and whose
# bin/TOOL answers `about --json` as MODE says:
#   ready      contract 1, ready, with a selftest job that writes {out}/ok
#   missing    contract 1, not ready: models missing, with the fix
#   newer      contract 99 (a newer add-on than this editor)
#   older      contract 0
#   hang       never answers
#   garbage    answers something that is not JSON
#   failtest   ready, but its selftest fails
# DIR/bin/TOOL also works on its own as TOKIGAMI_<TOOL>_CMD.
set -euo pipefail
dir="${1:?dir}"
tool="${2:?tool}"
mode="${3:?mode}"
tag="${4:-v0.1.0}"
mkdir -p "$dir/bin"
cat >"$dir/bin/setup" <<'EOF'
#!/usr/bin/env bash
echo "  (stub setup: nothing to install)"
EOF
contract=1 ready=true missing='[]' selftest='"selftest":{"argv":["selftest","{out}"]},'
case "$mode" in
  ready) ;;
  missing) ready=false missing='[{"what":"models","why":"parakeet encoder not found in ~/.cache/vocut/models","fix":"bin/setup --models-only"}]' ;;
  newer) contract=99 ;;
  older) contract=0 ;;
  failtest) ;;
  hang | garbage) ;;
  *) echo "no mode $mode" >&2; exit 2 ;;
esac
about="{\"tool\":\"$tool\",\"version\":\"${tag#v}\",\"commit\":\"stub\",\"contract\":$contract,\"ready\":$ready,\"missing\":$missing,\"needs\":{\"ffmpeg\":true,\"agent\":false},\"jobs\":{$selftest\"cut\":{\"argv\":[\"run\",\"--script\",\"{script}\",\"--takes\",\"{takes}\",\"--out\",\"{out}\"],\"progress\":\"{out}/progress.jsonl\",\"result\":\"{out}/vo.xml\"}},\"credits\":[\"made-up stub\"]}"
case "$mode" in
  hang) answer='sleep 600' ;;
  garbage) answer="echo '$tool 0.1.0 (stub)'" ;;
  *) answer="echo '$about'" ;;
esac
# shellcheck disable=SC2016 # expands in the stub, not here
test_cmd='mkdir -p "$2" && touch "$2/ok"'
[ "$mode" = failtest ] && test_cmd='echo "stub self-test: the example came out wrong" >&2; exit 1'
cat >"$dir/bin/$tool" <<EOF
#!/usr/bin/env bash
case "\${1:-} \${2:-}" in
  "about --json") $answer ;;
  selftest*) $test_cmd ;;
  *) echo "stub $tool: \$*" ;;
esac
EOF
chmod +x "$dir/bin/setup" "$dir/bin/$tool"
if [ ! -d "$dir/.git" ]; then
  git -C "$dir" init -q
  git -C "$dir" -c user.name=lab -c user.email=lab@localhost commit -q --allow-empty -m init
fi
git -C "$dir" add -A
git -C "$dir" -c user.name=lab -c user.email=lab@localhost commit -q -m "stub $mode $tag" || true
git -C "$dir" tag -f "$tag" >/dev/null
