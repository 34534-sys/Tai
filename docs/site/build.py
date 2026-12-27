#!/usr/bin/env python3
"""Makes index.html (English) and th.html (Thai) from page.html.
    python3 docs/site/build.py         write both pages
    python3 docs/site/build.py TAI     also run the example with that program
In page.html, [[English|Thai]] holds both texts, {{cmd|...}} is a command to
copy, {{see|...}} is what the person sees, and {{unix}} is unix.html."""
import html, pathlib, re, subprocess, sys, tempfile

here = pathlib.Path(__file__).parent
source = (here / "page.html").read_text(encoding="utf-8")
source = source.replace("{{unix}}", (here / "unix.html").read_text(encoding="utf-8"))
blocks = {
    "cmd": '<div class="code" data-copy="[[Copy|คัดลอก]]" data-copied="[[Copied|คัดลอกแล้ว]]" data-selected="[[Selected|เลือกให้แล้ว]]"><pre class="wrap" tabindex="0">%s</pre></div>',
    "see": '<p class="label">[[You see|สิ่งที่เห็น]]</p><pre class="see wrap" tabindex="0">%s</pre>',
}
for language, name in enumerate(("index.html", "th.html")):
    kept = []

    def block(found):
        kept.append(html.escape(found[2], quote=False))
        return blocks[found[1]] % f"\0{len(kept) - 1}\0"

    text = re.sub(r"\{\{(cmd|see)\|(.*?)\}\}(?!\})", block, source, flags=re.S)
    text = re.sub(r"\[\[((?:(?!\]\]).)*?)\|(.*?)\]\]", lambda found: found[language + 1], text, flags=re.S)
    text = re.sub("\0(\\d+)\0", lambda found: kept[int(found[1])], text)
    if "[[" in text or "{{" in text:
        sys.exit(f"{name}: a text was left unfilled")
    (here / name).write_text(text, encoding="utf-8")
    if len(sys.argv) > 1:
        code = html.unescape(re.search(r'data-run="basket"[^>]*>(.*?)</pre>', text, re.S)[1])
        shown = html.unescape(re.search(r'data-out="basket"[^>]*>(.*?)</pre>', text, re.S)[1])
        with tempfile.TemporaryDirectory() as folder:
            file = pathlib.Path(folder) / "basket.tai"
            file.write_text(code, encoding="utf-8")
            real = subprocess.run([pathlib.Path(sys.argv[1]).resolve(), file], capture_output=True, encoding="utf-8").stdout.strip()
        if real != shown:
            sys.exit(f"{name}: the example prints {real!r}, the page shows {shown!r}")
        print(f"{name}: the example prints what the page shows")
