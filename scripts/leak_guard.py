#!/usr/bin/env python3
"""Leak guard: refuse a change that would publish a private path, a secret, a personal email
address or a media file. The public half of the project's leak checks; the maintainers also run a
private pre-push hook. Called by scripts/leak-guard.sh (see there for usage).

What it reads, between BASE and HEAD:
  - the lines the commits ADD (git log -p --cc: a merge shows only what its resolution added),
  - the names of the files they add or change,
  - every commit message,
  - optional extra text (the PR title and body) given with --text FILE.
Commits reachable from any --exclude REF (an upstream sync's upstream commits) are left out.
Commits are read oldest first, so a media or .env file added, deleted and added again still counts.

Allowlist lines are 'GLOB RULE [sha256:HEX]  # why'. With a fingerprint the entry allows only the
one matched text whose sha256 is HEX (for file-name rules: the path); make one with
--fingerprint TEXT. With --base-allow FILE (the allowlist on the branch the change goes into) only
that file is trusted in full: an entry the change adds is used only with an exact path (no * ? [)
and a fingerprint, and is printed for review; other new entries are ignored.

Patterns are generic on purpose: any user's home folder, any mounted drive, well-known token
shapes, addresses at personal mail providers. Exit 0 clean, 1 hits, 2 usage or git error.
"""
import argparse
import fnmatch
import hashlib
import os
import re
import subprocess
import sys

# Placeholder user names that docs and tests use; a real person's home folder is not one of these.
PLACEHOLDER_USERS = (
    "(?i:user|username|yourname|your-name|you|me|name|someone|example|runner|ubuntu|builder|ci|"
    "dev|test|tester|alice|bob|carol|dave|foo|bar|admin|root|demo|<[^>]+>|\\$user|\\$\\{?user\\}?|\\*)"
)
# Where a user name in a path ends: a slash, white space, a quote, a comma, a colon, ')' or the end.
END = r"""(?=[/\s"'`,:)]|$)"""
NAME = r"(?!(?:%s)%s)[A-Za-z0-9_][A-Za-z0-9_.-]*%s" % (PLACEHOLDER_USERS, END, END)
RULES = [
    ("home path", re.compile(r"/(?:home|Users)/" + NAME)),
    ("windows home path", re.compile(r"[A-Za-z]:\\+Users\\+(?!(?:%s)\\)[A-Za-z0-9_][A-Za-z0-9_. -]*\\" % PLACEHOLDER_USERS)),
    # A mounted drive's own name says too much; single letters (WSL's /mnt/c) are generic.
    # Linux desktops mount removable drives at /media/USER/ or /run/media/USER/; "crates/media/"
    # is not one, so the path must not follow a name character.
    ("mounted drive path", re.compile(r"/mnt/(?![A-Za-z]/)(?!<[^>]+>)[A-Za-z0-9_][A-Za-z0-9_.-]+"
                                      r"|(?<![\w.~-])(?:/run)?/media/" + NAME)),
    ("network share", re.compile(r"\b(?:smb|sftp|afp|nfs)://[A-Za-z0-9-]+", re.I)),
    # The maintainers' private notes folder: a path into it means nothing to a reader of the repo.
    # The match is the whole path, so an allowlist fingerprint covers one note, not the folder.
    ("house doc path", re.compile(r"\bdocs/hyprcu[t]\b[\w./-]*")),
    ("secret", re.compile(
        r"gh[pousr]_[A-Za-z0-9]{30,}|github_[p]at_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{20,}"
        r"|hf_[A-Za-z0-9]{30,}|sk-[a]nt-[A-Za-z0-9_-]{10,}|sk-[A-Za-z0-9]{32,}|sk-(?:proj|svcacct)-[A-Za-z0-9_-]{20,}|AKIA[0-9A-Z]{16}"
        r"|AIza[0-9A-Za-z_-]{35}|xox[abposr]-[A-Za-z0-9-]{10,}|-----BEGIN [A-Z ]*PRIVATE KEY")),
    ("personal email", re.compile(
        r"[A-Za-z0-9._%+-]+@(?:gmail|googlemail|hotmail|outlook|live|msn|yahoo|ymail|icloud|me|mac"
        r"|proton|protonmail|pm|gmx|web|aol|mail|yandex|zoho|fastmail|hey|tutanota|tuta)"
        r"\.(?:com|net|org|me|de|dk|ch|ru|co\.uk|io)\b", re.I)),
]
# Commit trailers name contributors by the address their commits already carry.
TRAILER = re.compile(r"^\s*[A-Za-z-]+-by:\s", re.I)
MEDIA = {
    ".mp4", ".mov", ".m4v", ".mxf", ".mkv", ".avi", ".mts", ".m2ts", ".webm", ".braw", ".r3d",
    ".wav", ".mp3", ".flac", ".m4a", ".aac", ".aif", ".aiff", ".ogg", ".opus",
}
ENV_TEMPLATES = {".env.example", ".env.sample", ".env.template"}


def git(*args):
    return subprocess.run(["git", "-c", "core.quotePath=false", *args], check=True,
                          capture_output=True).stdout.decode("utf-8", "replace")


def fingerprint(text):
    return "sha256:" + hashlib.sha256(text.encode("utf-8")).hexdigest()


def load_allow(path):
    """Lines 'GLOB RULE [sha256:HEX]  # why' as (glob, rule, fingerprint or None, line)."""
    allow = []
    if path and os.path.isfile(path):
        with open(path, encoding="utf-8") as f:
            for raw in f:
                line = raw.split("#", 1)[0].strip()
                if not line:
                    continue
                glob, _, rest = line.partition(" ")
                words = rest.split()
                fp = words.pop().lower() if words and words[-1].lower().startswith("sha256:") else None
                allow.append((glob, " ".join(words), fp, raw.strip()))
    return allow


