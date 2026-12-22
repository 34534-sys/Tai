"""Compare fixed() with Python formatting. Usage: python3 scripts/check_fixed.py TAI"""
import random, subprocess, sys, tempfile
from decimal import Decimal, getcontext
from pathlib import Path

getcontext().prec = 60
random.seed(2026)
rows = []
while len(rows) < 12000:
    x = random.choice([random.uniform(-1, 1), random.uniform(-1e6, 1e6), random.uniform(-1, 1) * 10 ** random.randrange(-12, 15), random.randrange(-9999, 9999) / 1000])
    digits = random.randrange(16)
    # Exact ties differ on purpose: Tai rounds them away from zero, Python to even.
    if abs(Decimal(x).scaleb(digits)) % 1 == Decimal('0.5'):
        continue
    want = f'{x:.{digits}f}'
    if not want.strip('-0.'):
        want = want.lstrip('-')
    rows.append((repr(x), digits, want))
with tempfile.TemporaryDirectory() as d:
    data = Path(d, 'values.csv')
    data.write_text(''.join(f'{x},{n}\n' for x, n, _ in rows))
    prog = Path(d, 'main.tai')
    prog.write_text(f'for row in csv_rows("{data.as_posix()}") {{ print(fixed(parse_float(row[0]), parse_int(row[1]))) }}\n')
    got = subprocess.run([sys.argv[1], 'run', str(prog)], capture_output=True, text=True, check=True, timeout=60).stdout.split()
bad = [(r, g) for r, g in zip(rows, got) if r[2] != g]
assert len(got) == len(rows) and not bad, bad[:5]
print(f'fixed() matches Python on {len(rows)} values')
