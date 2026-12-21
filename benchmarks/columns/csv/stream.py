import csv
import sys
import time

start = time.perf_counter_ns()
groups = {}
with open(sys.argv[1], encoding="utf-8", newline="") as stream:
    rows = csv.reader(stream)
    next(rows)
    for _, key, raw, _ in rows:
        price = int(raw)
        if price > 500:
            if key not in groups:
                groups[key] = [0, 0]
            item = groups[key]
            item[0] += price
            item[1] += 1
totals = [(k, a, b, a/b) for k, (a,b) in sorted(groups.items())]
print((time.perf_counter_ns() - start) / 1e6)
for row in totals:
    print(*row)
