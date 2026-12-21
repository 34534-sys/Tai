import sys
import time
import pandas as pd

start = time.perf_counter_ns()
stores = pd.read_csv(sys.argv[2])
sales = pd.read_csv(sys.argv[1])
joined = sales.merge(stores, on=["store", "market"], how="left")
joined["region"] = joined["region"].fillna("Unknown")
report = joined.groupby("region", sort=True).price.agg(total="sum", orders="size")
print((time.perf_counter_ns()-start)/1e6)
for row in report.itertuples():
    print(*row)
