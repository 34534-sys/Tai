"""Run python3 scripts/stream/check.py target/release/tai from the source root."""
import csv
import math
from pathlib import Path
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve()
src = Path(__file__).resolve().with_name("groups.tai")
with tempfile.TemporaryDirectory() as tmp:
    data = Path(tmp) / "input.csv"
    binary = Path(tmp) / "groups"
    reference = {}
    with data.open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f)
        writer.writerow(["market", "category", "price", "qty", "text"])
        for i in range(100000):
            market, category = f"{i%101:04d}", f"T{i%103}"
            price, qty = (i % 101) * 0.25, i % 7
            note = 'ไทย, "quote"\nline' if i % 512 == 0 else "x"
            writer.writerow([market, category, price, qty, note])
            if qty > 1:
                pair = reference.setdefault((market, category), [0, 0])
                pair[0] += price * qty
                pair[1] += 1
    subprocess.run([cli, "build", src, "--native", "--release", "-o", binary], check=True)
    for cmd in [[binary], [cli, "run", src]]:
        lines = subprocess.check_output([*cmd, data], text=True).splitlines()
        if len(lines) != len(reference):
            raise ValueError(f"Wrong group count {len(lines)}")
        for line, (key, (s, n)) in zip(lines, reference.items()):
            a, b, t, k, v = line.split()
            if ((a, b) != key or float(t) != s or int(k) != n
                    or not math.isclose(float(v), s/n, rel_tol=1e-12)):
                raise ValueError((key, line))
        print("Verified groups", len(lines))
