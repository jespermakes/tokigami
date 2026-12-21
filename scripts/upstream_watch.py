#!/usr/bin/env python3
"""Upstream watch: what changed upstream since our last look, in the code we took from it.

Tokigami no longer merges FilmCraft. We read upstream every two weeks and take the fixes we want
by hand (DEVELOPMENT.md, "Taking fixes from upstream"). What is watched is derived, not listed by
hand:

- FilmCraft: every crate and app of ours that came from it (crates/*, apps/* that existed at our
  last merge and still exist here).
- Every source in vendor/SOURCES.toml (craft-libs and the egui, winit, cpal and Windows print
  forks): the folders we took from it.

Paths in scripts/upstream-skip.txt are left out, each with its reason. Paths that handle control
traffic, tokens, files or untrusted input (NEVER_SKIP below) can never be skipped.

    scripts/upstream-watch.sh            list commits since the last look; writes a review record
    scripts/upstream-watch.sh --all      the same, noise (fmt, CI, pin bumps, debug prints) included
    scripts/upstream-watch.sh --mark     move the marker to the heads in the review record (commit it)
    scripts/upstream-watch.sh --due      exit 1 if the last look is older than 14 days
    scripts/upstream-watch.sh --take SOURCE COMMIT
                                         apply that upstream commit to our copies (working tree)

--mark never fetches. It records exactly the heads the listing showed, after checking that each is
a descendant of the old marker, so a commit that lands while you read is in the next list.
Reads only: fetches into blob-less bare mirrors in ~/.cache/tokigami/upstream and never merges.
"""

from __future__ import annotations

import datetime as dt
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=Path(__file__).parent, text=True).strip())
MARK = ROOT / "scripts" / "upstream-last-look.txt"
SKIP = ROOT / "scripts" / "upstream-skip.txt"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "tokigami" / "upstream"
GITDIR = Path(subprocess.check_output(["git", "rev-parse", "--absolute-git-dir"], cwd=ROOT, text=True).strip())
RECORD = GITDIR / "tokigami-upstream-review"
INTERVAL_DAYS = 14
FILMCRAFT_URL = "https://github.com/storytold/filmcraft.git"
NOISE = re.compile(
    r"\bDIAG\b|cargo fmt|^ci[(:]|^ci\b|^test[(:]|^tests?:|Cargo\.lock|^Pin |^Resolve the craft|"
    r"^Update Cargo|^chore|^merge-[0-9]|^cycle |^sync:|remove the DIAG|CodeRabbit",
    re.I,
)
# Control traffic and tokens, untrusted files and streams, the project file, recovery. A fix here
# can be a security fix, so it is always listed.
NEVER_SKIP = re.compile(
    r"(^|/)(control|control-protocol|automation|platform|media|media-source|sniff|zip|xml|"
    r"interchange|project|recovery|codecs|video|audio|captions|prproj|aaf|cfb|timeline|"
    r"image-codecs|raw|psd|tiff|exr|dpx|png|jpeg|tga|hdr|y4m|fcproj-format|update)$"
)


def git(*args: str, cwd: Path = ROOT, check: bool = True) -> str:
    return subprocess.run(["git", "-c", "core.warnAmbiguousRefs=false", *args], cwd=cwd, check=check, capture_output=True, text=True).stdout


def read_marker() -> tuple[dict[str, str], str]:
    heads, date = {}, ""
    for line in MARK.read_text().splitlines():
        m = re.match(r"#\s*reviewed\s+(\d{4}-\d{2}-\d{2})", line)
        if m:
            date = m.group(1)
        if line.strip() and not line.startswith("#"):
            name, sha = line.split()[:2]
            heads[name] = sha
    return heads, date


def skips() -> dict[str, str]:
    out = {}
    if SKIP.exists():
        for line in SKIP.read_text().splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            path, _, why = line.partition(" ")
            out[path] = why.strip()
    return out


