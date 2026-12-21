"""Float32 NumPy full-batch MSE with hand-written gradients and Adam."""
import json
import sys
from time import perf_counter_ns
import numpy as np

x=np.array([[0,0],[0,1],[1,0],[1,1]],dtype=np.float32)
y=np.array([[0],[1],[1],[0]],dtype=np.float32)
data=np.fromfile(sys.argv[1],dtype='<f4',offset=12+9*4)
assert data.shape==(33,)
w,b,v,c=data[:16].reshape(2,8),data[16:24],data[24:32].reshape(8,1),data[32:]
first=np.zeros_like(data)
second=np.zeros_like(data)
start=perf_counter_ns()
for t in range(1,501):
    h=np.tanh(x@w+b)
    z=1/(1+np.exp(-(h@v+c)))
    d=.5*(z-y)*z*(1-z)
    dh=(d@v.T)*(1-h*h)
    g=np.concatenate([(x.T@dh).ravel(),dh.sum(axis=0),(h.T@d).ravel(),d.sum(axis=0)])
    first=.9*first+.1*g
    second=.999*second+.001*g*g
    data-=.03*(first/(1-.9**t))/(np.sqrt(second/(1-.999**t))+1e-8)
print((perf_counter_ns()-start)/1e6)
print(json.dumps((1/(1+np.exp(-(np.tanh(x@w+b)@v+c)))).ravel().tolist()))
