"""Tests for the leak guard (scripts/leak_guard.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'

Each test makes a tiny repo: a base commit on main, then a branch with the change under test.
"""
import hashlib
import io
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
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

    def commit(self, files, msg, delete=()):
        for rel in delete:
            self.git("rm", "-q", rel)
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
            old, sys.stdout = sys.stdout, io.StringIO()
            try:
                return leak_guard.main(["--base", "main", "--allow", self.allow, *extra])
            finally:
                self.out, sys.stdout = sys.stdout.getvalue(), old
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

    def test_house_doc_path_blocks(self):
        self.assertBlocks("// see docs/" + "hyprcut/load-meter.md\n")

    def test_house_doc_fingerprint_allows_one_note_not_the_folder(self):
        note = "docs/" + "hyprcut/load-meter.md"
        with open(self.allow, "w") as f:
            f.write("src/b.rs house doc path %s  # already public\n" % self.fp(note))
        self.commit({"src/b.rs": "// see " + note + "\n"}, "known")
        self.assertEqual(self.run_guard(), 0)
        self.commit({"src/b.rs": "// see " + note.replace("load", "other") + "\n"}, "another note")
        self.assertEqual(self.run_guard(), 1)

    def test_public_doc_path_passes(self):
        self.commit({"src/b.rs": "// see docs/tokigami/licences.md\n"}, "doc link")
        self.assertEqual(self.run_guard(), 0)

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

    def test_home_path_without_trailing_slash_blocks(self):
        for text in ("cd /home/somebody", "/home/somebody is it", 'p = "/home/somebody"', "'/Users/somebody'",
                     "a /home/somebody, b", "PATH=/home/somebody:/bin", "(see /Users/somebody)"):
            with self.subTest(text=text):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks(text + "\n")

    def test_placeholder_home_without_trailing_slash_passes(self):
        self.commit({"docs/x.md": "cd /home/user\nor /home/<you>, then /Users/$USER and (/home/runner)\n"}, "doc")
        self.assertEqual(self.run_guard(), 0)

    def test_removable_media_mounts_block(self):
        for text in ("open /run/media/somebody/bigdrive/clip", "open /media/somebody/bigdrive"):
            with self.subTest(text=text):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks(text + "\n")
                self.assertIn("mounted drive path", self.out)

    def test_placeholder_media_mounts_and_media_crate_pass(self):
        self.commit({"docs/x.md": "/media/user/disk and /run/media/$USER/disk; see crates/media/src/lib.rs\n"}, "doc")
        self.assertEqual(self.run_guard(), 0)

    def test_modern_openai_keys_block(self):
        for prefix in ("sk-" + "proj-", "sk-" + "svcacct-"):
            with self.subTest(prefix=prefix):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks("key = " + prefix + "Ab_9-" * 5 + "\n")
                self.assertIn("secret", self.out)

    def test_env_file_blocks(self):
        for name in (".env", "config/.env.local"):
            with self.subTest(name=name):
                self.git("reset", "-q", "--hard", "main")
                self.assertBlocks("A=1\n", path=name)
                self.assertIn("env file", self.out)

    def test_env_templates_pass(self):
        self.commit({".env.example": "A=\n", "x/.env.sample": "A=\n", ".env.template": "A=\n"}, "templates")
        self.assertEqual(self.run_guard(), 0)

    def test_env_file_added_then_deleted_passes(self):
        self.commit({".env": "A=1\n"}, "oops")
        self.commit({}, "remove it", delete=[".env"])
        self.assertEqual(self.run_guard(), 0)

    def test_media_file_added_then_deleted_passes(self):
        self.commit({"assets/take.wav": "RIFF"}, "add")
        self.commit({}, "remove", delete=["assets/take.wav"])
        self.assertEqual(self.run_guard(), 0)

    def test_media_file_added_again_after_delete_blocks(self):
        self.commit({"assets/take.wav": "RIFF"}, "add")
        self.commit({}, "remove", delete=["assets/take.wav"])
        self.commit({"assets/take.wav": "RIFF2"}, "add again")
        self.assertEqual(self.run_guard(), 1)
        self.assertIn("take.wav: media file", self.out)

    def test_media_file_deleted_then_added_back_blocks(self):
        self.git("checkout", "-q", "main")
        self.commit({"assets/take.wav": "RIFF"}, "on main")
        self.git("checkout", "-q", "work")
        self.git("reset", "-q", "--hard", "main")
        self.commit({}, "remove", delete=["assets/take.wav"])
        self.commit({"assets/take.wav": "RIFF2"}, "new take")
        self.assertEqual(self.run_guard(), 1)

    def fp(self, text):
        return "sha256:" + hashlib.sha256(text.encode("utf-8")).hexdigest()

    def test_fingerprint_allows_only_that_value(self):
        with open(self.allow, "w") as f:
            f.write("src/b.rs home path %s  # a doc example\n" % self.fp("/home/somebody"))
        self.commit({"src/b.rs": "x /home/somebody/a\n"}, "ok")
        self.assertEqual(self.run_guard(), 0)
        self.commit({"src/b.rs": "x /home/somebody/a and /home/another/b\n"}, "other")
        self.assertEqual(self.run_guard(), 1)

    def test_fingerprint_cli(self):
        old, sys.stdout = sys.stdout, io.StringIO()
        try:
            self.assertEqual(leak_guard.main(["--fingerprint", "abc"]), 0)
        finally:
            out, sys.stdout = sys.stdout.getvalue(), old
        self.assertEqual(out.strip(), self.fp("abc"))
        self.assertEqual(leak_guard.fingerprint("abc"), self.fp("abc"))

    def test_new_wildcard_entry_ignored_with_base_allow(self):
        base = os.path.join(self.repo, ".base-allow")
        open(base, "w").close()
        with open(self.allow, "w") as f:
            f.write("src/* home path  # sneaked in\n")
        self.commit({"src/b.rs": "/home/somebody/x\n"}, "change")
        self.assertEqual(self.run_guard(), 0)
        self.assertEqual(self.run_guard("--base-allow", base), 1)
        self.assertIn("ignored new allowlist entry", self.out)

    def test_wildcard_entry_in_base_allow_is_honoured(self):
        base = os.path.join(self.repo, ".base-allow")
        with open(base, "w") as f:
            f.write("src/* home path  # trusted\n")
        self.commit({"src/b.rs": "/home/somebody/x\n"}, "change")
        self.assertEqual(self.run_guard("--base-allow", base), 0)

    def test_new_exact_fingerprinted_entry_used_and_shown(self):
        base = os.path.join(self.repo, ".base-allow")
        open(base, "w").close()
        with open(self.allow, "w") as f:
            f.write("src/b.rs home path %s  # example\n" % self.fp("/home/somebody"))
        self.commit({"src/b.rs": "/home/somebody/x\n"}, "change")
        self.assertEqual(self.run_guard("--base-allow", base), 0)
        self.assertIn("new allowlist entry, review it", self.out)


