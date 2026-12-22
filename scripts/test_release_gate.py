"""Tests for the release gate (scripts/release_gate.py) and the release workflow's credits step.

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import release_gate as gate  # noqa: E402

WORKFLOWS = os.path.join(HERE, "..", ".github", "workflows")


def read(name):
    with open(os.path.join(WORKFLOWS, name), encoding="utf-8") as f:
        return f.read()


def jobs(build="success", **over):
    """A run's jobs. BUILD is the conclusion of the steps that do the work; OVER replaces a job's."""
    out = {n: {"name": n, "conclusion": "success", "steps": [{"name": s, "conclusion": build}]}
           for n, s in gate.BUILDS.items()}
    for n in ("leak guard", "workflows"):
        out[n] = {"name": n, "conclusion": "success", "steps": []}
    for name, conclusion in over.items():
        out[name]["conclusion"] = conclusion
    return out


NOT_BUILT = jobs(build="skipped")  # today's CI on a docs-only push: green, every real step skipped
ARM_SKIPPED = jobs(build="skipped", **{"clippy (aarch64)": "skipped", "test (aarch64)": "skipped"})


class Fake(gate.GitHub):
    """GitHub's answers, below the filtering, so `runs` and `jobs` themselves are tested."""

    def __init__(self):
        super().__init__("o/r")
        self.all = []

    def run(self, sha, js, conclusion="success", status="completed", event="push", branch="main"):
        n = len(self.all) + 1
        self.all.append(({"id": n, "run_number": n, "head_sha": sha, "event": event, "status": status,
                          "head_branch": branch,
                          "conclusion": conclusion, "html_url": f"run-{n}"}, js))

    def get(self, path):
        if "/runs?head_sha=" in path:
            sha = re.search(r"head_sha=(\w+)", path)[1]
            found = [r for r, _ in self.all if r["head_sha"] == sha]
            return {"total_count": len(found), "workflow_runs": found}
        js = list(self.all[int(re.search(r"runs/(\d+)/jobs", path)[1]) - 1][1].values())
        return {"total_count": len(js), "jobs": js}


