import sys
from time import perf_counter_ns
import numpy as np
n, _, reps = map(int,sys.argv[1:])
a=np.full((n,n),1.5,dtype=np.float32)
b=np.full((n,n),2.0,dtype=np.float32)
print((a@b).sum(dtype=np.float64))
check=0.
start=perf_counter_ns()
for i in range(reps):
    c=a@b
    check+=float(c[i%n,0])
    del c
print((perf_counter_ns()-start)/1e6/reps,check)