def watched() -> dict[str, dict]:
    """name -> {url, paths (in the upstream repo)} for every upstream we took code from."""
    heads, _ = read_marker()
    src: dict[str, dict] = {}
    fc_base = heads.get("filmcraft")
    fc_paths = []
    if fc_base:
        ours = {p for p in git("ls-tree", "--name-only", "HEAD", "crates/", "apps/").split()}
        theirs = set(git("ls-tree", "--name-only", fc_base, "crates/", "apps/", check=False).split())
        fc_paths = sorted(ours & theirs) if theirs else sorted(ours)
    src["filmcraft"] = {"url": FILMCRAFT_URL, "paths": fc_paths}
    manifest = tomllib.loads((ROOT / "vendor" / "SOURCES.toml").read_text())
    for name, meta in manifest["source"].items():
        paths: set[str] = set()
        for t in manifest["tree"]:
            if t["source"] != name:
                continue
            base = t.get("from", "")
            for inc in t.get("include") or [""]:
                p = "/".join(x for x in (base, inc) if x)
                if p.endswith(".md") or p in {"Cargo.lock", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "LICENSE.md"}:
                    continue
                paths.add(p)
        if "" in paths:
            paths = {""}
        src[name] = {"url": meta["url"], "paths": sorted(paths)}
    skip = skips()
    for name, s in src.items():
        kept = []
        for p in s["paths"]:
            key = f"{name}:{p}"
            if key in skip:
                if NEVER_SKIP.search(p):
                    sys.exit(f"upstream-watch: {key} is in {SKIP.name} but handles control, files or untrusted input; it cannot be skipped")
                continue
            kept.append(p)
        s["paths"] = kept
    return src


def mirror(name: str, url: str) -> Path:
    repo = CACHE / f"{name}.git"
    if not repo.exists():
        repo.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "-q", "--bare", "--filter=blob:none", url, str(repo)], check=True)
    git("fetch", "-q", "--prune", "origin", "+refs/heads/*:refs/heads/*", cwd=repo)
    return repo


def upstream_head(repo: Path, last: str | None) -> str:
    """The default branch if it holds our commit (FilmCraft, craft-libs), else the newest branch
    that does (the forks keep their work on side branches), else the default branch."""
    default = git("rev-parse", "HEAD", cwd=repo).strip()
    if last and subprocess.run(["git", "merge-base", "--is-ancestor", last, default], cwd=repo, capture_output=True).returncode == 0:
        return default
    if last:
        out = git("for-each-ref", "--sort=-committerdate", "--contains", last, "--format=%(objectname)", "refs/heads", cwd=repo, check=False)
        if out.split():
            return out.split()[0]
    return git("rev-parse", "HEAD", cwd=repo).strip()


def trees_of(name: str) -> list[tuple[str, str, list[str]]]:
    """(from, dest, include) for each folder we took from `name`."""
    if name == "filmcraft":
        return [("", "", watched()["filmcraft"]["paths"])]
    manifest = tomllib.loads((ROOT / "vendor" / "SOURCES.toml").read_text())
    return [(t.get("from", ""), t["dest"], t.get("include") or []) for t in manifest["tree"] if t["source"] == name]


