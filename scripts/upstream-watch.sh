#!/usr/bin/env bash
# Upstream watch: see scripts/upstream_watch.py (what it watches, --mark, --due).
exec python3 "$(dirname "$0")/upstream_watch.py" "$@"
