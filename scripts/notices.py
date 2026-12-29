"""Licences of everything that is inside the released programs.

Usage: python3 scripts/notices.py [--check]
THIRD-PARTY.txt is for the Rust core, THIRD-PARTY-OWN.txt for the command without Rust. A package
has the one of its program, under the first name.
Needs the sources of all dependencies, as after `cargo fetch --locked`.
"""
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess as sp
import sys

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY.txt"
OWN = ROOT / "THIRD-PARTY-OWN.txt"
TARGETS = ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
GRANT = "Permission is hereby granted, free of charge"
HEAD = """Third-party software in Tai

Tai is built with the libraries below. A program made with `tai build` contains Tai itself,
and so these libraries too: pass this file on with such a program.

Tai itself is under the Mozilla Public License 2.0, https://mozilla.org/MPL/2.0/
Its source is at https://github.com/34534-sys/Tai

SQLite, in Tai for Linux and Windows, is in the public domain: https://sqlite.org/copyright.html
"""
# No library is inside the command without Rust, only tables made from the data of Unicode.
OWN_HEAD = """Third-party software in Tai

This Tai is written in Tai and contains no library of others. A program made with `tai build`
contains parts of Tai: pass this file on with such a program.

Tai itself is under the Mozilla Public License 2.0, https://mozilla.org/MPL/2.0/
Its source is at https://github.com/34534-sys/Tai

Component, version, licence and source

Unicode Character Database, Unicode-3.0, https://www.unicode.org/ucd/
(tables of letters, upper and lower case)

The editor extension tai.vsix has the licences of its libraries inside.
SQLite and the C library are those of the system and not in this package.
"""


def packages():
    """What goes into the program on any of the systems, without tools for tests."""
    found = {}
    for target in TARGETS:
        command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
        data = json.loads(sp.run(command, cwd=ROOT, capture_output=True, check=True).stdout)
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        about = {p["id"]: p for p in data["packages"]}
        root = data["resolve"]["root"]
        todo, seen = [root], set()
        while todo:
            here = todo.pop()
            if here in seen:
                continue
            seen.add(here)
            if here != root:
                found[about[here]["name"], about[here]["version"]] = about[here]
            todo += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] != "dev" for k in d["dep_kinds"])]
    return [found[k] for k in sorted(found)]


def texts(package):
    """The licence texts of a package. Of several to choose from, MIT."""
    folder = Path(package["manifest_path"]).parent
    names = re.compile(r"(?i)(un)?licen[cs]e|copying|notice")
    files = {f.name: f.read_text("utf-8").replace("\r\n", "\n").strip()
             for f in sorted(folder.iterdir()) if f.is_file() and names.match(f.name)}
    rule = package["license"]
    if "MIT" in rule:
        mit = {n: t for n, t in files.items() if GRANT in t}
        extra = {n: t for n, t in files.items() if " AND " in rule and "UNICODE" in n.upper()}
        files = {**mit, **extra} or files
    return list(files.values())


def own(all_packages):
    """For the command without Rust."""
    unicode = next(t for p in all_packages for t in texts(p) if t.startswith("UNICODE LICENSE V3"))
    return "\n".join([OWN_HEAD, "-" * 80, "For Unicode Character Database", "", unicode]) + "\n"


def main():
    all_packages = packages()
    llvm = next(texts(p) for p in all_packages if p["name"] == "cranelift-codegen")
    used = defaultdict(list)
    lines = [HEAD, "Component, version, licence and source", ""]
    sysroot = sp.run(["rustc", "--print", "sysroot"], capture_output=True, text=True, check=True).stdout.strip()
    for package in all_packages:
        name = f"{package['name']} {package['version']}"
        rule, source = package["license"], package["repository"] or package["homepage"] or ""
        found = texts(package)
        if not found:
            # Parts of Cranelift are published without the files of the project they belong to.
            assert rule == "Apache-2.0 WITH LLVM-exception" and re.match("cranelift|wasmtime", name), name
            found, source = llvm, "https://github.com/bytecodealliance/wasmtime"
        lines.append(f"{name}, {rule}, {source}")
        for text in found:
            used[text].append(name)
    rust = Path(sysroot) / "share/doc/rust"
    lines.append("Rust standard library, MIT OR Apache-2.0, https://github.com/rust-lang/rust")
    shared = next(f for f in (rust / "LICENSE-MIT", rust / "licenses/MIT.txt") if f.exists())
    used[shared.read_text("utf-8").replace("\r\n", "\n").strip()].append("Rust standard library")
    for text, names in sorted(used.items(), key=lambda item: item[1]):
        lines += ["", "-" * 80, "For " + ", ".join(names), "", text]
    result = "\n".join(lines) + "\n"
    if "--check" in sys.argv:
        # The Rust that builds may be another one, so its own text is not compared.
        cut = lambda s: re.sub(r"(?s)-{80}\nFor Rust standard library\n.*?(?=\n-{80}|\Z)", "", s)
        assert cut(OUT.read_text("utf-8")) == cut(result), "run python3 scripts/notices.py"
        assert OWN.read_text("utf-8") == own(all_packages), "run python3 scripts/notices.py"
    else:
        OUT.write_bytes(result.encode("utf-8"))
        OWN.write_bytes(own(all_packages).encode("utf-8"))
    print(f"{len(all_packages)} packages, {len(used)} licence texts, {len(result):,} characters")


if __name__ == "__main__":
    main()
