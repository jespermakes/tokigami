#!/usr/bin/env python3
"""Rebuild contributors/contributors.json, the commit credits the About window bakes in.

    python3 scripts/contributors.py            # rewrite contributors/contributors.json from HEAD
    python3 scripts/contributors.py --check    # exit 1 if the file still counts FilmCraft's repo

Tokigami's history starts with FilmCraft's. The file keeps FilmCraft's credits as they stood at the
commit its own release job last counted (`upstream.head`), and adds every commit after that one
that HEAD reaches: the FilmCraft commits we merged later and all of Tokigami's own. Nobody who
came before is dropped.

A commit counts for a GitHub username when its author address is a GitHub noreply address
(`123+name@users.noreply.github.com`), or when the same author name signed another commit with
one. Other commits are counted in `unattributed_commits`, never guessed. Models are counted from
`Co-Authored-By:` lines that name a known model. A `people.toml` entry is marked verified
(`people_entry`) when that person committed to `contributors/people.toml` themselves, or when
FilmCraft's own count had already verified it.

The release runs this before it builds, so every release credits the people in it.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from datetime import datetime, timezone

REPO = "jespermakes/tokigami"
FILE = os.path.join("contributors", "contributors.json")
NOREPLY = re.compile(r"^(?:\d+\+)?(?P<login>[A-Za-z0-9][A-Za-z0-9-]*(?:\[bot\])?)@users\.noreply\.github\.com$", re.I)
PR = re.compile(r"\(#(\d+)\)\s*$")
SEP = "\x1e"


def git(args: list[str], cwd: str) -> str:
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout


def login_of(email: str) -> str | None:
    m = NOREPLY.match(email.strip())
    return m.group("login") if m else None


def model_of(name: str) -> dict | None:
    """A Co-Authored-By name as a model row id, or None for a person."""
    n = re.sub(r"\s*\(.*\)\s*$", "", name.strip())
    m = re.match(r"^Claude(?:\s+(?P<family>[A-Za-z]+))?(?:\s+(?P<version>\d+(?:\.\d+)*))?$", n)
    if m:
        family, version = m.group("family"), m.group("version") or ""
        model = f"Claude {family}" if family else "Claude"
        rid = "anthropic/claude" + (f"-{family.lower()}" if family else "") + (f"/{version}" if version else "")
        return {"id": rid, "company": "Anthropic", "model": model, "version": version}
    if re.match(r"^(OpenAI\s+)?Codex$", n):
        return {"id": "openai/codex", "company": "OpenAI", "model": "Codex", "version": ""}
    m = re.match(r"^GPT-(?P<rest>\S+)$", n)
    if m:
        return {"id": f"openai/gpt-{m.group('rest').lower()}", "company": "OpenAI", "model": n, "version": ""}
    m = re.match(r"^Gemini(?:\s+(?P<rest>.+))?$", n)
    if m:
        return {"id": "google/gemini" + (f"/{m.group('rest').lower()}" if m.group("rest") else ""),
                "company": "Google", "model": n, "version": ""}
    return None


def iso(ts: str) -> str:
    return datetime.fromisoformat(ts).astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def read_commits(root: str, since: str | None, head: str) -> list[dict]:
    rng = f"{since}..{head}" if since else head
    fmt = SEP + "%H%x00%an%x00%ae%x00%aI%x00%s%x00%(trailers:key=Co-Authored-By,valueonly,separator=%x01)"
    out = git(["log", "--no-merges", "--numstat", f"--format={fmt}", rng], root)
    commits = []
    for chunk in out.split(SEP)[1:]:
        head_line, _, stats = chunk.partition("\n")
        sha, name, email, date, subject, coauthors = head_line.split("\x00")
        added = deleted = badd = 0
        files = []
        for line in stats.splitlines():
            parts = line.split("\t")
            if len(parts) != 3:
                continue
            a, d, path = parts
            files.append(path)
            if a == "-":
                badd += 1  # git cannot tell a binary add from a delete; both count here
            else:
                added += int(a)
                deleted += int(d)
        commits.append({"sha": sha, "name": name, "email": email, "date": iso(date), "subject": subject,
                        "coauthors": [c for c in coauthors.split("\x01") if c.strip()],
                        "added": added, "deleted": deleted, "binary_added": badd, "binary_deleted": 0,
                        "files": files})
    return commits


def people_logins(root: str) -> set[str]:
    path = os.path.join(root, "contributors", "people.toml")
    try:
        text = open(path, encoding="utf-8").read()
    except OSError:
        return set()
    return set(re.findall(r"^\[people\.([^\]]+)\]", text, re.M))


def build(root: str, previous: dict, head: str = "HEAD") -> dict:
    up = previous.get("upstream") or {
        "repo": previous.get("repo", "storytold/filmcraft"), "head": previous.get("head"),
        "head_date": previous.get("head_date"), "commits": previous.get("commits", 0),
        "unattributed_commits": previous.get("unattributed_commits", 0),
        "contributors": previous.get("contributors", []), "models": previous.get("models", []),
    }
    since = up.get("head")
    if since:
        try:
            git(["cat-file", "-e", f"{since}^{{commit}}"], root)
        except subprocess.CalledProcessError:
            sys.exit(f"contributors: upstream head {since} is not in this clone; fetch the full history")
    commits = read_commits(root, since, head)

    # GitHub usernames ignore case: one person, one row, in the spelling the credits had first.
    spelling: dict[str, str] = {r["login"].lower(): r["login"] for r in up["contributors"]}
    for c in commits:
        lg = login_of(c["email"])
        if lg:
            spelling.setdefault(lg.lower(), lg)

    by_name: dict[str, str] = {}
    for c in commits:
        lg = login_of(c["email"])
        if lg:
            by_name.setdefault(c["name"].strip().lower(), spelling[lg.lower()])

    rows = {r["login"]: dict(r) for r in up["contributors"]}
    prs: dict[str, set[str]] = {}
    unattributed = 0
    people = people_logins(root)
    verified = {r["login"] for r in up["contributors"] if r.get("people_entry")}
    for c in commits:
        lg = login_of(c["email"]) or by_name.get(c["name"].strip().lower())
        if not lg:
            unattributed += 1
            continue
        lg = spelling[lg.lower()]
        r = rows.setdefault(lg, {"login": lg, "people_entry": False, "github_name": None, "prs": 0,
                                 "commits": 0, "lines_added": 0, "lines_deleted": 0, "binary_added": 0,
                                 "binary_deleted": 0, "first_commit": c["date"], "last_commit": c["date"]})
        r["commits"] += 1
        r["lines_added"] += c["added"]
        r["lines_deleted"] += c["deleted"]
        r["binary_added"] += c["binary_added"]
        r["binary_deleted"] += c["binary_deleted"]
        r["first_commit"] = min(r["first_commit"] or c["date"], c["date"])
        r["last_commit"] = max(r["last_commit"] or c["date"], c["date"])
        m = PR.search(c["subject"])
        if m:
            prs.setdefault(lg, set()).add(m.group(1))
        if "contributors/people.toml" in c["files"] and lg in people:
            verified.add(lg)
    for lg, nums in prs.items():
        rows[lg]["prs"] = rows[lg].get("prs", 0) + len(nums)
    for lg, r in rows.items():
        r["people_entry"] = lg in verified and lg in people

    models = {m["id"]: dict(m) for m in up["models"]}
    for c in commits:
        seen = set()
        for co in c["coauthors"]:
            info = model_of(co.split("<")[0])
            if not info or info["id"] in seen:
                continue
            seen.add(info["id"])
            m = models.setdefault(info["id"], {**info, "commits": 0, "lines_added": 0, "lines_deleted": 0})
            m["commits"] += 1
            m["lines_added"] += c["added"]
            m["lines_deleted"] += c["deleted"]

    head_sha = git(["rev-parse", head], root).strip()
    head_date = iso(git(["log", "-1", "--format=%cI", head], root).strip())
    contributors = sorted(rows.values(), key=lambda r: (-r["commits"], r["login"].lower()))
    return {
        "schema": 1,
        "repo": REPO,
        "branch": git(["rev-parse", "--abbrev-ref", head], root).strip() if head == "HEAD" else head,
        "head": head_sha,
        "head_date": head_date,
        "commits": up.get("commits", 0) + len(commits),
        "unattributed_commits": up.get("unattributed_commits", 0) + unattributed,
        "contributors": contributors,
        "models": sorted(models.values(), key=lambda m: (-m["commits"], m["id"])),
        "upstream": up,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--root", default=".", help="the clone (default: here)")
    ap.add_argument("--check", action="store_true", help="say how many commits the file is behind HEAD; exit 1 only if it still counts FilmCraft's repository")
    args = ap.parse_args()
    path = os.path.join(args.root, FILE)
    previous = json.load(open(path, encoding="utf-8"))
    if args.check:
        head = git(["rev-parse", "HEAD"], args.root).strip()
        if previous.get("repo") != REPO:
            print(f"contributors: {FILE} still counts {previous.get('repo')}; run scripts/contributors.py")
            return 1
        behind = int(git(["rev-list", "--count", "--no-merges", f"{previous['head']}..{head}"], args.root))
        print(f"contributors: {behind} commits since the file was made")
        return 0
    data = build(args.root, previous)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"contributors: {len(data['contributors'])} people, {len(data['models'])} models, "
          f"{data['commits']} commits, {data['unattributed_commits']} without a GitHub username")
    return 0


if __name__ == "__main__":
    sys.exit(main())
