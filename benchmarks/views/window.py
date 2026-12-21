import numpy as np
df = np.arange(2000000, dtype=np.int64)
a = df[df >= 100000]
b = a[a < 1900000]
c = b[:1500000]
print(len(a),len(b),len(c),c.sum())
