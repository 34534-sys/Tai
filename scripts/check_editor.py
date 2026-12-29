"""What `tai lsp` says about many files and mistakes, from two commands: check_editor.py KNOWN NEW

Every example and every wrong program is opened, asked about in some places, formatted and
changed. The answers must be the same JSON. For a mistake NEW does not name the file that the
editor shows anyway, and names no line of that file for a mistake in a module."""
import json, pathlib, re, subprocess, sys, tempfile

from two import little

home = pathlib.Path(__file__).resolve().parent.parent
files = sorted([*(home / "examples").glob("*.tai"), *(home / "tests/cases/bad").glob("*.tai")])
files += sorted((home / "tests/cases").glob("*.tai"))


def frame(message):
    body = json.dumps(message, ensure_ascii=False).encode()
    return b"Content-Length: %d\r\n\r\n%s" % (len(body), body)


def asked(texts, folder):
    out = [frame(dict(jsonrpc="2.0", id=0, method="initialize", params={}))]
    number = 0

    def ask(method, uri, **more):
        nonlocal number
        number += 1
        params = dict(textDocument=dict(uri=uri), **more)
        out.append(frame(dict(jsonrpc="2.0", id=number, method="textDocument/" + method, params=params)))

    for i, (path, text) in enumerate(texts):
        uri = path or f"untitled:{i}"
        doc = dict(uri=uri, languageId="tai", version=1, text=text)
        out.append(frame(dict(jsonrpc="2.0", method="textDocument/didOpen", params=dict(textDocument=doc))))
        lines = text.split("\n")
        for k in range(6):
            line = (i * 7 + k * 5) % len(lines)
            place = dict(line=line, character=(i + k * 4) % (len(lines[line]) + 2))
            ask("hover", uri, position=place)
            ask("definition", uri, position=place)
        for line in range(min(len(lines), 40)):
            ask("codeAction", uri, range=dict(start=dict(line=line, character=0), end=dict(line=line, character=1)))
        ask("formatting", uri, options=dict(tabSize=[4, 2, 0, 40][i % 4], insertSpaces=i % 3 > 0))
        if i % 10 == 0:
            ask("completion", uri)
        # Half of a file, as somebody writes it.
        change = [dict(text=text[: len(text) * (i % 5 + 1) // 6])]
        out.append(frame(dict(jsonrpc="2.0", method="textDocument/didChange", params=dict(textDocument=dict(uri=uri, version=2), contentChanges=change))))
        ask("codeAction", uri, range=dict(start=dict(line=0, character=0), end=dict(line=0, character=1)))
        if i % 2:
            out.append(frame(dict(jsonrpc="2.0", method="textDocument/didClose", params=dict(textDocument=dict(uri=uri)))))
            ask("hover", uri, position=dict(line=0, character=0))
    out.append(frame(dict(jsonrpc="2.0", id="end", method="nothing")))
    out.append(frame(dict(jsonrpc="2.0", id=None, method="shutdown")))
    out.append(frame(dict(jsonrpc="2.0", method="exit")))
    return b"".join(out)


def plain(answer):
    x = json.loads(answer)
    for d in (x.get("params") or {}).get("diagnostics", []):
        d["message"] = re.sub(r"^(/|C:|\\\\)\S*?(main|ใหม่ 1)\.tai: ", "", d["message"])
        d["message"] = re.sub(r"^(line|บรรทัด) \d+: (?=\w+\.tai: )", "", d["message"])
    return x


def answers(program, given, language):
    done = subprocess.run([program, "lsp"], input=given, capture_output=True, env=little(TAI_LANG=language, HOME="/", TMPDIR=tempfile.gettempdir()))
    if done.returncode or done.stderr:
        print(program, "ended with", done.returncode, done.stderr.decode())
    out, rest = [], done.stdout
    while rest:
        head, rest = rest.split(b"\r\n\r\n", 1)
        size = int(head.split(b":")[1])
        out.append(rest[:size].decode())
        rest = rest[size:]
    return out


wrong = count = 0
with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder).resolve()
    (folder / "helper.tai").write_text("fn inc(x: Int) -> Int = x + 1\n")
    (folder / "broken.tai").write_text("fn inc(x: Int) -> Int = y + 1\n")
    (folder / "main.tai").write_text("old = 1\n")
    texts = [(None, f.read_bytes().decode()) for f in files]
    mains = ["import helper\nprint(inc(2))\n", "import helper\nprint(inc(\"a\"))\n", "import broken\nprint(inc(2))\n", "import none\nx = 1\n",
             "import helper\nprint(int(2))\nprint(incc(2))\n", "import main\n", "x = 1\nx = = 2\n", "fn main_part(a) = a\nprint(main_partt(1))\n", ""]
    texts += [(name, m) for m in mains for name in [(folder / "main.tai").as_uri(), (folder / "ใหม่ 1.tai").as_uri(), None]]
    parts = [texts[i::4] for i in range(4)]
    for language, part in [(["en", "th"][i % 2], x) for i, x in enumerate(parts)]:
        given = asked(part, folder)
        known, new = (answers(p, given, language) for p in sys.argv[1:3])
        count += len(known)
        if len(known) != len(new):
            print("number of answers", len(known), len(new))
            wrong += 1
        for a, b in zip(known, new):
            if plain(a) != plain(b):
                wrong += 1
                if wrong < 12:
                    print("-", a[:700], "\n+", b[:700], "\n")
print(f"{count} answers, {wrong} different")
sys.exit(wrong > 0)
