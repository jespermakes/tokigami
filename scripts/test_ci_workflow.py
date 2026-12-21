"""Tests for what tokigami-ci.yml decides: which jobs run, under which name, and what the Admission
steps let through. The `if`, `name` and `run` texts are read from the workflow and evaluated here;
GitHub's own handling of them is not tested.

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import re
import subprocess
import unittest

import yaml

HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "..", ".github", "workflows", "tokigami-ci.yml"), encoding="utf-8") as _f:
    JOBS = yaml.safe_load(_f)["jobs"]
ARM = ("clippy-aarch64", "test-aarch64")
BUILDS = ("clippy-x86_64", "test-x86_64", *ARM)


def evaluate(expr, ctx, cancelled=False):
    """EXPR in GitHub's expression language (the part our workflow uses), with CTX for a.b.c names."""
    m = re.fullmatch(r"\s*\$\{\{(.*)\}\}\s*", expr, re.S)
    if m:
        expr = m.group(1)
    elif "${{" not in expr and not re.search(r"\(\)|[=!&|]{2}", expr):
        return expr  # plain text
    out = []
    for tok in re.findall(r"'[^']*'|&&|\|\||[=!<>]=|[!()<>]|[\w.-]+|\S", expr):
        word = {"&&": " and ", "||": " or ", "!": " not ", "true": "True", "false": "False"}.get(tok)
        if word is None and re.match(r"[A-Za-z_]", tok):
            word = {"always": "(lambda: True)", "cancelled": f"(lambda: {cancelled})"}.get(tok) or repr(ctx.get(tok, ""))
        out.append(word or tok)
    return eval("".join(out), {"__builtins__": {}})  # the repository's own workflow text


def ctx(base="", event="pull_request", changes="success", budget="success", rust="true", arm="true", **more):
    return {"github.base_ref": base, "github.event_name": event, "github.run_attempt": 1,
            "github.ref": "refs/heads/next" if event == "push" else "refs/pull/1/merge",
            "github.event.pull_request.draft": False, "needs.changes.result": changes,
            "needs.budget.result": budget, "needs.changes.outputs.rust": rust,
            "needs.changes.outputs.arm": arm, **more}


class Retarget(unittest.TestCase):
    """A PR checked for next and then moved to main brings its results along: no run starts."""

    def test_a_skipped_aarch64_check_on_next_is_not_mains_check(self):
        on_next = ctx(base="next", arm="false")
        for job in ARM:
            with self.subTest(job):
                self.assertFalse(evaluate(JOBS[job]["if"], on_next))
                self.assertNotEqual(evaluate(JOBS[job]["name"], on_next),
                                    evaluate(JOBS[job]["name"], ctx(base="main")))

    def test_main_pushes_and_manual_runs_report_the_required_names(self):
        for c in (ctx(base="main"), ctx(event="push"), ctx(event="workflow_dispatch")):
            self.assertEqual([evaluate(JOBS[j]["name"], c) for j in ARM], ["clippy (aarch64)", "test (aarch64)"])


class Cancelled(unittest.TestCase):
    def test_a_required_check_still_runs_and_is_red(self):
        fmt = JOBS["fmt"]
        self.assertTrue(evaluate(fmt["if"], ctx(changes="cancelled"), cancelled=True))
        # Whichever job the cancel hit, one step of fmt stops with exit 1.
        for c, cancelled in ((ctx(), True), (ctx(budget="cancelled"), False), (ctx(budget="skipped"), False)):
            red = [s for s in fmt["steps"] if "exit 1" in s.get("run", "") and "if" in s
                   and evaluate(s["if"], c, cancelled)]
            self.assertTrue(red)
        # A spent budget is not a cancel: fmt is cheap and still reports.
        self.assertFalse([s for s in fmt["steps"] if "exit 1" in s.get("run", "") and "if" in s
                          and evaluate(s["if"], ctx(budget="failure"))])


class Report(unittest.TestCase):
    """The issue "aarch64 CI is red on next" opens only for a build that ran and failed."""

    def opens(self, **kw):
        kw = {"needs.clippy-aarch64.result": "success", "needs.test-aarch64.result": "failure", **kw}
        job = JOBS["report-arm"]
        # A result of a job that is not in `needs` is empty on GitHub.
        known = {k: v for k, v in ctx(event="push", **kw).items()
                 if not k.startswith("needs.") or k.split(".")[1] in job["needs"]}
        return bool(evaluate(job["if"], known))

    def test_a_real_failure_reports(self):
        self.assertTrue(self.opens())

    def test_a_refused_build_does_not(self):
        self.assertFalse(self.opens(budget="failure"))
        self.assertFalse(self.opens(changes="failure"))
        self.assertFalse(self.opens(**{"github.run_attempt": 3}))


class Admission(unittest.TestCase):
    def admit(self, job, **env):
        step = next(s for s in JOBS[job]["steps"] if s.get("name") == "Admission")
        env = {"CHANGES": "success", "RUST": "true", "BUDGET": "success", "DRAFT": "false", "ATTEMPT": "1", **env}
        return subprocess.run(["bash", "-e", "-c", step["run"]], env={**os.environ, **env},
                              capture_output=True).returncode == 0

    def test_a_build_is_admitted_only_when_it_means_something(self):
        for job in BUILDS:
            with self.subTest(job):
                self.assertTrue(self.admit(job))
                self.assertTrue(self.admit(job, ATTEMPT="2"))
                self.assertFalse(self.admit(job, ATTEMPT="3"))
                self.assertFalse(self.admit(job, BUDGET="failure"))
                self.assertFalse(self.admit(job, DRAFT="true"))
                self.assertFalse(self.admit(job, CHANGES="cancelled", RUST=""))
                self.assertTrue(self.admit(job, RUST="false"))


if __name__ == "__main__":
    unittest.main()
