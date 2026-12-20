#!/usr/bin/env python3
"""Which workspace members a change must test: the members that own a changed file, and every
member that depends on them (normal, build or dev dependency), from `cargo metadata`.

    scripts/ci_select.py --base origin/main [--head HEAD]

Prints one line: `all`, `none`, or the member names separated by spaces (pass each as `-p NAME`).
`all` when a changed file belongs to no member (Cargo.lock, the root Cargo.toml, the toolchain,
CI, assets/, design/, tools/, docs/ that code embeds ...): those can reach any crate.

Known gap: a member that reads another member's files without depending on it (a test fixture
path) is not selected when only those files change. Pushes to main and next run every test.
"""
import argparse
import json
import os
import subprocess
import sys

# Changed paths that no build or test reads: they select nothing on their own.
INERT_PREFIXES = ("site/", ".github/ISSUE_TEMPLATE/")
INERT_FILES = {".github/release.yml", ".github/pull_request_template.md",
               ".github/workflows/tokigami-release.yml"}


def owners(members, path):
    """The member whose folder holds PATH (the deepest one), or None."""
    best = None
    for name, folder in members.items():
        if path.startswith(folder + "/") and (best is None or len(folder) > len(members[best])):
            best = name
    return best


def dependents(graph, seeds):
    """SEEDS and every member that depends on one of them, directly or not."""
    rev = {}
    for m, deps in graph.items():
        for d in deps:
            rev.setdefault(d, set()).add(m)
    out, todo = set(seeds), list(seeds)
    while todo:
        for m in rev.get(todo.pop(), ()):
            if m not in out:
                out.add(m)
                todo.append(m)
    return out


def select(changed, members, graph, embedded=lambda p: False):
    """'all', 'none' or a sorted list of member names."""
    seeds = set()
    for p in changed:
        if p in INERT_FILES or p.startswith(INERT_PREFIXES):
            continue
        if ((p.endswith(".md") and "/src/" not in p) or p.startswith("docs/")) and not embedded(p):
            continue
        m = owners(members, p)
        if m is None:
            return "all"
        seeds.add(m)
    return sorted(dependents(graph, seeds)) if seeds else "none"


def metadata(root):
    md = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"],
                                   cwd=root, check=True, capture_output=True).stdout)
    ws = set(md["workspace_members"])
    ids = {p["id"]: p for p in md["packages"] if p["id"] in ws}
    members = {p["name"]: os.path.relpath(os.path.dirname(p["manifest_path"]), root) for p in ids.values()}
    graph = {}
    for node in md["resolve"]["nodes"]:
        if node["id"] in ids:
            graph[ids[node["id"]]["name"]] = {ids[d["pkg"]]["name"] for d in node["deps"] if d["pkg"] in ids}
    return members, graph


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    ap.add_argument("--head", default="HEAD")
    a = ap.parse_args(argv)
    root = subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True,
                          text=True).stdout.strip()
    git = lambda *x: subprocess.run(["git", *x], cwd=root, check=True, capture_output=True, text=True).stdout
    mb = git("merge-base", a.base, a.head).strip()
    changed = [p for p in git("diff", "-z", "--name-only", mb, a.head).split("\0") if p]
    members, graph = metadata(root)

    def embedded(p):
        r = subprocess.run(["git", "grep", "-qF", os.path.basename(p), a.head, "--", "*.rs"], cwd=root)
        return r.returncode == 0

    result = select(changed, members, graph, embedded)
    print(result if isinstance(result, str) else " ".join(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
