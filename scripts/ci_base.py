#!/usr/bin/env python3
"""Which commit a push to next or main is compared with: the newest one on the branch that is
already proven, asked per group of checks. Called by tokigami-ci's `changes` job.

    GH_TOKEN=... scripts/ci_base.py --repo OWNER/NAME --branch next [--head HEAD]

Prints one JSON line {"build": SHA|null, "assets": SHA|null, "deps": SHA|null}; null means nothing
is proven yet, so check everything. The groups are apart so that a red `assets` or `licences` job
(not required) does not make every later push build the whole workspace, and a green build does not
hide that the assets are still wrong.

A run proves a group when every job of the group passed. A skipped job counts only when `changes`
passed and the run was not cancelled: then it was skipped because nothing it reads had changed
since the commit the run itself was compared with. Only pushes and manual runs count (a PR's run
tests a merge that may never exist), and only runs with a `budget` job: the workflow before it
compared a push with the commit before it, proven or not.
Any trouble asking GitHub prints null: more work, never less.
"""
import argparse
import json
import subprocess
import sys

GROUPS = {
    "build": ("fmt", "clippy (x86_64)", "clippy (aarch64)", "test (x86_64)", "test (aarch64)"),
    "assets": ("assets",),
    "deps": ("licences",),
}
EVENTS = {"push", "workflow_dispatch"}
MAX_RUNS = 15  # finished runs to look into, newest first (one API call each)


def proves(run, jobs, names):
    """RUN, whose jobs ended as JOBS {name: conclusion}, proves the checks NAMES."""
    if run.get("event") not in EVENTS or run.get("conclusion") not in ("success", "failure"):
        return False
    if "budget" not in jobs or jobs.get("changes") != "success":
        return False
    return all(jobs.get(n) in ("success", "skipped") for n in names)


def proven(runs, jobs_of, is_ancestor):
    """{group: newest proven sha or None}. RUNS newest first; JOBS_OF(run) -> {name: conclusion}."""
    out = dict.fromkeys(GROUPS)
    looked = 0
    for run in runs:
        if None not in out.values() or looked >= MAX_RUNS:
            break
        if run.get("event") not in EVENTS or run.get("conclusion") not in ("success", "failure"):
            continue
        if not is_ancestor(run["head_sha"]):
            continue
        looked += 1
        jobs = jobs_of(run)
        for group, names in GROUPS.items():
            if out[group] is None and proves(run, jobs, names):
                out[group] = run["head_sha"]
    return out


def api(path):
    r = subprocess.run(["gh", "api", path], capture_output=True, text=True, timeout=60, check=True)
    return json.loads(r.stdout)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--branch", required=True)
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--workflow", default="tokigami-ci.yml")
    a = ap.parse_args(argv)

    def jobs_of(run):
        jobs = api(f"repos/{a.repo}/actions/runs/{run['id']}/jobs?per_page=100")["jobs"]
        return {j["name"]: j["conclusion"] for j in jobs}

    def is_ancestor(sha):
        return subprocess.run(["git", "merge-base", "--is-ancestor", sha, a.head], capture_output=True).returncode == 0

    try:
        runs = api(f"repos/{a.repo}/actions/workflows/{a.workflow}/runs?branch={a.branch}&per_page=100")
        out = proven(runs["workflow_runs"], jobs_of, is_ancestor)
    except (subprocess.SubprocessError, OSError, ValueError, KeyError) as e:
        why = (getattr(e, "stderr", None) or str(e)).strip()[:300]
        print(f"::warning::cannot ask GitHub which runs were green, so everything is checked: {why}", file=sys.stderr)
        out = dict.fromkeys(GROUPS)
    print(json.dumps(out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
