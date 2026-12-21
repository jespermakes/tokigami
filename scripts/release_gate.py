#!/usr/bin/env python3
"""May this commit be released? Run by tokigami-release.yml before anything is built.

    scripts/release_gate.py --repo OWNER/NAME --sha COMMIT [--main origin/main] [--warn-only]

Three questions, and an answer that cannot be read counts as no:

1. Is the commit on main?
2. Did tokigami-ci's own run on exactly this commit go green, with every required check there?
   Runs for a pull request do not count: they may build less, and a draft's build nothing.
3. Were the checks that build really run on this source? tokigami-ci passes (or skips) them without
   building when a push changed only docs, so a green check alone proves nothing. The steps of the
   run's jobs do: a step that did not run is `skipped`. The proof is one run in which every step in
   BUILDS succeeded, on this commit or on the nearest ancestor from which only docs changed. A red
   run on the way there ends the search. A push run always checks the whole workspace, so its proof
   covers every crate.

When a release is refused for the third reason, run tokigami-ci by hand on main (Actions, Run
workflow): that builds everything on the newest commit.

It reads GitHub with `gh api` (GH_TOKEN; permission actions: read) and only GETs. Exit 0 yes,
1 no; with --warn-only the reasons are warnings and the exit is 0 (a dry run).
"""
import argparse
import json
import os
import subprocess
import sys

WORKFLOW = "tokigami-ci.yml"
# Pushes to next and main, and runs by hand: both build the whole workspace when they build.
EVENTS = {"push", "workflow_dispatch"}
# Job name -> the step in it that does the work. Rename here together with tokigami-ci.yml
# (test_release_gate.py compares the two).
BUILDS = {
    "fmt": "Run cargo fmt --check",
    "clippy (x86_64)": "clippy",
    "clippy (aarch64)": "clippy",
    "test (x86_64)": "nextest",
    "test (aarch64)": "nextest",
}
REQUIRED = [*BUILDS, "leak guard", "workflows"]
# Commits looked at before giving up: every one costs one or two requests.
MAX_COMMITS = 60


class Unreadable(Exception):
    """git or GitHub gave no usable answer."""


def git(root, *args):
    r = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)
    if r.returncode:
        raise Unreadable(f"git {args[0]} failed: {r.stderr.strip() or r.returncode}")
    return r.stdout


def docs_path(p):
    """Read by no build or test, unless Rust code embeds it. The same list as tokigami-ci's own
    docs-only rule; a path missing here only means that a real run is asked for."""
    return (p.startswith(("docs/", "site/", ".github/ISSUE_TEMPLATE/"))
            or (p.endswith(".md") and "/src/" not in p)
            or (p.startswith("LICENSE-") and "/" not in p)
            or p in ("NOTICE", ".github/release.yml", ".github/pull_request_template.md",
                     ".github/workflows/tokigami-release.yml"))


def only_docs_changed(root, old, new):
    # --no-renames: a source file moved into docs/ shows up under its old path too
    changed = [p for p in git(root, "diff", "-z", "--no-renames", "--name-only", old, new).split("\0") if p]
    for p in changed:
        if not docs_path(p):
            return False
        r = subprocess.run(["git", "grep", "-qF", "-e", os.path.basename(p), new, "--", "*.rs"], cwd=root)
        if r.returncode != 1:  # 0: Rust code names the file; above 1: git grep failed
            return False
    return True


class GitHub:
    def __init__(self, repo):
        self.repo = repo

    def get(self, path):
        r = subprocess.run(["gh", "api", f"repos/{self.repo}/{path}"], capture_output=True, text=True)
        if r.returncode:
            raise Unreadable(f"GitHub did not answer {path}: {r.stderr.strip() or r.returncode}")
        try:
            return json.loads(r.stdout)
        except ValueError as e:
            raise Unreadable(f"GitHub's answer to {path} is not JSON") from e

    def listed(self, path, key):
        """The whole list under KEY. One page holds 100; more than that is refused, never cut."""
        d = self.get(path)
        items, total = d.get(key), d.get("total_count")
        if not isinstance(items, list) or total != len(items):
            raise Unreadable(f"GitHub's answer to {path} is incomplete")
        return items

    def runs(self, sha):
        """tokigami-ci's push and manual runs on SHA, newest first."""
        runs = self.listed(f"actions/workflows/{WORKFLOW}/runs?head_sha={sha}&per_page=100", "workflow_runs")
        ours = [r for r in runs if r.get("head_sha") == sha and r.get("event") in EVENTS]
        return sorted(ours, key=lambda r: r["run_number"], reverse=True)

    def jobs(self, run):
        """The run's jobs by name, as its latest attempt left them."""
        return {j["name"]: j for j in self.listed(f"actions/runs/{run['id']}/jobs?filter=latest&per_page=100", "jobs")}


