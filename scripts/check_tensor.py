"""Compare complete Float32 outputs with NumPy under both Tai backends."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np

cli = Path(sys.argv[1]).resolve()
rng = np.random.default_rng(2026)
code, answers = [], []

def emit(expr, value):
    code.append(f'print(json_encode(shape({expr})))')
    code.append(f'print(json_encode(flatten({expr})))')
    answers.append(np.asarray(value, dtype=np.float32))

def sample(shape):
    return rng.integers(-16,17,size=shape).astype(np.float32)/8

def literal(a):
    return 'tensor('+json.dumps(a.tolist())+')'

for j,(aa,bb) in enumerate([
    ((4,), (4,)), ((3,), (3,7)), ((3,4),(4,)), ((4,5),(5,16)),
    ((2,3,4),(4,5)), ((1,2,3,4),(3,1,4,5)), ((2,4,5),(2,5,16)),
    ((7,1),(1,9)), ((2,3,7),(7,)), ((3,),(4,3,2))]):
    x,y = sample(aa),sample(bb)
    code.extend([f'x{j} = {literal(x)}', f'y{j} = {literal(y)}'])
    emit(f'x{j} @ y{j}', x@y)
    if len(aa)>1:
        emit(f'transpose(x{j})', x.swapaxes(-1,-2))
    emit(f'reshape(x{j}, [{x.size}])',x.flatten())
for j,(aa,bb) in enumerate([((2,1,3),(4,1)),((3,4),(4,)),((3,4),(3,4)),((1,),(3,1,1))]):
    x,y=sample(aa),sample(bb)+4
    code.extend([f'a{j} = {literal(x)}',f'b{j} = {literal(y)}'])
    for op,func in [('+',np.add),('-',np.subtract),('*',np.multiply),('/',np.divide)]:
        emit(f'a{j} {op} b{j}',func(x,y))
    emit(f'relu(1.0 - 2 * a{j})',np.maximum(1-2*x,0))
code.extend(['fn predict20(a: Tensor, b: Tensor) -> Tensor = a @ b',
             'set_workers(1)',
             'left = tensor_fill([4, 96, 96], 0.25)',
             'right = tensor_fill([96, 96], 0.5)',
             'single = predict20(left, right)',
             'set_workers(0)',
             'multi = left @ right',
             'assert_eq(single, multi)',
             'assert_eq(sum(multi), 442368.0)',
             'assert_eq(tensor_at(multi, [3, 95, 95]), f32(12))'])
code.extend(["fn sample20(i: Int) -> Int = (i % 17) - 8",
             "large = reshape(tensor(parallel_map(0, 16512, sample20)), [129, 128])"])
large = (np.arange(16512,dtype=np.int64)%17-8).reshape(129,128)
emit("large @ transpose(large)",large@large.T)
emit("tensor([1,2]) - tensor([[1,3],[2,0]])",np.array([[0,-1],[-1,2]]))
for bad in ['tensor([[1],[1,2]])','tensor([1,[2]])','tensor([])','tensor_fill([0],1)',
            'tensor_fill([67108865],1)','tensor_fill([2,-1],1)','reshape(x0,[3])',
            'x0 @ x1','x0 + x1','tensor_at(x0,[4])','tensor_at(x0,[])',
            'x0 / 0','transpose(x0)','tensor_fill([8193,1],1) @ tensor_fill([1,8193],1)']:
    code.append('assert(!attempt('+bad+').ok)')
with tempfile.TemporaryDirectory() as folder:
    p=Path(folder)/'check.tai'
    app=p.with_suffix('')
    p.write_text('\n'.join(code)+'\n')
    subprocess.run([cli,'check',p],check=True)
    subprocess.run([cli,'build',p,'--native', '--release','-o',app],check=True)
    for cmd in [[cli,'run',p],[app]]:
        lines=subprocess.check_output(cmd,text=True).splitlines()
        assert len(lines)==len(answers)*2
        for i,ref in enumerate(answers):
            shape=json.loads(lines[i*2])
            assert list(ref.shape)==shape,(i,ref.shape,shape)
            np.testing.assert_allclose(json.loads(lines[i*2+1]),ref.ravel(),rtol=1e-6,atol=1e-6)
    print(f'NumPy {np.__version__}: {len(answers)} tensor comparisons per backend passed')
