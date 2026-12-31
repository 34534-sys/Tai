"""Runs the Tai programs in the guides, each in a folder of its own beside the examples.

Usage: python3 scripts/check_guides.py TAI [GUIDE.md ...]

A block that begins with `// ต่อจากตัวอย่างข้างบน` goes on after the one before it. Programs that
wait for somebody (serve, window) or read files of the reader are only checked. `input` reads 5.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
GUIDES = ["README.md", "README-EN.md", "START-EN.md", "START-TH.md", "LANGUAGE-TH.md", "docs/REFERENCE-TH.md", "MIGRATION.md"]
AFTER = "// ต่อจากตัวอย่างข้างบน"
tai = str(Path(sys.argv[1]).resolve())
work = Path(tempfile.mkdtemp(prefix="tai-guides-"))


def blocks(guide):
    lines, found, start, before = (ROOT / guide).read_text(encoding="utf-8").split("\n"), [], None, ""
    for n, line in enumerate(lines, 1):
        if start is None and line.strip() == "```tai":
            start = n
        elif start is not None and line.strip() == "```":
            code = "\n".join(lines[start:n - 1])
            before = f"{before}\n{code}" if code.startswith(AFTER) else code
            found.append((f"{guide}:{start}", before + "\n"))
            start = None
    return found


def one(job):
    n, (place, code) = job
    home = work / str(n)
    home.mkdir()
    shutil.copytree(ROOT / "examples", home / "examples")
    (home / "program.tai").write_text(code, encoding="utf-8")
    only_check = re.search(r"\b(serve|serve_n|window|load_onnx)\(", code) is not None
    done = sp.run([tai, "check" if only_check else "run", "program.tai"], cwd=home,
                  input="5\n" * 9 if "input(" in code else "", capture_output=True, text=True, encoding="utf-8", timeout=60)
    return place, "checked" if only_check else "ran", done.returncode, done.stdout + done.stderr


jobs = [b for g in (sys.argv[2:] or GUIDES) for b in blocks(g)]
bad = 0
with ThreadPoolExecutor(3) as pool:
    results = list(pool.map(one, enumerate(jobs)))
for place, how, code, said in results:
    if code:
        bad += 1
        print(f"FAILED {place} ({how})\n{said[-700:]}")
print(f"{len(results) - bad} of {len(results)} fine: {sum(r[1] == 'ran' and not r[2] for r in results)} ran, "
      f"{sum(r[1] == 'checked' and not r[2] for r in results)} only checked")
sys.exit(bad > 0)
