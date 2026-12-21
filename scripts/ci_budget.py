#!/usr/bin/env python3
"""CI budget: the first job of tokigami-ci refuses to let clippy and the tests build when this
workflow already used its share of runners. It is the repository's own brake, for every way a run
starts (a maintainer's machine, the web UI, a script, an agent), next to the maintainers' local
gate, which warns earlier.

    GH_TOKEN=... scripts/ci_budget.py --repo OWNER/NAME --run-id ID [--workflow tokigami-ci.yml]

One API call: the runs of this workflow created in the last 24 hours. A run counts as heavy when it
is older than this one and still queued or running, or when it finished after LIGHT_WALL_MIN or
more (docs-only, draft and budget-refused runs end in a few minutes and do not count).
Exit 0 within budget, 1 over it, 2 when GitHub cannot be asked (the workflow treats that as over).
The numbers are ours and sit above the local gate's, so the gate refuses first.
"""
import argparse
import json
import subprocess
import sys
from datetime import datetime, timedelta, timezone

MAX_OLDER_ACTIVE = 3      # heavy runs of this workflow queued or running before this one
MAX_HEAVY_HOUR = 8        # heavy runs started in the last hour
MAX_HEAVY_DAY = 20        # heavy runs started in the last 24 hours
LIGHT_WALL_MIN = 8
ACTIVE = {"queued", "in_progress", "waiting", "requested", "pending"}


def ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")) if s else None


def started(r):
    c, s = ts(r.get("created_at")), ts(r.get("run_started_at"))
    return max(c, s) if s else c


def is_heavy(r, me):
    if r.get("status") in ACTIVE:
        return r["id"] < me  # an older run still going; a newer one will meet this one
    s, u = ts(r.get("run_started_at") or r.get("created_at")), ts(r.get("updated_at"))
    return bool(s and u) and (u - s) >= timedelta(minutes=LIGHT_WALL_MIN)


def decide(runs, me, now):
    """(reasons to refuse, counts)."""
    others = [r for r in runs if r.get("id") != me]
    heavy = [r for r in others if is_heavy(r, me)]
    active = [r for r in heavy if r.get("status") in ACTIVE]
    hour = sum(1 for r in heavy if started(r) >= now - timedelta(hours=1))
    day = sum(1 for r in heavy if started(r) >= now - timedelta(days=1))
    counts = {"older_active": len(active), "heavy_last_hour": hour, "heavy_last_24h": day}
    why = []
    if len(active) >= MAX_OLDER_ACTIVE:
        why.append(f"{len(active)} older runs still build (limit {MAX_OLDER_ACTIVE})")
    if hour >= MAX_HEAVY_HOUR:
        why.append(f"{hour} heavy runs in the last hour (limit {MAX_HEAVY_HOUR})")
    if day >= MAX_HEAVY_DAY:
        why.append(f"{day} heavy runs in the last 24 hours (limit {MAX_HEAVY_DAY})")
    return why, counts


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--run-id", type=int, required=True)
    ap.add_argument("--workflow", default="tokigami-ci.yml")
    a = ap.parse_args(argv)
    now = datetime.now(timezone.utc)
    since = (now - timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
    path = f"repos/{a.repo}/actions/workflows/{a.workflow}/runs?per_page=100&created=%3E%3D{since}"
    r = subprocess.run(["gh", "api", path], capture_output=True, text=True, timeout=60)
    if r.returncode != 0:
        print(f"::error::CI budget: cannot ask GitHub: {(r.stderr or r.stdout).strip()[:300]}")
        return 2
    why, counts = decide(json.loads(r.stdout)["workflow_runs"], a.run_id, now)
    shown = ", ".join(f"{k} {v}" for k, v in counts.items())
    if why:
        print(f"::error::CI budget spent: {'; '.join(why)} [{shown}]. clippy and the tests do not build in this "
              "run. Push again later, or a maintainer runs the workflow by hand with budget_override.")
        return 1
    print(f"CI budget ok [{shown}]")
    return 0


if __name__ == "__main__":
    sys.exit(main())
