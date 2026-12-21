import time
import numpy as np
import pandas as pd

x = np.arange(2000000, dtype=np.int64) % 1000
data = pd.DataFrame({"price": x, "units": x}, copy=False)
start = time.perf_counter_ns()
data["amount"] = data.price * data.units
data["net"] = data.amount + 7
data["rate"] = data.net / 2.
output = data[data.price >= 500]
print((time.perf_counter_ns()-start)/1e6)
print(len(output), output.net.sum(), output.rate.sum())
