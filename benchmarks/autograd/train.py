"""The same network with hand-written NumPy gradients."""
import json
import sys
from time import perf_counter_ns
import numpy as np

def array(x):
    return np.asarray(x,dtype=np.float32)

x=array([[0,0],[0,1],[1,0],[1,1]])
y=array([[0],[1],[1],[0]])
w=array([[.4,-.1,.7],[-.2,.6,.5]])
b=array([.1,.05,-.8])
v=array([[.5],[.4],[-.5]])
c=array([.1])
epochs=int(sys.argv[1])
start=perf_counter_ns()
for _ in range(epochs):
    h=np.maximum(0,x@w+b)
    out=h@v+c
    d=(out-y)*.5
    dh=(d@v.T)*(h>0)
    w-=.1*(x.T@dh)
    b-=.1*dh.sum(axis=0)
    v-=.1*(h.T@d)
    c-=.1*d.sum(axis=0)
print((perf_counter_ns()-start)/1e6)
out=np.maximum(0,x@w+b)@v+c
print(json.dumps(out.ravel().tolist()))
print(np.mean((out-y)**2))
