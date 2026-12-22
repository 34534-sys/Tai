"""Exercise Point Studio from a single Tai executable, without repository resources."""
import contextlib
import http.client
import json
import os
from pathlib import Path
import queue
import re
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

cli = Path(sys.argv[1]).resolve()


def run(folder, *cmd, ok=True):
    p = sp.run(cmd, cwd=folder, capture_output=True, text=True, timeout=90)
    assert (p.returncode == 0) == ok, (cmd, p.stdout, p.stderr)
    return p.stdout if ok else p.stderr


@contextlib.contextmanager
def server(folder, cmd, prefix):
    env = dict(os.environ, TAI_WINDOW="browser", TAI_NO_BROWSER="1")
    with sp.Popen(cmd, cwd=folder, env=env, stderr=sp.PIPE, text=True) as proc:
        try:
            lines = queue.Queue()
            threading.Thread(target=lambda: lines.put(proc.stderr.readline()), daemon=True).start()
            line = lines.get(timeout=15)
            assert line.startswith(prefix), line
            url = urlsplit(line[len(prefix):].strip())
            assert url.hostname == "127.0.0.1" and url.port
            token = parse_qs(url.query).get("t", [""])[0]

            def request(path, event=None, status=200):
                conn = http.client.HTTPConnection("127.0.0.1", url.port, timeout=8)
                try:
                    if event is None:
                        conn.request("GET", path)
                    else:
                        headers = {"X-Tai-Token": token, "Content-Type": "application/json"}
                        conn.request("POST", path, json.dumps(event).encode(), headers)
                    response = conn.getresponse()
                    data = response.read().decode()
                    assert response.status == status, (path, response.status, data)
                    return data
                finally:
                    conn.close()

            try:
                yield request
            except Exception:
                if proc.poll() is None:
                    proc.kill()
                print("server exited", proc.wait(timeout=8), proc.stderr.read(),file=sys.stderr)
                raise
            if token:
                request("/close", {})
                assert proc.wait(timeout=8) == 0
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=8)


def check_text_section(exe):
    """A valid signature alone cannot detect load commands overwriting code."""
    commands = run(exe.parent, "otool", "-l", exe)
    match = re.search(r"sectname __text\s+segname __TEXT\s+addr \S+\s+size (0x[0-9a-fA-F]+)\s+offset (\d+)", commands)
    assert match, "missing Mach-O text section"
    size, offset = int(match[1], 16), int(match[2])
    with cli.open("rb") as original, exe.open("rb") as built:
        original.seek(offset)
        built.seek(offset)
        expected = original.read(size)
        assert len(expected) == size and expected == built.read(size), "embedded code changed"
    run(exe.parent, "codesign", "--verify", "--strict", exe)


def verify(folder, cmd):
    db = folder / "studio.sqlite"
    assert "ทายถูก 6 จาก 6 จุด" in run(folder, *cmd)
    with contextlib.closing(sqlite3.connect(db)) as conn:
        conn.row_factory = sqlite3.Row
        rows = [dict(r) for r in conn.execute("SELECT x,y,actual,predicted FROM studio_points ORDER BY rowid")]
        assert len(rows) == 6 and all(r["actual"] == r["predicted"] for r in rows)
        csv = folder / "points.csv"
        initial = csv.read_bytes()
        csv.write_bytes(initial + b"0.2,0.8,1,1,0,1\n")
        assert "exactly one" in run(folder, *cmd, ok=False)
        assert conn.execute("SELECT count(*) FROM studio_points").fetchone()[0] == 6
        csv.write_bytes(initial + b"0.2,0.8,0,0,1,1\n")
        with server(folder, [*cmd, "web", "0"], "Tai listening ") as get:
            assert json.loads(get("/results")) == rows
            html = get("/")
            assert "ทายถูก 6 จาก 6 จุด" in html and "ตะวันออก" in html
            assert "background" in get("/style.css")
            get("/unknown", status=404)
            assert "7 จุด" in run(folder, *cmd)
            latest = json.loads(get("/results"))
            assert len(latest) == 7 and latest[-1]["actual"] == "เหนือ"
        assert conn.execute("SELECT count(*) FROM studio_points").fetchone()[0] == 13
        assert conn.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
    with server(folder, [*cmd, "app"], "Tai window ") as post:
        def view(action, text=""):
            return json.loads(post("/event", {"action": action, "text": text}))["rows"]
        assert len(view("open")) == 7
        subset = view("ค้นหา", "เหนือ")
        assert len(subset) == 3 and all(row[-1] == "เหนือ" for row in subset)
        assert len(view("ทั้งหมด")) == 7


with tempfile.TemporaryDirectory(prefix="Tai ทดลอง ") as tmp:
    root = Path(tmp)
    project = root / "demo"
    run(root, cli, "new", "demo", "--studio")
    run(root, cli, "new", "demo", "--studio", ok=False)
    run(project, cli, "test")
    run(project, cli, "check")
    modes = [("embedded", [])]
    if sys.platform == "darwin" and "--native" in sys.argv[2:]:
        modes.append(("native", ["--native", "--release"]))
    for label, flags in modes:
        folder = root / label
        folder.mkdir()
        exe = folder / ("studio.exe" if os.name == "nt" else "studio")
        run(project, cli, "build", *flags, "-o", exe)
        if sys.platform == "darwin" and label == "embedded":
            check_text_section(exe)
        shutil.copy(project / "points.csv", folder)
    verify(project, [cli, "run", "--"])
    print("Studio interpreter passed", flush=True)
    shutil.rmtree(project)
    for label, _ in modes:
        folder = root / label
        verify(folder, [folder / ("studio.exe" if os.name == "nt" else "studio")])
        print("Studio", label, "passed without source files", flush=True)