def trusted_allow(allow, base_allow):
    """The entries to use when BASE_ALLOW is the trusted allowlist and ALLOW the change's copy."""
    known = {e[:3] for e in base_allow}
    out = list(base_allow)
    for e in allow:
        if e[:3] in known:
            continue
        if e[2] and not any(c in e[0] for c in "*?["):
            print(f"leak guard: new allowlist entry, review it: {e[3]}")
            out.append(e)
        else:
            print("leak guard: ignored new allowlist entry (needs an exact path and a sha256"
                  f" fingerprint): {e[3]}")
    return out


def allowed(allow, path, rule, matched):
    return any(fnmatch.fnmatch(path, g) and (r == rule or r == "*") and (fp is None or fp == fingerprint(matched))
               for g, r, fp, _ in allow)


def file_rule(path):
    """The file-name rule PATH breaks, if any: a media file or a .env file."""
    name = os.path.basename(path)
    if os.path.splitext(name)[1].lower() in MEDIA:
        return "media file"
    if (name == ".env" or name.startswith(".env.")) and name not in ENV_TEMPLATES:
        return "env file"
    return None


def items(base, head, excludes):
    """Yield (path, lineno, text) for what BASE..HEAD adds; path '(commit message)' for messages."""
    out = git("log", "--reverse", "-p", "--cc", "--no-color", "--no-ext-diff", "--no-renames",
              "--format=%x01%H%n%B%x02", head, "^" + base, "--not", *excludes)
    for chunk in out.split("\x01")[1:]:
        msg, _, diff = chunk.partition("\x02")
        sha, _, body = msg.partition("\n")
        for i, line in enumerate(body.splitlines(), 1):
            yield f"commit {sha[:9]}", i, line
        path, nparents, n, deleted, in_hunk = None, 1, 0, False, False
        for line in diff.splitlines():
            if line.startswith("diff --git "):
                path, nparents, deleted, in_hunk = line.rsplit(" b/", 1)[-1], 1, False, False
                yield path, 0, None
            elif line.startswith(("diff --cc ", "diff --combined ")):
                path, deleted, in_hunk = line.split(" ", 2)[2], False, False
                yield path, 0, None
            elif not in_hunk and line.startswith("deleted file mode"):
                deleted = True
                yield path, -1, None
            elif not in_hunk and line.startswith("+++ "):
                deleted = deleted or line == "+++ /dev/null"
            elif line.startswith("@@"):
                in_hunk = True
                nparents = max(1, len(line) - len(line.lstrip("@")) - 1)
                m = re.search(r"\+(\d+)", line)
                n = int(m.group(1)) if m else 0
            elif in_hunk and path and not deleted and line[:1] in ("+", "-", " "):
                pre, text = line[:nparents], line[nparents:]
                if "+" in pre and "-" not in pre:
                    yield path, n, text
                if "-" not in pre:
                    n += 1


def check(stream, allow):
    hits, files = [], {}
    for path, n, text in stream:
        if text is None:  # a file name: n == 0 added or changed, -1 deleted (oldest commit first)
            rule = file_rule(path)
            if rule and not allowed(allow, path, rule, path):
                if n == 0:
                    files[path] = rule
                else:
                    files.pop(path, None)
            text = path
        for rule, rx in RULES:
            if rule == "personal email" and path.startswith("commit ") and TRAILER.match(text):
                continue
            m = next((m for m in rx.finditer(text) if not allowed(allow, path, rule, m.group(0))), None)
            if m:
                where = path + (f":{n}" if n > 0 else "")
                hits.append(f"{where}: {rule}: {m.group(0)[:80]}")
    return hits + [f"{p}: {r}" for p, r in sorted(files.items())]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", help="the branch the change goes into, e.g. origin/next (required)")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--exclude", action="append", default=[], help="refs whose commits are not ours")
    ap.add_argument("--text", action="append", default=[], help="extra text files (PR title, body)")
    ap.add_argument("--allow", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "leak-guard-allow.txt"))
    ap.add_argument("--base-allow", help="the allowlist on the branch the change goes into (trusted)")
    ap.add_argument("--fingerprint", metavar="TEXT", help="print the sha256 fingerprint of TEXT for an allowlist line")
    a = ap.parse_args(argv)
    if a.fingerprint is not None:
        print(fingerprint(a.fingerprint))
        return 0
    if not a.base:
        ap.error("--base is required")
    allow = load_allow(a.allow)
    if a.base_allow:
        allow = trusted_allow(allow, load_allow(a.base_allow))
    try:
        mb = git("merge-base", a.base, a.head).strip()
        excludes = [r for r in a.exclude if subprocess.run(["git", "rev-parse", "-q", "--verify", r + "^{commit}"],
                                                             capture_output=True).returncode == 0]
        stream = list(items(mb, a.head, excludes))
    except subprocess.CalledProcessError as e:
        print(f"leak guard: git failed: {' '.join(e.cmd)}: {e.stderr.decode(errors='replace')[:300]}", file=sys.stderr)
        return 2
    for f in a.text:
        with open(f, encoding="utf-8", errors="replace") as fh:
            stream += [(os.path.basename(f), i, t) for i, t in enumerate(fh.read().splitlines(), 1)]
    hits = check(stream, allow)
    print(f"leak guard: {mb[:9]}..{a.head}: {len(hits)} hit(s)")
    for h in hits:
        print("  " + h)
    if hits:
        print("Remove these from the change (and from the commit messages: amend or squash), or, for a"
              " false hit, add 'GLOB RULE sha256:HEX  # why' to scripts/leak-guard-allow.txt in this PR"
              " (exact path; HEX from --fingerprint 'MATCHED TEXT').")
    return 1 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
