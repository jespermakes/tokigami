#!/usr/bin/env python3
"""Which workspace members a change must test: the members that own a changed file, and every
member that depends on them (normal, build or dev dependency), from `cargo metadata`.

    scripts/ci_select.py --base origin/main [--head HEAD]

Prints one line: `all`, `none`, or the member names separated by spaces (pass each as `-p NAME`).
`all` when a changed file belongs to no member (Cargo.lock, the root Cargo.toml, the toolchain,
CI, assets/, design/, tools/, docs/ that code embeds ...): those can reach any crate.

    scripts/ci_select.py --base origin/main [--head HEAD] --plan

`--plan` needs no cargo: it prints one JSON line {"rust": true|false, "arch_sensitive": true|false}
for the workflow's `changes` job, so the job and the test selection classify paths with the same
rules (INERT_*, `docs_only`). `rust` false means nothing a build or test reads changed.
`arch_sensitive` means the change can behave differently on aarch64 (toolchain, lock file, the
platform crate, build scripts, SIMD code, the CI workflow itself): such a PR into next builds
aarch64 too. SIMD code is found by what the file says before or after the change (ARCH_CODE), not
only by its name: most files that branch on the processor have ordinary names.

Known gap: a member that reads another member's files without depending on it (a test fixture
path) is not selected when only those files change. Pushes to main and next run every test.
"""
import argparse
import json
import os
import re
import subprocess
import sys

# Changed paths that no build or test reads: they select nothing on their own, unless Rust code
# embeds them (include_str!, a build script), which `embedded` checks.
INERT_PREFIXES = ("site/", "docs/", ".github/ISSUE_TEMPLATE/")
INERT_FILES = {".github/release.yml", ".github/pull_request_template.md",
               ".github/workflows/tokigami-release.yml", "NOTICE"}
# Paths whose change can behave differently on aarch64 than on x86_64.
ARCH_PREFIXES = (".cargo/", "crates/platform/", "packaging/")
ARCH_FILES = {"Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".github/workflows/tokigami-ci.yml"}
ARCH_WORDS = re.compile(r"(?i)(?<![a-z])(simd|neon|aarch64|arm64|x86(_64)?|sse\d*|avx\d*)(?![a-z])")


# What Rust source that depends on the processor says (extended regex, for git grep).
ARCH_CODE = r"target_arch|target_feature|target_pointer_width|target_endian|(std|core)::(arch|simd)|_feature_detected!"


def docs_only(p, embedded=lambda p: False):
    """PATH is read by no build or test: docs, the site, licences, GitHub's own templates."""
    inert = (p in INERT_FILES or p.startswith(INERT_PREFIXES) or (p.startswith("LICENSE-") and "/" not in p)
             or (p.endswith(".md") and "/src/" not in p))
    return inert and not embedded(p)


def arch_sensitive(p):
    return (p in ARCH_FILES or p.startswith(ARCH_PREFIXES) or os.path.basename(p) == "build.rs"
            or bool(ARCH_WORDS.search(p)))


def plan(changed, embedded=lambda p: False, arch_code=lambda p: False):
    """ARCH_CODE(path): the file's text depends on the processor."""
    return {"rust": any(not docs_only(p, embedded) for p in changed),
            "arch_sensitive": any(arch_sensitive(p) or arch_code(p) for p in changed)}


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
        if docs_only(p, embedded):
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
    ap.add_argument("--plan", action="store_true", help="print the changes job's JSON (no cargo)")
    a = ap.parse_args(argv)
    root = subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True,
                          text=True).stdout.strip()
    git = lambda *x: subprocess.run(["git", *x], cwd=root, check=True, capture_output=True, text=True).stdout
    mb = git("merge-base", a.base, a.head).strip()
    changed = [p for p in git("diff", "-z", "--name-only", mb, a.head).split("\0") if p]

    def embedded(p):
        r = subprocess.run(["git", "grep", "-qF", "-e", os.path.basename(p), a.head, "--", "*.rs"], cwd=root)
        return r.returncode == 0

    def arch_files(rev):
        """Every Rust file at REV whose text depends on the processor (one grep, milliseconds)."""
        r = subprocess.run(["git", "grep", "-lzE", "-e", ARCH_CODE, rev, "--", "*.rs"], cwd=root,
                           capture_output=True, text=True)
        if r.returncode > 1:  # 1 is "no match"
            raise SystemExit(f"ci_select: git grep failed: {r.stderr.strip()[:300]}")
        return {f.split(":", 1)[1] for f in r.stdout.split("\0") if f}

    if a.plan:
        for p in changed:
            print(("source: " if not docs_only(p, embedded) else "docs: ") + p, file=sys.stderr)
        arch = arch_files(mb) | arch_files(a.head)
        print(json.dumps(plan(changed, embedded, arch.__contains__)))
        return 0
    members, graph = metadata(root)

    result = select(changed, members, graph, embedded)
    print(result if isinstance(result, str) else " ".join(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
