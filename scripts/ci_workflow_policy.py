#!/usr/bin/env python3
"""Workflow policy: what actionlint does not know about our rules. Run by the `workflows` job.

    scripts/ci_workflow_policy.py [.github/workflows]

Refuses a workflow file that:
  - is not named tokigami-*.yml (an upstream sync must not bring FilmCraft's workflows);
  - uses an action by tag or branch instead of a full 40-character commit sha (`uses: o/r@<sha>`);
  - starts on a trigger outside ALLOWED_TRIGGERS (pull_request_target and workflow_run run with
    secrets on code nobody reviewed);
  - asks for a write permission that WRITE_ALLOWED does not list for that workflow and job, or
    sets permissions to write-all, or leaves out the top-level permissions;
  - has a job without timeout-minutes;
  - is tokigami-ci.yml and can skip a check that main requires (see skip_findings).
Exit 0 clean, 1 findings. Needs PyYAML (on GitHub's runners and most systems).
"""
import os
import re
import sys

import yaml

ALLOWED_TRIGGERS = {"push", "pull_request", "workflow_dispatch", "schedule"}
# (workflow file, job id or "*" for top level) -> scopes that may be write.
WRITE_ALLOWED = {
    ("tokigami-ci.yml", "report-arm"): {"issues"},
    # attaches the archives to a draft release and signs where they were built
    ("tokigami-release.yml", "draft"): {"contents", "id-token", "attestations"},
}
# The checks the branch rules of main require, by the name a run reports.
CI = "tokigami-ci.yml"
REQUIRED = {"fmt", "clippy (x86_64)", "clippy (aarch64)", "test (x86_64)", "test (aarch64)",
            "leak guard", "workflows"}
SHA = re.compile(r"^[^@\s]+@[0-9a-f]{40}$")


def triggers(doc):
    on = doc.get("on", doc.get(True))  # PyYAML reads a bare `on:` key as True
    if isinstance(on, str):
        return {on}
    if isinstance(on, list):
        return set(on)
    return set(on or {})


def perms_findings(name, where, perms):
    out = []
    if perms in ("write-all",):
        out.append(f"{name} {where}: permissions write-all")
    elif isinstance(perms, dict):
        allowed = WRITE_ALLOWED.get((name, where), set())
        for scope, level in perms.items():
            if level == "write" and scope not in allowed:
                out.append(f"{name} {where}: '{scope}: write' is not allowed (add it to WRITE_ALLOWED in review)")
    return out


def bare(expr):
    """An `if` without its ${{ }}."""
    m = re.fullmatch(r"\s*\$\{\{(.*)\}\}\s*", str(expr), re.S)
    return (m.group(1) if m else str(expr)).strip()


def skip_findings(name, jobs):
    """GitHub counts a skipped required check as passed. So a job under a required name may be
    skipped only when the run is cancelled, or on a PR into next, where it then has a name of its
    own (a PR moved to main must not bring the skip along). And one of them runs with always(), so
    a cancelled run has a red check."""
    out, seen, always = [], set(), False
    for jid, job in jobs.items():
        title = str(job.get("name", jid))
        names = REQUIRED & ({title} | set(re.findall(r"'([^']*)'", title)))
        if not names:
            continue
        seen |= names
        cond = bare(job["if"]) if "if" in job else ("success()" if job.get("needs") else "")
        always = always or cond == "always()"
        n = min(names)
        apart = "${{ github.base_ref == 'next' && '%s, next)' || '%s' }}" % (n[:-1], n)
        if cond not in ("", "always()", "!cancelled()") and title != apart:
            out.append(f"{name} {jid}: required check '{n}' can be skipped, which GitHub counts as passed;"
                       f" run it always, or name it {apart}")
    out += [f"{name}: no job reports the required check '{n}'" for n in sorted(REQUIRED - seen)]
    if not always:
        out.append(f"{name}: no required check runs with always(), so a cancelled run can look passed")
    return out


def check_file(path):
    name = os.path.basename(path)
    out = []
    if not re.fullmatch(r"tokigami-[A-Za-z0-9_.-]+\.ya?ml", name):
        return [f"{name}: not a tokigami-* workflow; delete it (upstream syncs keep ours only)"]
    with open(path, encoding="utf-8") as f:
        doc = yaml.safe_load(f) or {}
    bad = triggers(doc) - ALLOWED_TRIGGERS
    if bad:
        out.append(f"{name}: trigger(s) not allowed: {', '.join(sorted(map(str, bad)))}")
    if "permissions" not in doc:
        out.append(f"{name}: no top-level permissions (set contents: read)")
    out += perms_findings(name, "*", doc.get("permissions"))
    for jid, job in (doc.get("jobs") or {}).items():
        out += perms_findings(name, jid, job.get("permissions"))
        if "uses" in job:  # a reusable workflow call
            u = job["uses"]
            if not u.startswith("./") and not SHA.match(u):
                out.append(f"{name} {jid}: reusable workflow {u} not pinned to a commit sha")
            continue
        if "timeout-minutes" not in job:
            out.append(f"{name} {jid}: no timeout-minutes")
        for step in job.get("steps") or []:
            u = step.get("uses")
            if u and not u.startswith(("./", "docker://")) and not SHA.match(u):
                out.append(f"{name} {jid}: action {u} not pinned to a full commit sha")
    if name == CI:
        out += skip_findings(name, doc.get("jobs") or {})
    return out


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    folder = argv[0] if argv else ".github/workflows"
    findings = []
    for f in sorted(os.listdir(folder)):
        p = os.path.join(folder, f)
        if os.path.isfile(p):
            findings += check_file(p)
    for x in findings:
        print(f"::error::{x}")
    print(f"workflow policy: {len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
