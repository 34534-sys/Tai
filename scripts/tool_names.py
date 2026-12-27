"""tool/names.txt: what the editor and the helps know about the names of the language, from the core
in Rust. A line is kind, name and usage with tabs between. Kind 3 is a function, 14 a word, and 4 a
function that can also be meant by value.name(...).
usage: tool_names.py TAI [check]"""
import json, pathlib, re, subprocess, sys

home = pathlib.Path(__file__).resolve().parent.parent


def message(x):
    body = json.dumps(x).encode()
    return b"Content-Length: %d\r\n\r\n" % len(body) + body


document = {"uri": "untitled:a", "version": 1, "text": ""}
asked = [
    {"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": document}},
    {"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {"textDocument": document}},
    {"jsonrpc": "2.0", "method": "exit"},
]
said = subprocess.run([sys.argv[1], "lsp"], input=b"".join(map(message, asked)), capture_output=True, check=True).stdout
answers = []
while said:
    head, said = said.split(b"\r\n\r\n", 1)
    size = int(head.split(b":")[1])
    answers.append(json.loads(said[:size]))
    said = said[size:]
methods = re.search(r'const FUNCTIONS: &str = "(.*?)"', (home / "src/editor.rs").read_text())[1].split(" ")
names = next(x["result"] for x in answers if x.get("id") == 2)
kind = lambda x: 4 if x["label"] in methods else x["kind"]
text = "".join(f"{kind(x)}\t{x['label']}\t{x['detail']}\n" for x in names)
file = home / "tool/names.txt"
if sys.argv[2:] == ["check"]:
    if file.read_text() != text:
        sys.exit("tool/names.txt is old, run scripts/tool_names.py")
else:
    file.write_text(text)
