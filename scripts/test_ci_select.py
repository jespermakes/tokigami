"""Tests for the CI test selection (scripts/ci_select.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import sys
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


if __name__ == "__main__":
    unittest.main()
