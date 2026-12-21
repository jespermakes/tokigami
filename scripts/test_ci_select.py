"""Tests for the CI test selection (scripts/ci_select.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_select  # noqa: E402

MEMBERS = {"time": "crates/time", "engine": "crates/engine", "ui": "crates/ui-egui",
           "app": "apps/filmcraft", "lonely": "crates/lonely"}
GRAPH = {"time": set(), "engine": {"time"}, "ui": {"engine"}, "app": {"ui"}, "lonely": set()}


def sel(*changed, embedded=lambda p: False):
    return ci_select.select(list(changed), MEMBERS, GRAPH, embedded)


class Select(unittest.TestCase):
    def test_a_change_tests_its_crate_and_everything_above_it(self):
        self.assertEqual(sel("crates/engine/src/lib.rs"), ["app", "engine", "ui"])

    def test_a_leaf_change_stays_small(self):
        self.assertEqual(sel("crates/lonely/src/lib.rs"), ["lonely"])

    def test_a_file_outside_every_crate_tests_all(self):
        for p in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".github/workflows/tokigami-ci.yml",
                  "assets/app-icon/x.png", "tools/interchange/fixtures/a.kdenlive"):
            with self.subTest(p=p):
                self.assertEqual(sel(p), "all")

    def test_docs_alone_test_nothing(self):
        self.assertEqual(sel("README.md", "docs/guide.md", "docs/images/a.png", "site/index.astro"), "none")

    def test_an_embedded_doc_tests_all(self):
        self.assertEqual(sel("docs/project-files.md", embedded=lambda p: p.endswith("project-files.md")), "all")

    def test_dev_dependents_count(self):
        graph = dict(GRAPH, lonely={"time"})  # lonely's tests use time
        self.assertIn("lonely", ci_select.select(["crates/time/src/a.rs"], MEMBERS, graph))

    def test_nested_member_folders_pick_the_deepest(self):
        members = dict(MEMBERS, inner="crates/engine/inner")
        graph = dict(GRAPH, inner=set())
        self.assertEqual(ci_select.select(["crates/engine/inner/src/a.rs"], members, graph), ["inner"])


    def test_licence_and_notice_are_docs(self):
        self.assertEqual(sel("NOTICE", "LICENSE-MIT", "LICENSE-APACHE"), "none")

    def test_a_crate_licence_file_is_not_docs(self):
        self.assertEqual(sel("crates/time/LICENSE-MIT"), ["app", "engine", "time", "ui"])


class Plan(unittest.TestCase):
    """The changes job and the test selection must agree (one classifier)."""

    def test_docs_only_plans_no_build(self):
        self.assertEqual(ci_select.plan(["README.md", "docs/a.md", "NOTICE", "site/x.astro"])["rust"], False)

    def test_plan_and_select_agree(self):
        cases = [["README.md"], ["NOTICE"], ["crates/engine/src/lib.rs"], ["crates/engine/src/notes.md"],
                 ["docs/guide.md"], ["Cargo.lock"], [".github/workflows/tokigami-release.yml"]]
        for changed in cases:
            with self.subTest(changed=changed):
                rust = ci_select.plan(changed)["rust"]
                self.assertEqual(rust, ci_select.select(changed, MEMBERS, GRAPH) != "none")

    def test_embedded_doc_is_source(self):
        self.assertTrue(ci_select.plan(["docs/project-files.md"], lambda p: True)["rust"])

    def test_arch_sensitive(self):
        for p in ("Cargo.lock", "rust-toolchain.toml", "crates/platform/src/vaapi.rs", "crates/codecs/build.rs",
                  "crates/render/src/simd_blend.rs", ".github/workflows/tokigami-ci.yml"):
            with self.subTest(p=p):
                self.assertTrue(ci_select.plan([p])["arch_sensitive"])
        for p in ("crates/ui-egui/src/panels/timeline.rs", "README.md", "assets/x.png", "crates/engine/src/session.rs",
                  "crates/engine/src/harmony.rs"):
            with self.subTest(p=p):
                self.assertFalse(ci_select.plan([p])["arch_sensitive"])

    def test_arch_code_is_found_by_what_the_file_says(self):
        # Ordinary names; one file says it only after the change, one only before it.
        fast = '#[cfg(target_arch = "x86_64")]\nfn f() { is_x86_feature_detected!("avx2"); }\n'
        plain = "fn f() {}\n"
        cases = {"after": ({"src/mix.rs": plain}, {"src/mix.rs": fast}, True),
                 "before": ({"src/mix.rs": fast}, {"src/mix.rs": plain}, True),
                 "import": ({"src/mix.rs": plain}, {"src/mix.rs": "use std::arch::asm;\n"}, True),
                 "untouched": ({"src/mix.rs": fast, "src/b.rs": plain}, {"src/b.rs": plain + plain}, False)}
        for name, (old, new, want) in cases.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as d:
                def git(*a, d=d):
                    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *a],
                                   cwd=d, check=True, capture_output=True)
                git("init", "-q", "-b", "main")
                os.mkdir(os.path.join(d, "src"))
                for files in (old, new):
                    for p, text in files.items():
                        with open(os.path.join(d, p), "w") as f:
                            f.write(text)
                    git("add", "-A")
                    git("commit", "-q", "-m", "x")
                out, cwd = io.StringIO(), os.getcwd()
                os.chdir(d)
                try:
                    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                        ci_select.main(["--base", "HEAD~1", "--plan"])
                finally:
                    os.chdir(cwd)
                self.assertEqual(json.loads(out.getvalue())["arch_sensitive"], want)


if __name__ == "__main__":
    unittest.main()
