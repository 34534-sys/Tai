#!/usr/bin/env python3
"""Runs cells in a real Jupyter kernel: python3 scripts/check_jupyter.py TAI

Installs nothing: the list of kernels is in a folder that goes away again.
"""
import os
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TAI = os.path.abspath(sys.argv[1])
home = tempfile.TemporaryDirectory()
os.environ.update(JUPYTER_DATA_DIR=home.name, IPYTHONDIR=home.name, TAI_BIN=TAI, TAI_LANG="en")
os.environ["JUPYTER_CONFIG_DIR"] = os.environ["JUPYTER_RUNTIME_DIR"] = home.name

import subprocess

from jupyter_client.manager import KernelManager

subprocess.run([sys.executable, ROOT / "editors/jupyter/tai_kernel.py", "install"], check=True)
manager = KernelManager(kernel_name="tai")
manager.start_kernel()
client = manager.client()
client.start_channels()
client.wait_for_ready(timeout=60)


def run(code, stop=None, answer=None):
    """What the cell shows: (kind, text), in order."""
    this = client.execute(code, allow_stdin=answer is not None, stop_on_error=False)
    seen, start = [], time.monotonic()
    while True:
        if answer is not None:
            asked = client.get_stdin_msg(timeout=30)
            seen.append(("ask", asked["content"]["prompt"]))
            client.input(answer)
            answer = None
        if stop is not None and time.monotonic() - start > stop:
            manager.interrupt_kernel()
            stop = None
        try:
            message = client.get_iopub_msg(timeout=0.2)
        except Exception:
            assert time.monotonic() - start < 60, f"no end: {code}"
            continue
        if message["parent_header"].get("msg_id") != this:
            continue
        kind, content = message["msg_type"], message["content"]
        if kind == "stream":
            seen.append((content["name"], content["text"]))
        elif kind == "execute_result":
            seen.append(("value", content["data"]))
        elif kind == "error":
            seen.append(("error", content["evalue"]))
        elif kind == "status" and content["execution_state"] == "idle":
            return seen


try:
    assert run("x = 20\nfn twice(n: Int) -> Int = n * 2") == []
    assert run("print(\"สวัสดี\")\ntwice(x) + 2") == [("stdout", "สวัสดี\n"), ("value", {"text/plain": "42"})]
    (kind, text), = run("y = 5\nprint(z)")
    assert kind == "error" and "line 2: unknown variable 'z'" in text, text
    (kind, data), = run('chart("line", [1, 2, 3], [3, 1, 2], title = "ยอดขาย")')
    assert data["image/svg+xml"].startswith("<svg"), data
    assert run('name = input("Name? ")\nprint(name)', answer="Som") == [("ask", "Name? "), ("stdout", "Som\n")]
    for endless in ["while true { }", "fn f(n: Int) -> Int = f(n - 1) + f(n - 2)\nwhile true { a = attempt(f(9)) }"]:
        (kind, text), = run(endless, stop=1)
        assert kind == "error" and "stopped" in text, text
    assert run("[x, y]") == [("value", {"text/plain": "[20, 5]"})]
    # It waits outside of Tai, where nothing can stop it.
    begin = time.monotonic()
    (kind, text), = run("fn page(r) = text_response(200, \"\")\nserve(0, page)", stop=1)[-1:]
    assert kind == "error" and ("ended" in text), text
    assert time.monotonic() - begin < 20
    assert run("1 + 1") == [("value", {"text/plain": "2"})]
    if os.name != "nt":
        assert run('run_live("echo", ["from outside"])')[0] == ("stdout", "from outside\n")
finally:
    client.stop_channels()
    del client
    manager.shutdown_kernel(now=True)
    home.cleanup()
print("Jupyter: variables stay between cells, errors, charts, input and stop all work")
