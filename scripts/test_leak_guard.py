"""Tests for the leak guard (scripts/leak_guard.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'

Each test makes a tiny repo: a base commit on main, then a branch with the change under test.
"""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import leak_guard  # noqa: E402

CLEAN = "// plain code comment\n"


class Guard(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = self.tmp.name
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.invalid")
        self.commit({"src/a.rs": CLEAN}, "base")
        self.git("checkout", "-q", "-b", "work")
        self.allow = os.path.join(self.repo, ".allow")
        open(self.allow, "w").close()

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True)

    def commit(self, files, msg):
        for rel, text in files.items():
            p = os.path.join(self.repo, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", msg)

    def run_guard(self, *extra):
        cwd = os.getcwd()
        os.chdir(self.repo)
        try:
            with open(os.devnull, "w") as null:
                old, sys.stdout = sys.stdout, null
                try:
                    return leak_guard.main(["--base", "main", "--allow", self.allow, *extra])
                finally:
                    sys.stdout = old
        finally:
            os.chdir(cwd)

    def assertBlocks(self, text, path="src/b.rs"):
        self.commit({path: text}, "change")
        self.assertEqual(self.run_guard(), 1, text)

    def test_clean_change_passes(self):
        self.commit({"src/b.rs": CLEAN}, "Add b")
        self.assertEqual(self.run_guard(), 0)

    def test_private_paths_block(self):
        for text in ("open /home/somebody/films/x.fcproj", "see /Users/somebody/Movies/",
                     r"C:\Users\Somebody\Videos\x", "load /mnt/bigdrive/footage",
                     "smb://workstation-7/share"):
            with self.subTest(text=text):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks(text + "\n")

    def test_placeholder_paths_pass(self):
        self.commit({"docs/x.md": "/home/user/Videos and /home/<you>/x and /mnt/c/Users and /Users/$USER/\n"}, "doc")
        self.assertEqual(self.run_guard(), 0)

    def test_secret_and_personal_email_block(self):
        for text in ("token = ghp_" + "a" * 36, "mail somebody.private@gmail.com"):
            with self.subTest(text=text):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks(text + "\n")

    def test_work_email_and_trailer_pass(self):
        self.commit({"src/b.rs": "// contact: maintainers@example.com\n"},
                    "Add b\n\nCo-authored-by: Some One <some.one@gmail.com>")
        self.assertEqual(self.run_guard(), 0)

    def test_commit_message_is_scanned(self):
        self.commit({"src/b.rs": CLEAN}, "Fix import of /home/somebody/film")
        self.assertEqual(self.run_guard(), 1)

    def test_media_file_blocks(self):
        self.assertBlocks("RIFF", path="assets/take.wav")

    def test_removed_line_passes(self):
        self.git("checkout", "-q", "main")
        self.commit({"src/old.rs": "/home/somebody/x\n"}, "old")
        self.git("checkout", "-q", "work")
        self.git("reset", "-q", "--hard", "main")
        self.commit({"src/old.rs": CLEAN}, "clean it")
        self.assertEqual(self.run_guard(), 0)

    def test_excluded_upstream_commits_are_left_out(self):
        self.git("checkout", "-q", "-b", "up", "main")
        self.commit({"src/up.rs": "// /home/codex/x\n"}, "upstream")
        self.git("checkout", "-q", "work")
        self.git("merge", "-q", "--no-edit", "up")
        self.assertEqual(self.run_guard(), 1)
        self.assertEqual(self.run_guard("--exclude", "up"), 0)

    def test_allow_file(self):
        with open(self.allow, "w") as f:
            f.write("tests/fixtures/* home path  # fixture paths\n")
        self.commit({"tests/fixtures/p.txt": "/home/somebody/x\n"}, "fixture")
        self.assertEqual(self.run_guard(), 0)

    def test_pr_text(self):
        self.commit({"src/b.rs": CLEAN}, "Add b")
        body = os.path.join(self.repo, ".body")
        with open(body, "w") as f:
            f.write("Tested on /mnt/bigdrive/clip.mov\n")
        self.assertEqual(self.run_guard("--text", body), 1)


if __name__ == "__main__":
    unittest.main()
