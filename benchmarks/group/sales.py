import sys
import time
import pandas as pd

path = sys.argv[1]
start = time.perf_counter_ns()
sales = pd.read_csv(path)
selected = sales.loc[sales.price > 500, ["category", "price"]]
totals = selected.groupby("category", sort=True).price.agg(
    total="sum", orders="size", average="mean")
print((time.perf_counter_ns() - start) / 1e6)
for row in totals.itertuples():
    print(*row)
