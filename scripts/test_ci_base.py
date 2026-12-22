"""Tests for the proven base of a push (scripts/ci_base.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_base  # noqa: E402

GREEN = dict.fromkeys(["budget", "changes", "leak guard", "workflows", *sum(ci_base.GROUPS.values(), ())], "success")


def run(sha, conclusion="success", event="push", **jobs):
    named = {"clippy_arm": "clippy (aarch64)", "test_x86": "test (x86_64)", "test_arm": "test (aarch64)"}
    return {"id": sha, "head_sha": sha, "conclusion": conclusion, "event": event,
            "jobs": {**GREEN, **{named.get(k, k): v for k, v in jobs.items()}}}


def proven(*runs, ancestors=None):
    return ci_base.proven(runs, lambda r: r["jobs"], lambda sha: ancestors is None or sha in ancestors)


class Base(unittest.TestCase):
    def test_a_red_check_that_is_not_required_does_not_unprove_the_build(self):
        got = proven(run("new", "failure", assets="failure"), run("old"))
        self.assertEqual(got, {"build": "new", "assets": "old", "deps": "new"})

    def test_a_red_or_refused_build_is_not_proven(self):
        for bad in ({"test_x86": "failure"}, {"clippy_arm": "failure"}, {"budget": "failure", "test_x86": "failure"}):
            with self.subTest(bad):
                self.assertEqual(proven(run("new", "failure", **bad), run("old"))["build"], "old")

    def test_a_skip_counts_only_when_the_change_was_classified(self):
        skipped = {"clippy_arm": "skipped", "test_arm": "skipped"}
        self.assertEqual(proven(run("new", **skipped), run("old"))["build"], "new")
        self.assertEqual(proven(run("new", "failure", changes="failure", **skipped), run("old"))["build"], "old")
        self.assertEqual(proven(run("new", "cancelled", **skipped), run("old"))["build"], "old")

    def test_a_pr_run_proves_nothing_for_the_branch(self):
        self.assertEqual(proven(run("new", event="pull_request"), run("old"))["build"], "old")

    def test_a_commit_that_is_not_in_the_history_is_no_base(self):
        self.assertEqual(proven(run("gone"), run("old"), ancestors={"old"})["build"], "old")

    def test_runs_of_the_older_workflow_prove_nothing(self):
        old = run("old")
        del old["jobs"]["budget"]
        self.assertIsNone(proven(old)["build"])

    def test_no_run_yet(self):
        self.assertEqual(proven(), {"build": None, "assets": None, "deps": None})


if __name__ == "__main__":
    unittest.main()
