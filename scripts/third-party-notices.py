#!/usr/bin/env python3
"""Writes THIRD_PARTY_NOTICES.md: the licence texts of every Rust crate built into the release
binaries (filmcraft, filmcraft-cli) on Linux x86_64 and aarch64.

The crate list comes from `cargo metadata` and the lockfile, so it is the crates we actually ship:
normal dependencies only (build scripts, proc macros and dev-dependencies never reach a user).
Each crate's licence files (LICENSE*, LICENCE*, COPYING*, NOTICE*, COPYRIGHT*, UNLICENSE, and its
`license-file`) are read from its source folder; a crate from a git checkout that ships none in its
own folder gets those of the repository it lives in. A crate from crates.io that ships none is
listed as such, with the licence its manifest names (the text of that licence is printed for other
crates, but the crate's own copyright line is not there to copy). Identical texts are printed once,
with every crate that carries them. Rust's standard library, linked into every binary, gets a line
of its own.

    scripts/third-party-notices.py           write THIRD_PARTY_NOTICES.md
    scripts/third-party-notices.py --check   exit 1 if THIRD_PARTY_NOTICES.md is out of date

Run it after any change to Cargo.lock. The release archive ships the file next to LICENSE* and
NOTICE.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=Path(__file__).parent, text=True).strip())
OUT = ROOT / "THIRD_PARTY_NOTICES.md"
BINARIES = ["filmcraft", "filmcraft-cli"]
TARGETS = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)([-_.].*)?$", re.I)


def metadata(target: str) -> dict:
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return json.loads(out)


def shipped(md: dict) -> set[str]:
    """Package ids reachable from the binaries through normal dependencies, proc macros left out."""
    pkgs = {p["id"]: p for p in md["packages"]}
    nodes = {n["id"]: n for n in md["resolve"]["nodes"]}
    roots = [p["id"] for p in md["packages"] if p["name"] in BINARIES and p["id"] in md["workspace_members"]]
    seen: set[str] = set()
    todo = list(roots)
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            if not any(k["kind"] is None for k in dep["dep_kinds"]):
                continue
            target = pkgs[dep["pkg"]]
            if any("proc-macro" in t["kind"] for t in target["targets"]):
                continue  # runs in the compiler, never ships
            todo.append(dep["pkg"])
    return seen


def licence_files(pkg: dict) -> list[Path]:
    here = Path(pkg["manifest_path"]).parent
    named = [here / pkg["license_file"]] if pkg.get("license_file") else []
    d = here
    while True:
        found = sorted(f for f in d.iterdir() if f.is_file() and LICENCE_FILE.match(f.name))
        if found or named:
            return sorted(set(named + found))
        if (d / ".cargo-ok").exists() or (d / ".git").exists() or d == ROOT or d.parent == d:
            return []
        d = d.parent


def main() -> int:
    check = "--check" in sys.argv[1:]
    crates: dict[tuple[str, str], dict] = {}
    for target in TARGETS:
        md = metadata(target)
        members = set(md["workspace_members"])
        pkgs = {p["id"]: p for p in md["packages"]}
        for pid in shipped(md):
            if pid in members:
                continue
            p = pkgs[pid]
            crates[(p["name"], p["version"])] = p
    texts: dict[str, dict] = {}
    rows = []
    missing = []
    for (name, version), p in sorted(crates.items()):
        files = licence_files(p)
        if not files:
            missing.append(f"{name} {version}")
        for f in files:
            text = f.read_text(errors="replace").replace("\r\n", "\n").strip() + "\n"
            key = hashlib.sha256(text.encode()).hexdigest()
            entry = texts.setdefault(key, {"text": text, "names": set(), "file": f.name})
            entry["names"].add(f"{name} {version}")
        rows.append(f"| {name} | {version} | {p.get('license') or '(see text)'} | {p.get('repository') or ''} |")
    lines = [
        "# Third-party notices",
        "",
        "Tokigami's release binaries are built from these Rust crates besides its own. This file is made by",
        "`scripts/third-party-notices.py` from `Cargo.lock` (Linux x86_64 and aarch64, normal dependencies of",
        "`filmcraft` and `filmcraft-cli`); do not edit it by hand. Fonts and other assets are in `NOTICE` and",
        "`ATTRIBUTION.md`.",
        "",
        f"## Crates ({len(rows)})",
        "",
        "| Crate | Version | Licence | Source |",
        "|---|---|---|---|",
        *rows,
        "",
        f"## Licence texts ({len(texts)} distinct)",
        "",
    ]
    if missing:
        lines += [
            "Crates that ship no licence file of their own; their licence is the one named in the table above,",
            "whose text is printed below for other crates:",
            "",
            ", ".join(missing),
            "",
        ]
    lines += [
        "The binaries also contain Rust's standard library (MIT OR Apache-2.0, copyright the Rust project",
        "contributors); both licence texts are printed below.",
        "",
    ]
    for entry in sorted(texts.values(), key=lambda e: (sorted(e["names"])[0], e["file"])):
        names = sorted(entry["names"])
        lines += [f"### {entry['file']}: {', '.join(names)}", "", "```text", entry["text"].rstrip("\n").replace("```", "'''"), "```", ""]
    out = "\n".join(lines)
    if check:
        if not OUT.exists() or OUT.read_text() != out:
            print(f"{OUT.name} is out of date: run scripts/third-party-notices.py", file=sys.stderr)
            return 1
        print(f"{OUT.name}: up to date ({len(rows)} crates, {len(texts)} texts)")
        return 0
    OUT.write_text(out)
    print(f"wrote {OUT.name}: {len(rows)} crates, {len(texts)} distinct texts, {len(missing)} without a licence file")
    return 0


if __name__ == "__main__":
    sys.exit(main())