def built(jobs):
    """Every checking step really ran and succeeded."""
    for name, step in BUILDS.items():
        job = jobs.get(name) or {}
        ran = [s for s in job.get("steps") or [] if s.get("name") == step]
        if job.get("conclusion") != "success" or not ran or any(s.get("conclusion") != "success" for s in ran):
            return False
    return True


def own_run_problems(run, jobs):
    """What is wrong with the run on the released commit itself."""
    if run.get("status") != "completed":
        return [f"{WORKFLOW} has not finished on this commit ({run.get('status')})"]
    out = []
    if run.get("conclusion") != "success":
        out.append(f"{WORKFLOW} did not go green on this commit ({run.get('conclusion')})")
    for name in REQUIRED:
        job = jobs.get(name)
        # A build check may be skipped as a whole; whether the source was built is asked next.
        fine = ("success", "skipped") if name in BUILDS else ("success",)
        if job is None:
            out.append(f"required check missing on this commit: {name}")
        elif job.get("conclusion") not in fine:
            out.append(f"required check not passed on this commit: {name} ({job.get('conclusion')})")
    return out


def find_proof(root, github, sha):
    """(run, commit) of the nearest green run that built this source, or Unreadable saying why not."""
    seen, todo = {sha}, [sha]
    looked = 0
    while todo and looked < MAX_COMMITS:
        commit = todo.pop(0)
        looked += 1
        for run in github.runs(commit):
            if run.get("status") != "completed" or run.get("conclusion") in ("cancelled", "skipped"):
                continue  # says nothing either way
            if run.get("conclusion") != "success":
                raise Unreadable(f"the nearest finished run is red: {run.get('html_url')} on {commit[:9]}")
            if built(github.jobs(run)):
                return run, commit
        for parent in git(root, "show", "-s", "--format=%P", commit).split():
            if parent not in seen and only_docs_changed(root, parent, sha):
                seen.add(parent)
                todo.append(parent)
    raise Unreadable("no green run built and tested this source: the green checks come from runs that built "
                     f"nothing. Run {WORKFLOW} by hand on main, then try again")


def problems(root, github, sha, main):
    """Everything that speaks against releasing SHA, and the lines that speak for it."""
    bad, good = [], []

    def ask(question):
        try:
            question()
        except (Unreadable, KeyError, TypeError, AttributeError) as e:
            bad.append(str(e) if isinstance(e, Unreadable) else f"GitHub's answer has an unknown shape ({e!r})")

    def on_main():
        r = subprocess.run(["git", "merge-base", "--is-ancestor", sha, main], cwd=root, capture_output=True, text=True)
        if r.returncode == 0:
            good.append("on main: yes")
        else:
            bad.append(f"commit {sha} is not on main (not an ancestor of {main})")

    def own_run():
        # next can hold the same commit, and its run may be cancelled by a later push there.
        runs = [r for r in github.runs(sha) if r.get("head_branch") == "main"]
        if not runs:
            bad.append(f"{WORKFLOW} never ran on this commit on main (a pull request's run does not count)")
            return
        found = own_run_problems(runs[0], github.jobs(runs[0]))
        bad.extend(found)
        if not found:
            good.append(f"required checks: green in {runs[0].get('html_url')}")

    def proof():
        run, commit = find_proof(root, github, sha)
        where = "this commit" if commit == sha else f"{commit[:9]}, only docs changed since"
        good.append(f"built and tested on {where}: {run.get('html_url')}")

    for question in (on_main, own_run, proof):
        ask(question)
    return bad, good


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--repo", required=True)
    ap.add_argument("--sha", required=True, help="the full commit id")
    ap.add_argument("--main", default="origin/main")
    ap.add_argument("--warn-only", action="store_true")
    a = ap.parse_args(argv)
    bad, good = problems(".", GitHub(a.repo), a.sha, a.main)
    lines = [f"- {x}" for x in good]
    for x in bad:
        print(f"::{'warning' if a.warn_only else 'error'}::{x}" + (" (dry run: not failing)" if a.warn_only else ""))
        lines.append(f"- **{x}**")
    print("\n".join(good))
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
    return 1 if bad and not a.warn_only else 0


if __name__ == "__main__":
    sys.exit(main())
