"""Check Tai reverse derivatives against independent float64 central differences."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np

cli = Path(sys.argv[1]).resolve()
rng = np.random.default_rng(21)
code, expected = [], []
def check(expr, function, a, b):
    suffix = str(len(expected))
    x,y = 'a'+suffix,'b'+suffix
    code.extend([x+' = parameter('+json.dumps(a.tolist())+')',
                 y+' = parameter('+json.dumps(b.tolist())+')',
                 'backward('+expr.replace('A',x).replace('B',y)+')'])
    for name,t in [(x,a),(y,b)]:
        code.append(f'print(json_encode(flatten(grad({name}))))')
        dx=np.empty_like(t)
        for i in np.ndindex(t.shape):
            old=t[i]
            t[i]=old+1e-5
            hi=function(a,b)
            t[i]=old-1e-5
            lo=function(a,b)
            t[i]=old
            dx[i]=(hi-lo)/2e-5
        expected.append(dx.ravel())

def sample(shape):
    return rng.integers(-8,9,size=shape).astype(np.float64)/8

for left,right in [((3,),(3,)),((3,),(3,4)),((3,4),(4,)),((2,3),(3,4)),
                   ((2,3,4),(4,2)),((2,1,2,3),(1,3,3,2)),((3,),(2,3,4)),((2,4,3),(3,))]:
    check('tensor_mean((A @ B) * (A @ B))',lambda a,b:np.mean((a@b)**2),sample(left),sample(right))
for left,right in [((2,1,3),(4,1)),((3,4),(4,)),((1,),(2,3,1)),((2,3),())]:
    check('tensor_sum((A - B) * (A + B) / B)',lambda a,b:np.sum((a-b)*(a+b)/b),
          sample(left),np.asarray(sample(right)+3))
for left,right in [((3,),(5,3)),((2,3),(2,3)),((2,3,4),(3,4)),((),(3,4))]:
    check('tensor_sum((A - B) * (A - B))',lambda a,b:np.sum((a-b)**2),np.asarray(sample(left)),sample(right))
check('tensor_mean(relu(reshape(A,[2,3])) + B)',lambda a,b:np.mean(np.maximum(a.reshape(2,3),0)+b),sample((6,))+.0625,sample((3,)))
check('mse(A,B)',lambda a,b:np.mean((a-b)**2),sample((3,5)),sample((3,5)))
check('tensor_sum(transpose(reshape(A,[2,3])) * B)',lambda a,b:np.sum(a.reshape(2,3).T*b),
      sample((6,)),sample((3,2)))
check('tensor_mean(relu(A + B))',lambda a,b:np.mean(np.maximum(a+b,0)),sample((4,3)),sample((3,))+.0625)
for name,fn in [('tanh',np.tanh),('sigmoid',lambda x:1/(1+np.exp(-x))),
                ('softmax',lambda x:np.exp(x)/np.exp(x).sum(axis=-1,keepdims=True))]:
    check(f'tensor_sum({name}(A) * B)',lambda a,b:np.sum(fn(a)*b),sample((2,3,4)),sample((2,3,4)))
code.append("""
q = parameter([2.0,3.0])
backward(tensor_sum((q-q) + (q+q)))
assert_eq(flatten(grad(q)),[2.0,2.0])
p = parameter(2.0)
alias = p
snap = detach(p)
assert_eq(p,snap)
assert_eq([p],[snap])
z = p * p
shared = z * z + z
backward(shared)
assert_eq(sum(grad(p)),36.0)
backward(shared)
assert_eq(sum(grad(alias)),36.0)
old_grad = grad(p)
update(p, 0.125)
assert_eq(sum(alias),-2.5)
assert_eq(sum(old_grad),36.0)
assert_eq(sum(snap),2.0)
assert(!attempt(grad(p)).ok)
assert(!attempt(update(p,0.1)).ok)
assert(!attempt(backward(shared)).ok)
assert(!attempt(backward(snap)).ok)
assert(!attempt(backward(parameter([1,2]))).ok)
assert(!attempt(mse(tensor([1,2]),tensor([1]))).ok)
assert(!attempt(step(p*p,-1)).ok)
backward(p * p)
zero_grad(p)
assert(!attempt(grad(p)).ok)
r = parameter(0.0)
s = parameter(0.0)
assert(!attempt(step(r + s * 1e30, 1e20)).ok)
assert_eq(sum(r),0.0)
assert_eq(sum(s),0.0)
assert_eq(step(p*p,0.1),6.25)
assert_eq(sum(p),-2.0)
""")
with tempfile.TemporaryDirectory() as folder:
    script=Path(folder)/'grads.tai'
    exe=script.with_suffix('')
    script.write_text('\n'.join(code)+'\n')
    subprocess.run([cli,'build',script,'--native', '--release','-o',exe],check=True)
    for cmd in [[cli,'run',script],[exe]]:
        lines=subprocess.check_output(cmd,text=True).splitlines()
        assert len(lines)==len(expected)
        errors=[]
        for i,(line,target) in enumerate(zip(lines,expected)):
            got=np.array(json.loads(line))
            np.testing.assert_allclose(got,target,rtol=2e-5,atol=2e-6,err_msg=f'gradient {i}')
            errors.append(np.max(np.abs(got-target)))
        print(len(lines),'gradients',sum(v.size for v in expected),'elements, max abs error',max(errors))
