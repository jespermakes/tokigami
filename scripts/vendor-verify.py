#!/usr/bin/env python3
"""Checks every vendored file against the upstream commit it came from.

vendor/SOURCES.toml names, for each vendored tree, the repository, the commit, the folder in that
repository, and every way our copy may differ from it: files left out (`omit`), files we changed
(`patched`, each with its reason), files we added (`added`) and files Cargo rewrote when it
vendored a crate (`normalized`). This script compares git blob hashes, so "identical" means byte
for byte. Any difference the manifest does not name fails the check.

    scripts/vendor-verify.py            check everything (fetches each source commit once)
    scripts/vendor-verify.py --diff     also print the diff of every patched file

It checks the working tree as git would commit it (tracked and new files, ignored ones left out).

Sources are fetched into ~/.cache/tokigami/vendor-src (trees only, blob:none) unless
VENDOR_SRC_<NAME> points at a local clone that has the commit, e.g.
VENDOR_SRC_CRAFT_LIBS=~/.cargo/git/db/craft-libs-<hash>.
"""

from __future__ import annotations

import difflib
import fnmatch
import os
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=Path(__file__).parent, text=True).strip())
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "tokigami" / "vendor-src"


def git(*args: str, cwd: Path) -> str:
    return subprocess.check_output(["git", *args], cwd=cwd, text=True)


def source_repo(name: str, url: str, commit: str) -> Path:
    env = os.environ.get("VENDOR_SRC_" + name.upper().replace("-", "_").replace(".", "_"))
    if env:
        return Path(env).expanduser()
    repo = CACHE / f"{name}.git"
    if not repo.exists():
        repo.parent.mkdir(parents=True, exist_ok=True)
        subprocess.check_call(["git", "init", "-q", "--bare", str(repo)])
    has = subprocess.run(["git", "cat-file", "-e", f"{commit}^{{tree}}"], cwd=repo, capture_output=True).returncode == 0
    if not has:
        subprocess.check_call(["git", "fetch", "-q", "--filter=blob:none", "--depth=1", url, commit], cwd=repo)
    return repo


def tree(repo: Path, rev: str, sub: str) -> dict[str, str]:
    """path (relative to sub) -> blob hash, for every file under sub at rev."""
    spec = f"{rev}:{sub}" if sub else f"{rev}^{{tree}}"
    out = git("ls-tree", "-r", "-z", spec, cwd=repo)
    files = {}
    for entry in out.split("\0"):
        if not entry:
            continue
        meta, path = entry.split("\t", 1)
        mode, kind, sha = meta.split()
        if kind == "blob":
            files[path] = sha
    return files


def matches(path: str, patterns) -> bool:
    return any(path == p or fnmatch.fnmatchcase(path, p) or path.startswith(p.rstrip("/") + "/") for p in patterns)


def main() -> int:
    show_diff = "--diff" in sys.argv[1:]
    manifest = tomllib.loads((ROOT / "vendor" / "SOURCES.toml").read_text())
    # The working tree as git would commit it: tracked and new files, ignored ones left out.
    listed = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", "vendor", cwd=ROOT).split("\0")
    listed = sorted({p for p in listed if p and (ROOT / p).is_file()})
    hashes = subprocess.run(["git", "hash-object", "--stdin-paths"], cwd=ROOT, input="\n".join(listed), capture_output=True, text=True, check=True).stdout.split()
    ours = dict(zip(listed, hashes))
    trees = sorted(manifest["tree"], key=lambda t: -len(t["dest"]))
    claimed: set[str] = set()
    failures: list[str] = []
    total = {"identical": 0, "patched": 0, "added": 0, "normalized": 0, "omitted": 0}
    for t in trees:
        dest = t["dest"].rstrip("/")
        src = t["source"]
        meta = manifest["source"][src]
        repo = source_repo(src, meta["url"], meta["commit"])
        upstream = tree(repo, meta["commit"], t.get("from", ""))
        include = t.get("include")
        omit = t.get("omit", [])
        patched = t.get("patched", {})
        added = t.get("added", {})
        normalized = t.get("normalized", [])
        subset = t.get("subset", False)
        here = {p[len(dest) + 1:]: h for p, h in ours.items() if p.startswith(dest + "/") and p not in claimed}
        # Files of a deeper tree belong to it.
        for other in trees:
            od = other["dest"].rstrip("/")
            if od != dest and od.startswith(dest + "/"):
                here = {p: h for p, h in here.items() if not p.startswith(od[len(dest) + 1:] + "/")}
        claimed.update(f"{dest}/{p}" for p in here)
        for path, sha in sorted(here.items()):
            if path in added:
                total["added"] += 1
            elif matches(path, normalized):
                if path not in upstream:
                    failures.append(f"{dest}/{path}: listed as normalized but not in {src} {meta['commit'][:10]}")
                total["normalized"] += 1
            elif path not in upstream:
                failures.append(f"{dest}/{path}: not in {src} {meta['commit'][:10]} and not listed under added")
            elif upstream[path] != sha:
                if path in patched:
                    total["patched"] += 1
                    if show_diff:
                        before = git("cat-file", "-p", upstream[path], cwd=repo).splitlines(keepends=True)
                        after = (ROOT / dest / path).read_text(errors="replace").splitlines(keepends=True)
                        print(f"== patched {dest}/{path}: {patched[path]}")
                        sys.stdout.writelines(difflib.unified_diff(before, after, f"{src}/{path}", f"{dest}/{path}"))
                else:
                    failures.append(f"{dest}/{path}: differs from {src} {meta['commit'][:10]} and not listed under patched")
            else:
                if path in patched:
                    failures.append(f"{dest}/{path}: listed under patched but identical to upstream (drop the entry)")
                total["identical"] += 1
        for path in sorted(upstream):
            if path in here:
                continue
            if include is not None and not matches(path, include):
                continue
            if subset or matches(path, omit):
                total["omitted"] += 1
                continue
            failures.append(f"{dest}/{path}: in {src} {meta['commit'][:10]} but missing here and not listed under omit")
    loose = sorted(p for p in ours if p.startswith("vendor/") and p not in claimed and p not in manifest.get("files", {}))
    for p in loose:
        failures.append(f"{p}: under vendor/ but in no tree of vendor/SOURCES.toml")
    print("vendor-verify: " + ", ".join(f"{v} {k}" for k, v in total.items()))
    for f in failures:
        print("  FAIL " + f)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
