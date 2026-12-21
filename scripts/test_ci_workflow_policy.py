"""Tests for the workflow policy (scripts/ci_workflow_policy.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_workflow_policy as pol  # noqa: E402

GOOD = """name: x
on:
  push:
    branches: [main]
permissions:
  contents: read
jobs:
  a:
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    steps:
      - uses: actions/checkout@08eba0b27e820071cde6df949e0beb9ba4906955 # v4.3.0
      - run: echo hi
"""
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".github", "workflows")


class Policy(unittest.TestCase):
    def findings(self, text, name="tokigami-x.yml"):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, name)
            with open(p, "w") as f:
                f.write(text)
            return pol.check_file(p)

    def test_good_passes(self):
        self.assertEqual(self.findings(GOOD), [])

    def test_foreign_name(self):
        self.assertTrue(self.findings(GOOD, "ci.yml"))

    def test_unpinned_action(self):
        self.assertTrue(self.findings(GOOD.replace("@08eba0b27e820071cde6df949e0beb9ba4906955", "@v4")))

    def test_pull_request_target(self):
        self.assertTrue(self.findings(GOOD.replace("  push:", "  pull_request_target:")))

    def test_write_permission(self):
        self.assertTrue(self.findings(GOOD.replace("contents: read", "contents: write")))
        self.assertTrue(self.findings(GOOD.replace("  contents: read", "  write-all").replace("permissions:\n", "permissions:")))

    def test_missing_timeout(self):
        self.assertTrue(self.findings(GOOD.replace("    timeout-minutes: 5\n", "")))

    def test_a_required_check_that_can_be_skipped(self):
        with open(os.path.join(ROOT, pol.CI)) as f:
            text = f.read()
        self.assertEqual(self.findings(text, pol.CI), [])
        one_name = "${{ github.base_ref == 'next' && 'test (aarch64, next)' || 'test (aarch64)' }}"
        for old, new in ((one_name, "test (aarch64)"), ("name: workflows\n", "name: workflows\n    if: false\n"),
                         ("name: workflows\n", "name: lint\n"), ("if: ${{ always() }}", "if: ${{ !cancelled() }}")):
            with self.subTest(old=old):
                self.assertIn(old, text)
                self.assertTrue(self.findings(text.replace(old, new), pol.CI))

    def test_our_workflows_pass(self):
        self.assertEqual(pol.main([ROOT]), 0)


if __name__ == "__main__":
    unittest.main()
