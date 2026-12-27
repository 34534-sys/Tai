#!/usr/bin/env python3
"""Write lib/window_page.tai, the page of a window in a browser, from src/ui/.
usage: window_page.py          writes it
       window_page.py check    says whether it is up to date"""
import pathlib
import sys

home = pathlib.Path(__file__).resolve().parents[1]
out = home / "lib/window_page.tai"
text = "// หน้าเว็บของหน้าต่าง เขียนโดย scripts/window_page.py จาก src/ui/\n"
for name, file in (("page", "page.html"), ("script", "app.js"), ("style", "app.css")):
    text += f"fn window_{name}() -> String {{\n    return join([\n"
    for line in (home / "src/ui" / file).read_text().split("\n"):
        line = line.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t")
        text += f'        "{line}",\n'
    text = text[:-2] + '\n    ], "\\n")\n}\n'
if sys.argv[1:] == ["check"]:
    sys.exit(out.read_text() != text and "lib/window_page.tai is old, run scripts/window_page.py")
out.write_text(text)
