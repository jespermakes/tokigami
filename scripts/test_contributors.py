"""Tests for the credits count (scripts/contributors.py).

    python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import contributors  # noqa: E402


def run(cwd, *args, env=None):
    subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, env=env)


def commit(cwd, name, email, path, text, message):
    with open(os.path.join(cwd, path), "a", encoding="utf-8") as f:
        f.write(text)
    run(cwd, "add", path)
    env = {**os.environ, "GIT_AUTHOR_NAME": name, "GIT_AUTHOR_EMAIL": email,
           "GIT_COMMITTER_NAME": name, "GIT_COMMITTER_EMAIL": email}
    run(cwd, "commit", "-q", "-m", message, env=env)
    return subprocess.run(["git", "rev-parse", "HEAD"], cwd=cwd, check=True, capture_output=True,
                          text=True).stdout.strip()


class Credits(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name
        run(self.root, "init", "-q")
        os.makedirs(os.path.join(self.root, "contributors"))
        open(os.path.join(self.root, "contributors", "people.toml"), "w").close()
        self.base = commit(self.root, "Old Hand", "1+oldhand@users.noreply.github.com", "a.txt", "a\n",
                           "start")
        self.previous = {"schema": 1, "repo": "storytold/filmcraft", "head": self.base,
                         "head_date": "2026-10-10T00:00:00Z", "commits": 1, "unattributed_commits": 0,
                         "contributors": [{"login": "oldhand", "people_entry": False, "github_name": None,
                                           "prs": 1, "commits": 1, "lines_added": 1, "lines_deleted": 0,
                                           "binary_added": 0, "binary_deleted": 0,
                                           "first_commit": "2026-10-01T00:00:00Z",
                                           "last_commit": "2026-10-01T00:00:00Z"}],
                         "models": []}

    def tearDown(self):
        self.tmp.cleanup()

    def test_a_new_contributor_appears_and_the_old_ones_stay(self):
        commit(self.root, "New Person", "42+newperson@users.noreply.github.com", "b.txt", "b\nb\n",
               "#3: Fix: something (#4)\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>")
        data = contributors.build(self.root, self.previous)
        logins = {r["login"]: r for r in data["contributors"]}
        self.assertIn("newperson", logins)
        self.assertIn("oldhand", logins)
        self.assertEqual(data["repo"], "jespermakes/tokigami")
        self.assertIn("anthropic/claude-opus/5.5", {m["id"] for m in data["models"]})
        self.assertGreater(data["commits"], self.previous["commits"])

    def test_an_address_without_a_username_is_not_guessed(self):
        commit(self.root, "Someone", "someone@example.org", "c.txt", "c\n", "change")
        data = contributors.build(self.root, self.previous)
        self.assertNotIn("someone", {r["login"] for r in data["contributors"]})
        self.assertGreater(data["unattributed_commits"], 0)

    def test_one_person_in_two_spellings_is_one_row(self):
        commit(self.root, "Old Hand", "1+OldHand@users.noreply.github.com", "b.txt", "b\n", "x")
        commit(self.root, "New Person", "42+NewPerson@users.noreply.github.com", "b.txt", "b\n", "y")
        commit(self.root, "New Person", "42+newperson@users.noreply.github.com", "b.txt", "b\n", "z")
        logins = [r["login"] for r in contributors.build(self.root, self.previous)["contributors"]]
        self.assertIn("oldhand", logins)
        self.assertEqual(len(logins), len({lg.lower() for lg in logins}), logins)

    def test_running_twice_counts_nothing_twice(self):
        commit(self.root, "New Person", "42+newperson@users.noreply.github.com", "b.txt", "b\n", "x")
        once = contributors.build(self.root, self.previous)
        twice = contributors.build(self.root, once)
        self.assertEqual(once["contributors"], twice["contributors"])
        self.assertEqual(once["commits"], twice["commits"])

    def test_a_people_entry_counts_only_when_its_person_added_it(self):
        people = os.path.join(self.root, "contributors", "people.toml")
        with open(people, "w") as f:
            f.write("[people.newperson]\n")
        run(self.root, "add", people)
        env = {**os.environ, "GIT_AUTHOR_NAME": "Other", "GIT_AUTHOR_EMAIL": "7+other@users.noreply.github.com",
               "GIT_COMMITTER_NAME": "Other", "GIT_COMMITTER_EMAIL": "7+other@users.noreply.github.com"}
        run(self.root, "commit", "-q", "-m", "someone else adds a name", env=env)
        commit(self.root, "New Person", "42+newperson@users.noreply.github.com", "b.txt", "b\n", "x")
        data = contributors.build(self.root, self.previous)
        self.assertFalse({r["login"]: r for r in data["contributors"]}["newperson"]["people_entry"])
        commit(self.root, "New Person", "42+newperson@users.noreply.github.com", "contributors/people.toml",
               "real_name = \"New Person\"\n", "my own name")
        data = contributors.build(self.root, self.previous)
        self.assertTrue({r["login"]: r for r in data["contributors"]}["newperson"]["people_entry"])

    def test_a_person_named_in_a_co_author_line_is_not_a_model(self):
        self.assertIsNone(contributors.model_of("Brandon Thomas"))
        self.assertEqual(contributors.model_of("Codex (GPT-6)")["id"], "openai/codex")


if __name__ == "__main__":
    unittest.main()
