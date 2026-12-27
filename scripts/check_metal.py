"""Check actual Metal execution, whole outputs, device switching and gradients."""
import json,os
import subprocess
import sys
import tempfile
from pathlib import Path
import numpy as np

cli=Path(sys.argv[1]).resolve()
code=['fn generate(i: Int) -> Int = (i % 13) - 6', 'if !metal_available() { assert(!attempt(set_device("metal")).ok)\ndisabled_model = sequential([dense(1,1)])\nassert(!attempt(train(disabled_model,[[1]],[1],epochs=1,device="metal")).ok)\nassert_eq(device(),"auto") } else {', 'assert(metal_available())' ,'assert_eq(device(),"auto")',
      'assert(!attempt(set_device("invalid")).ok)','set_device("metal")',
      'assert_eq(device(),"metal")']
answers=[]
def emit(expr,answer):
    key='result'+str(len(answers))
    code.extend([f'{key} = {expr}', 'assert_eq(last_backend(),"metal")',
                 f'print(json_encode(shape({key})))',f'print(json_encode(flatten(to_cpu({key}))))'])
    answers.append(np.asarray(answer,dtype=np.float32))
rng=np.random.default_rng(23)
for j,(aa,bb) in enumerate([
    ((5,),(5,)),((3,),(3,7)),((4,3),(3,)),((3,5),(5,7)),((4,8),(8,16)),
    ((2,3,5),(2,5,4)),((1,2,3,4),(3,1,4,5)),((3,),(4,3,2)),((5,2,3),(3,)),
    ((129,1,2),(2,3)),((1025,1,2),(1025,2,1))]):
    for name,shape in [('a',aa),('b',bb)]:
        code.extend([f'{name}{j} = reshape(tensor(parallel_map(0, {np.prod(shape)}, generate)), {list(shape)})'])
    def vals(shape):
        return (np.arange(np.prod(shape))%13-6).reshape(shape)
    emit(f'to_metal(a{j}) @ b{j}',vals(aa)@vals(bb))
x=rng.normal(size=(17,23)).astype('f')
y=rng.normal(size=(23,19)).astype('f')
for n,v in [('x',x),('y',y)]:
    code.append(f'{n} = to_metal(tensor({json.dumps(v.tolist())}))')
def mm(a,b):
    return np.einsum('ij,jk->ik',a,b,dtype=np.float64,optimize=False)
emit('x @ y',mm(x,y))
emit('result11 @ transpose(y)',mm(mm(x,y),y.T))
code.extend(['p = parameter(x)','q = parameter(y)','backward(tensor_sum(p @ q))'])
emit('grad(p)',mm(np.ones((17,19)),y.T))
emit('grad(q)',mm(x.T,np.ones((17,19))))
weights=rng.normal(size=(17,19)).astype('f')
code.extend([f'upstream = tensor({json.dumps(weights.tolist())})',
             'backward(tensor_sum((p @ q) * upstream))'])
emit('grad(p)',mm(weights,y.T))
emit('grad(q)',mm(x.T,weights))
code.extend(['assert(!attempt(to_metal(p)).ok)' ,'assert_eq(reshape(to_metal(x), [391]), reshape(x, [391]))',
             'set_device("cpu")','cpu = x @ y','assert_eq(last_backend(),"cpu")',
             'set_device("auto")','small = x @ y','assert_eq(last_backend(),"cpu")',
             'set_device("cpu")','seed(42)','model = sequential([dense(2, 4), tanh(), dense(4, 1)])',
             'data = tensor([[1, 2], [2, 3], [3, 4]])',
             'train(model, data, [1,2,3], epochs = 5, batch_size = 2, device="metal")','assert_eq(device(),"cpu")',
             'assert_eq(last_backend(),"metal")','set_device("metal")','gpu_pred = predict(model,data)',
             'set_device("cpu")','cpu_pred = predict(model,data)',
             'assert(sum(mse(cpu_pred, gpu_pred)) < 0.000001)'])
code.extend(['set_device("auto")','big = to_metal(tensor_fill([1536,1536], 1))',
             'assert_eq(sum(big @ big), 3623878656.0)','assert_eq(last_backend(), "metal")',
             'set_workers(1)','assert_eq(sum(big @ big), 3623878656.0)','assert_eq(last_backend(), "cpu")',
             '}', 'if !metal_available() { xcpu = tensor_fill([2,2],2); assert_eq(sum(xcpu @ xcpu),32.0); assert_eq(last_backend(),"cpu"); print("disabled") }'])
with tempfile.TemporaryDirectory() as tmp:
    script=Path(tmp)/'gpu.tai'
    script.write_text('\n'.join(code)+'\n')
    app=script.with_suffix('')
    subprocess.run([cli,'build',script,'--native', '--release','-o',app],check=True)
    ways=[[cli,'run',script],[app]]
    # A program without Rust inside, made by the maker written in Tai, for each processor of TAI_CPU.
    for i,cpu in enumerate(os.environ.get("TAI_CPU","arm64").split() if "TAI_MAKER" in os.environ else []):
        own=Path(tmp)/f"own{i}"
        subprocess.run([os.environ["TAI_MAKER"],Path(__file__).resolve().parents[1]/"run",cpu,script,own],check=True)
        own.chmod(0o755)
        ways.append([own])
    for cmd in ways:
        assert subprocess.check_output(cmd,text=True,env=dict(os.environ,TAI_DISABLE_METAL="1")).strip()=="disabled"
        out=subprocess.check_output(cmd,text=True).splitlines()
        if out==["disabled"]:
            if "--require-metal" in sys.argv: raise RuntimeError("actual Metal device required")
            print("No GPU available. Verified CPU fallback only.")
            continue
        assert len(out)==2*len(answers)
        worst=0
        for i,expected in enumerate(answers):
            assert json.loads(out[2*i])==list(expected.shape)
            actual=np.array(json.loads(out[2*i+1]))
            np.testing.assert_allclose(actual,expected.ravel(),atol=4e-5,rtol=2e-5,err_msg=str(i))
            worst=max(worst,float(np.max(np.abs(actual-expected.ravel()))))
        print('Metal',len(answers),'outputs',sum(x.size for x in answers),'values, max abs error',worst)
