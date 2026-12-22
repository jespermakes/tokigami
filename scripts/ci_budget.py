#!/usr/bin/env python3
"""CI budget: the first job of tokigami-ci refuses to let clippy and the tests build when this
workflow already used its share of runners. It is the repository's own brake, for every way a run
starts (a maintainer's machine, the web UI, a script, an agent), next to the maintainers' local
gate, which warns earlier.

    GH_TOKEN=... scripts/ci_budget.py --repo OWNER/NAME --run-id ID [--workflow tokigami-ci.yml]

It reads the runs of this workflow created in the last CREATED_DAYS days (an old run started again
today counts today). Every run counts towards the run caps, short ones too: many short runs are
the burst that gets Actions switched off. A run counts as heavy when it is older than this one and
still queued or running, or when it finished after LIGHT_WALL_MIN or more (docs-only, draft and
budget-refused runs end in a few minutes). A run that was started again counts once per attempt.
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
MAX_RUNS_HOUR = 10        # runs of any length started in the last hour
MAX_RUNS_DAY = 24         # the same in the last 24 hours; 32 in a day got Actions switched off
CREATED_DAYS = 7
PAGES = 3                 # of 100 runs, newest first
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


def attempts(r):
    """How often the run was started. All of them count at the time of the last one: GitHub's list
    does not say when the earlier ones ran."""
    return max(1, int(r.get("run_attempt") or 1))


def decide(runs, me, now):
    """(reasons to refuse, counts)."""
    # This run's own earlier attempts count too, the present one does not.
    mine = [dict(r, run_attempt=attempts(r) - 1) for r in runs if r.get("id") == me and attempts(r) > 1]
    others = [r for r in runs if r.get("id") != me]
    seen = mine + [r for r in others if r.get("status") not in ACTIVE or r["id"] < me]
    heavy = [r for r in others if is_heavy(r, me)]
    active = [r for r in heavy if r.get("status") in ACTIVE]

    def since(rs, **ago):
        return sum(attempts(r) for r in rs if started(r) >= now - timedelta(**ago))

    hour, day = since(heavy, hours=1), since(heavy, days=1)
    all_hour, all_day = since(seen, hours=1), since(seen, days=1)
    counts = {"older_active": len(active), "heavy_last_hour": hour, "heavy_last_24h": day,
              "runs_last_hour": all_hour, "runs_last_24h": all_day}
    why = []
    if len(active) >= MAX_OLDER_ACTIVE:
        why.append(f"{len(active)} older runs still build (limit {MAX_OLDER_ACTIVE})")
    if hour >= MAX_HEAVY_HOUR:
        why.append(f"{hour} heavy runs in the last hour (limit {MAX_HEAVY_HOUR})")
    if day >= MAX_HEAVY_DAY:
        why.append(f"{day} heavy runs in the last 24 hours (limit {MAX_HEAVY_DAY})")
    if all_hour >= MAX_RUNS_HOUR:
        why.append(f"{all_hour} runs of any length in the last hour (limit {MAX_RUNS_HOUR})")
    if all_day >= MAX_RUNS_DAY:
        why.append(f"{all_day} runs of any length in the last 24 hours (limit {MAX_RUNS_DAY})")
    return why, counts


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--run-id", type=int, required=True)
    ap.add_argument("--workflow", default="tokigami-ci.yml")
    a = ap.parse_args(argv)
    now = datetime.now(timezone.utc)
    since = (now - timedelta(days=CREATED_DAYS)).strftime("%Y-%m-%dT%H:%M:%SZ")
    path = f"repos/{a.repo}/actions/workflows/{a.workflow}/runs?per_page=100&created=%3E%3D{since}"
    runs = []
    for page in range(1, PAGES + 1):
        r = subprocess.run(["gh", "api", f"{path}&page={page}"], capture_output=True, text=True, timeout=60)
        if r.returncode != 0:
            print(f"::error::CI budget: cannot ask GitHub: {(r.stderr or r.stdout).strip()[:300]}")
            return 2
        got = json.loads(r.stdout)["workflow_runs"]
        runs += got
        if len(got) < 100:
            break
    why, counts = decide(runs, a.run_id, now)
    shown = ", ".join(f"{k} {v}" for k, v in counts.items())
    if why:
        print(f"::error::CI budget spent: {'; '.join(why)} [{shown}]. clippy and the tests do not build in this "
              "run. Push again later, or a maintainer runs the workflow by hand with budget_override.")
        return 1
    print(f"CI budget ok [{shown}]")
    return 0


if __name__ == "__main__":
    sys.exit(main())
