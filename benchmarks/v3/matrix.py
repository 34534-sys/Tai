import numpy as np
a = np.full((512, 512), 1.5, dtype=np.float32)
b = np.full((512, 512), 2.0, dtype=np.float32)
c = np.dot(a, b)
print(int(c.sum(dtype=np.float64)))
