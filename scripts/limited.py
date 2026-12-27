"""Runs a program that nobody has read, such as a random one, without letting it take the memory
of the whole computer. One of them once took 23 GB.

macOS does not keep RLIMIT_AS, so the memory in use is looked at 20 times a second.
"""

import ctypes
import subprocess
import sys

MOST = 2 << 30


class TooLarge(Exception):
    pass


class Usage(ctypes.Structure):
    # rusage_info_v0 of <sys/resource.h>
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in ["user", "system", "idle", "interrupts", "pageins", "wired", "resident", "footprint", "start", "exit"]
    ]


SYSTEM = ctypes.CDLL(None) if sys.platform == "darwin" else None


def memory(pid):
    """What the process uses now in bytes, or 0 if it is gone."""
    if SYSTEM:
        found = Usage()
        return found.footprint if SYSTEM.proc_pid_rusage(pid, 0, ctypes.byref(found)) == 0 else 0
    try:
        with open(f"/proc/{pid}/status") as f:
            return next((int(x.split()[1]) << 10 for x in f if x.startswith("VmRSS")), 0)
    except OSError:
        return 0


def run(command, timeout, most=MOST, **more):
    """Like subprocess.run with its output captured. Raises TooLarge over `most` bytes."""
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **more) as p:
        for _ in range(int(timeout * 20)):
            try:
                out, err = p.communicate(timeout=0.05)
                return subprocess.CompletedProcess(command, p.returncode, out, err)
            except subprocess.TimeoutExpired:
                if memory(p.pid) > most:
                    p.kill()
                    raise TooLarge(command)
        p.kill()
        raise subprocess.TimeoutExpired(command, timeout)


if __name__ == "__main__":
    # Its own check: one program that takes memory and one that does not stop.
    for code, wanted in [
        ("x = []\nwhile True: x.append(bytearray(1 << 24))", TooLarge),
        ("while True: pass", subprocess.TimeoutExpired),
    ]:
        try:
            run([sys.executable, "-c", code], 2)
            raise SystemExit("was not stopped")
        except wanted:
            pass
    assert run([sys.executable, "-c", "print(1)"], 5).stdout == b"1\n"
    print("ok")