def take(name: str, sha: str) -> int:
    """Applies upstream commit `sha` to our copies of what we took, in the working tree."""
    srcs = watched()
    if name not in srcs:
        sys.exit(f"upstream-watch: unknown source {name}; one of {', '.join(srcs)}")
    repo = mirror(name, srcs[name]["url"])
    subject = git("log", "-1", "--format=%s", sha, cwd=repo).strip()
    patches = []
    for frm, dest, include in trees_of(name):
        paths = ["/".join(x for x in (frm, i) if x) for i in include] or ([frm] if frm else ["."])
        args = ["format-patch", "-1", "--stdout", "--no-signature"]
        if frm:
            args.append(f"--relative={frm}")
        patch = git(*args, sha, "--", *paths, cwd=repo)
        if "diff --git" in patch:
            patches.append((dest, patch))
    # All or nothing: check every patch first, so a commit that does not fit leaves no half-applied hunks.
    for dest, patch in patches:
        cmd = ["git", "apply", "--check", "--whitespace=nowarn"] + ([f"--directory={dest}"] if dest else [])
        r = subprocess.run(cmd, cwd=ROOT, input=patch, text=True, capture_output=True)
        if r.returncode != 0:
            print(r.stderr.strip())
            print(f"upstream-watch: {name} {sha[:10]} does not apply to {dest or '.'}; nothing was changed. Port it by hand.")
            return 1
    applied = []
    for dest, patch in patches:
        cmd = ["git", "apply", "--whitespace=nowarn"] + ([f"--directory={dest}"] if dest else [])
        subprocess.run(cmd, cwd=ROOT, input=patch, text=True, check=True)
        applied.append(dest or ".")
    if not applied:
        print(f"upstream-watch: {name} {sha[:10]} touches nothing we took")
        return 1
    print(f"applied {name} {sha[:10]} to {', '.join(applied)}. Commit it as:")
    print(f"  <task>: {subject}\n\n  Taken from {name} {sha[:10]}.")
    if any(d.startswith("vendor/") for d in applied):
        print("Then list each changed vendored file under `patched` in vendor/SOURCES.toml and run scripts/vendor-verify.py.")
    return 0


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else ""
    heads, date = read_marker()
    if mode == "--due":
        if not date:
            print("upstream-watch: no review date in the marker")
            return 1
        age = (dt.date.today() - dt.date.fromisoformat(date)).days
        print(f"upstream-watch: last look {date}, {age} days ago (due every {INTERVAL_DAYS})")
        return 1 if age > INTERVAL_DAYS else 0
    if mode == "--take":
        if len(sys.argv) != 4:
            sys.exit("usage: scripts/upstream-watch.sh --take SOURCE COMMIT")
        return take(sys.argv[2], sys.argv[3])
    if mode == "--mark":
        if not RECORD.exists():
            sys.exit("upstream-watch: no review record; run scripts/upstream-watch.sh first and read the list")
        record = dict(line.split()[:2] for line in RECORD.read_text().splitlines() if line.strip() and not line.startswith("#"))
        for name, new in record.items():
            old = heads.get(name)
            repo = CACHE / f"{name}.git"
            if old and old != new and subprocess.run(["git", "merge-base", "--is-ancestor", old, new], cwd=repo).returncode != 0:
                sys.exit(f"upstream-watch: {name} {new[:10]} does not descend from the marker {old[:10]} (history rewritten?); look at it by hand")
        who = git("config", "user.name").strip() or "unknown"
        today = dt.date.today().isoformat()
        lines = [f"# Last look at upstream (scripts/upstream-watch.sh --mark). Commit this file.", f"# reviewed {today} by {who}"]
        lines += [f"{name} {sha}" for name, sha in sorted({**heads, **record}.items())]
        MARK.write_text("\n".join(lines) + "\n")
        RECORD.unlink()
        print(f"marked {today}: " + ", ".join(f"{n} {s[:10]}" for n, s in sorted(record.items())) + f"; commit {MARK.relative_to(ROOT)}")
        return 0

    sources = watched()
    record_lines = ["# Heads shown by scripts/upstream-watch.sh; --mark records exactly these."]
    if date:
        age = (dt.date.today() - dt.date.fromisoformat(date)).days
        print(f"Last look {date} ({age} days ago; due every {INTERVAL_DAYS})\n")
    for name, s in sources.items():
        repo = mirror(name, s["url"])
        last = heads.get(name)
        head = upstream_head(repo, last)
        if not last:
            print(f"== {name}: no marker line; add '{name} <commit we took>' to {MARK.name}\n")
            continue
        record_lines.append(f"{name} {head}")
        if subprocess.run(["git", "merge-base", "--is-ancestor", last, head], cwd=repo, capture_output=True).returncode != 0:
            print(f"== {name}: our commit {last[:10]} is on no branch upstream any more; read its log by hand\n")
            continue
        total = git("rev-list", "--count", "--no-merges", f"{last}..{head}", cwd=repo).strip()
        paths = [p for p in s["paths"]] or ["."]
        log = git("log", "--no-merges", "--format=%h %cs %s", f"{last}..{head}", "--", *(p or "." for p in paths), ":!**/tests/**", ":!**/*_tests.rs", cwd=repo)
        lines = [l for l in log.splitlines() if mode == "--all" or not NOISE.search(l.split(" ", 2)[-1])]
        print(f"== {name}: {total} commits since {last[:10]}, {len(lines)} in what we took (head {head[:10]})")
        print("\n".join(lines) + ("\n" if lines else ""))
    RECORD.write_text("\n".join(record_lines) + "\n")
    print(f"Read a commit: git -C {CACHE}/NAME.git show HASH")
    print("Take a fix by hand, name the upstream commit in the commit message, then --mark (it records the heads above).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