class Gate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name
        self.git("init", "-q", "-b", "main")
        self.hub = Fake()
        self.source = self.commit("src/lib.rs", 'const A: &str = include_str!("../docs/embedded.txt");')

    def git(self, *args):
        env = dict(os.environ, GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1")
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args], cwd=self.root,
                              check=True, capture_output=True, text=True, env=env).stdout.strip()

    def commit(self, path, text):
        full = os.path.join(self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)
        self.git("add", "-A")
        self.git("commit", "-qm", path)
        return self.git("rev-parse", "HEAD")

    def refused(self, sha, why):
        bad, _ = gate.problems(self.root, self.hub, sha, "main")
        self.assertTrue(any(why in b for b in bad), f"{why!r} not in {bad}")

    def allowed(self, sha):
        self.assertEqual(gate.problems(self.root, self.hub, sha, "main")[0], [])

    def test_a_commit_whose_own_run_built_is_allowed(self):
        self.hub.run(self.source, jobs())
        self.allowed(self.source)

    def test_only_the_run_on_main_speaks_for_the_commit_itself(self):
        self.hub.run(self.source, jobs())
        self.hub.run(self.source, jobs(), conclusion="cancelled", branch="next")
        self.allowed(self.source)
        self.hub = Fake()
        self.hub.run(self.source, jobs(), branch="next")
        self.refused(self.source, "never ran on this commit on main")

    def test_green_checks_that_built_nothing_are_refused(self):
        for js in (NOT_BUILT, ARM_SKIPPED):
            with self.subTest(arm=js["test (aarch64)"]["conclusion"]):
                self.hub = Fake()
                self.hub.run(self.source, js)
                self.refused(self.source, "built nothing")

    def test_a_docs_commit_stands_on_the_build_before_it(self):
        self.hub.run(self.source, jobs())
        self.commit("docs/a.txt", "a")
        tip = self.commit("site/b.astro", "b")
        for js in (NOT_BUILT, ARM_SKIPPED):
            self.hub.run(tip, js)
            self.allowed(tip)

    def test_source_changed_since_the_build_is_refused(self):
        for path in ("src/other.rs", "docs/embedded.txt", "Cargo.lock", ".github/workflows/tokigami-ci.yml"):
            with self.subTest(path=path):
                self.hub = Fake()
                self.hub.run(self.git("rev-parse", "HEAD"), jobs())
                self.commit(path, path)
                tip = self.commit("docs/a.txt", path)
                self.hub.run(tip, NOT_BUILT)
                self.refused(tip, "built nothing")

    def test_source_moved_into_docs_is_a_source_change(self):
        self.commit("src/gone.txt", "same text")
        self.hub.run(self.git("rev-parse", "HEAD"), jobs())
        os.makedirs(os.path.join(self.root, "docs"))
        self.git("mv", "src/gone.txt", "docs/gone.txt")
        self.git("commit", "-qm", "move")
        tip = self.git("rev-parse", "HEAD")
        self.hub.run(tip, NOT_BUILT)
        self.refused(tip, "built nothing")

    def test_a_merge_stands_on_the_branch_it_brought(self):
        self.git("switch", "-qc", "next")
        built = self.commit("src/new.rs", "new")
        self.hub.run(built, jobs())
        self.git("switch", "-q", "main")
        self.git("merge", "-q", "--no-ff", "-m", "release", "next")
        tip = self.git("rev-parse", "HEAD")
        self.hub.run(tip, NOT_BUILT)
        self.allowed(tip)

    def test_a_red_run_in_between_is_not_stepped_over(self):
        self.hub.run(self.source, jobs())
        red = self.commit("docs/a.txt", "a")
        self.hub.run(red, jobs(), conclusion="failure")
        tip = self.commit("docs/b.txt", "b")
        self.hub.run(tip, NOT_BUILT)
        self.refused(tip, "red")

    def test_a_cancelled_run_in_between_says_nothing(self):
        self.hub.run(self.source, jobs())
        self.hub.run(self.commit("docs/a.txt", "a"), jobs(build="cancelled"), conclusion="cancelled")
        tip = self.commit("docs/b.txt", "b")
        self.hub.run(tip, NOT_BUILT)
        self.allowed(tip)

    def test_every_required_check_must_be_there_and_green(self):
        for name in gate.REQUIRED:
            for conclusion in (None, "failure"):
                with self.subTest(name=name, conclusion=conclusion):
                    self.hub = Fake()
                    js = jobs()
                    if conclusion is None:
                        del js[name]
                    else:
                        js[name]["conclusion"] = conclusion
                    self.hub.run(self.source, js)
                    self.refused(self.source, name)

    def test_the_newest_run_on_the_commit_decides(self):
        self.hub.run(self.source, jobs())
        self.hub.run(self.source, jobs(), conclusion=None, status="in_progress")
        self.refused(self.source, "not finished")

    def test_a_pull_request_run_is_no_proof(self):
        self.hub.run(self.source, jobs(), event="pull_request")
        self.refused(self.source, "never ran")

    def test_a_commit_off_main_is_refused(self):
        self.git("switch", "-qc", "side")
        side = self.commit("docs/a.txt", "a")
        self.hub.run(side, jobs())
        self.refused(side, "not on main")

    def test_an_answer_that_cannot_be_read_is_a_no(self):
        self.hub.run(self.source, jobs())
        for answer in ({}, {"message": "Not Found"}, {"total_count": 200, "workflow_runs": []},
                       {"total_count": 1, "workflow_runs": [{"head_sha": self.source, "event": "push"}]}):
            with self.subTest(answer=answer):
                self.hub.get = lambda path, a=answer: a
                self.assertTrue(gate.problems(self.root, self.hub, self.source, "main")[0])


class Workflows(unittest.TestCase):
    def test_the_gate_knows_the_jobs_and_steps_of_the_ci_workflow(self):
        ci = read("tokigami-ci.yml")
        names = set(re.findall(r"^    name: (.+)$", ci, re.M))
        for n in list(names):
            names |= {n.replace("${{ matrix.arch }}", arch) for arch in ("x86_64", "aarch64")}
            # ${{ BASE is next && 'one name' || 'another' }}: a push has no base, so it gets the last
            names |= set(re.findall(r"\|\| '([^']+)' \}\}$", n))
        self.assertLessEqual(set(gate.REQUIRED), names)
        for step in set(gate.BUILDS.values()):
            command = step.removeprefix("Run ")
            self.assertRegex(ci, rf"(?m)^\s+(- )?{'name' if command == step else 'run'}: {re.escape(command)}$")

    def test_a_release_without_the_credits_script_fails_also_on_a_dry_run(self):
        step = re.search(r"^      - name: Credits\n.*?^        run: \|\n(.*?)(?=^      - )", read("tokigami-release.yml"),
                         re.M | re.S)
        self.assertIsNotNone(step)
        with tempfile.TemporaryDirectory() as empty:
            for event in ("push", "workflow_dispatch"):
                r = subprocess.run(["bash", "-e", "-c", textwrap.dedent(step[1])], cwd=empty, capture_output=True,
                                   text=True, env=dict(os.environ, EVENT=event))
                self.assertNotEqual(r.returncode, 0, event)
                self.assertIn("::error::", r.stdout)


if __name__ == "__main__":
    unittest.main()