class Script(unittest.TestCase):
    """scripts/leak-guard.sh: the default base and --install."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = self.tmp.name
        for args in (("init", "-q", "-b", "work"), ("config", "user.name", "test"),
                     ("config", "user.email", "test@example.invalid")):
            self.git(*args)
        with open(os.path.join(self.repo, "a.rs"), "w") as f:
            f.write(CLEAN)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True)

    def sh(self, *args, **env):
        e = {k: v for k, v in os.environ.items() if not k.startswith("LEAK_GUARD_")}
        e.update(env)
        return subprocess.run(["bash", os.path.join(HERE, "leak-guard.sh"), *args], cwd=self.repo,
                              env=e, capture_output=True, text=True)

    def test_default_base_is_next_without_main(self):
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")
        r = self.sh()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_default_base_follows_remote_head(self):
        self.git("update-ref", "refs/remotes/origin/trunk", "HEAD")
        self.git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk")
        self.assertEqual(self.sh().returncode, 0)

    def test_default_base_from_env(self):
        self.git("branch", "elsewhere")
        self.assertEqual(self.sh(LEAK_GUARD_BASE="elsewhere").returncode, 0)

    def test_install_sees_house_hook(self):
        hook = os.path.join(self.repo, ".git", "hooks", "pre-push")
        with open(hook, "w") as f:
            f.write("#!/bin/sh\n# tokigami house pre-push (runs scripts/leak_guard.py)\n")
        r = self.sh("--install")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("already runs this guard", r.stdout)

    def commit(self, files, msg="change"):
        for rel, text in files.items():
            p = os.path.join(self.repo, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", msg)

    def test_manual_base_covers_every_commit_of_the_branch(self):
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")
        self.commit({"src/b.rs": "// /home/somebody/x\n"})
        self.commit({"src/c.rs": CLEAN})
        base = self.sh("--manual-base").stdout.strip()
        r = self.sh("--trusted", base, "--base", base)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        # The same commits on next itself: compared with main.
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")
        base = self.sh("--manual-base").stdout.strip()
        self.assertEqual(self.sh("--trusted", base, "--base", base).returncode, 1)
        # Everywhere already: still a base git can read.
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        base = self.sh("--manual-base").stdout.strip()
        self.assertEqual(self.sh("--trusted", base, "--base", base).returncode, 0)

    def test_trusted_ref_that_does_not_exist_is_an_error(self):
        self.assertEqual(self.sh("--trusted", "origin/nope", "--base", "HEAD").returncode, 2)

    def test_ci_local_does_not_trust_the_branchs_own_allowlist(self):
        # The real ci_local.sh in a small repo, with cargo and the linters stubbed out.
        for f in ("ci_local.sh", "ci_select.py", "ci_workflow_policy.py", "leak-guard.sh", "leak_guard.py"):
            os.makedirs(os.path.join(self.repo, "scripts"), exist_ok=True)
            shutil.copy(os.path.join(HERE, f), os.path.join(self.repo, "scripts", f))
        self.commit({"scripts/leak-guard-allow.txt": "", ".github/workflows/.keep": "", ".gitignore": "target\n"})
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")
        self.commit({"scripts/leak-guard-allow.txt": "src/* *  # sneaked in\n", "src/b.rs": "// /home/somebody/x\n"})
        with tempfile.TemporaryDirectory() as stubs:
            for name, rc in (("cargo", 1), ("shellcheck", 0), ("actionlint", 0), ("rustc", 0)):
                p = os.path.join(stubs, name)
                with open(p, "w") as f:
                    f.write(f"#!/bin/sh\nexit {rc}\n")
                os.chmod(p, 0o755)
            r = subprocess.run(["bash", "scripts/ci_local.sh"], cwd=self.repo, capture_output=True, text=True,
                               env=dict(os.environ, PATH=stubs + os.pathsep + os.environ["PATH"]))
        self.assertRegex(r.stdout, r"(?m)^leak guard +FAIL", r.stderr)
        self.assertIn("ignored new allowlist entry", r.stdout)


if __name__ == "__main__":
    unittest.main()
