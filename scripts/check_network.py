"""Cross-check final and intermediate weights, independent inference, and model validation."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import numpy as np

cli=Path(sys.argv[1]).resolve()
source='''
seed(9)
x = tensor([[0, 1], [1, 0], [2, -1], [0.5, 0.25], [2, 1]])
y = tensor([[0], [1], [0.5], [-0.25], [1.5]])
model = sequential([dense(2, 1)])
save(model, "before")
set_device("cpu")
assert(!attempt(train(model,x,y,device="gpu")).ok)
assert(!attempt(train(model,x,y,device="auto",lr=0.0)).ok)
assert_eq(device(),"cpu")
set_device("auto")
train(model, x, y, epochs = 3, batch_size = 2, shuffle = false, optimizer = args()[0], lr = 0.02, device="cpu")
assert_eq(device(),"auto")
assert_eq(last_backend(),"cpu")
save(model, "after")
print(json_encode(flatten(predict(model, x))))
assert_eq(predict(model, x), predict(load("after"), x))
assert(!attempt(save(model, "before")).ok)
assert(!attempt(train(model, x, y, epochs = 0)).ok)
assert(!attempt(train(model, x, y, batch_size = -1)).ok)
assert(!attempt(train(model, x, y, optimizer = "bad")).ok)
assert(!attempt(train(model, x, y, lerning_rate = 1)).ok)
assert(!attempt(train(model, x, [0])).ok)
assert(!attempt(sequential([dense(2, 3), dense(4, 1)])).ok)
assert(!attempt(dense(0, 2)).ok)
assert(!attempt(predict(model, [[1]])).ok)
assert(!attempt(accuracy([1,0],[2,1])).ok)
assert_eq(accuracy([[0.8,0.2],[0.3,0.7]], [[1,0],[1,0]]), 0.5)
assert_eq(accuracy([0.5,0.3],[1,0]), 1.0)
assert_eq(softmax(tensor([[1000,1000]])), tensor([[0.5,0.5]]))
'''
def read_dense(path):
    data=path.read_bytes()
    assert data[:8]==b'TAI-NN\x00\x01'
    assert struct.unpack('<IBII',data[8:21])==(1,0,2,1)
    return np.frombuffer(data[21:],dtype='<f4').astype(np.float64)
x=np.array([[0,1,1],[1,0,1],[2,-1,1],[.5,.25,1],[2,1,1]])
y=np.array([0,1,.5,-.25,1.5])
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    script=root/'network.tai'
    script.write_text(source)
    exe=root/'nn'
    subprocess.run([cli,'build',script,'--native', '--release','-o',exe],check=True)
    reader=root/'reader.tai'
    reader.write_text('m = load(args()[0])\nprint(json_encode(flatten(predict(m, [[0,1],[1,0],[2,-1],[0.5,0.25],[2,1]]))))\n')
    load=root/'load'
    subprocess.run([cli,'build',reader,'--native', '--release','-o',load],check=True)
    for opt in ['adam','sgd']:
        copies=[]
        for command,read in [([cli,'run',script],[load]),([exe],[cli,'run',reader])]:
            out=subprocess.check_output([*command,opt],cwd=root,text=True)
            assert subprocess.check_output([*read,'after'],cwd=root,text=True)==out
            new=root/'after'
            copies.append(new.read_bytes())
            w=read_dense(root/'before')
            m=v=0
            t=0
            for _ in range(3):
                for i in range(0,len(x),2):
                    a=x[i:i+2]
                    g=2*a.T@(a@w-y[i:i+2])/len(a)
                    t+=1
                    if opt=='adam':
                        m=.9*m+.1*g
                        v=.999*v+.001*g*g
                        g=(m/(1-.9**t))/(np.sqrt(v/(1-.999**t))+1e-8)
                    w-=.02*g
            np.testing.assert_allclose(read_dense(new),w,atol=2e-6)
            np.testing.assert_allclose(json.loads(out),x@w,atol=5e-6)
            new.unlink()
            (root/'before').unlink()
        assert copies[0]==copies[1]
        print(opt,'9 minibatch updates and cross-backend inference passed')
    good=copies[0]
    for bad in [b'',good[:-1],good+b'x',b'BAD'+good[3:],good[:8]+b'\xff'*4+good[12:],
                good[:12]+b'\xff'+good[13:],good[:13]+b'\xff'*8+good[21:],good[:-4]+struct.pack('<f',float('nan'))]:
        (root/'bad').write_bytes(bad)
        for cmd in [[cli,'run',reader],[load]]:
            res=subprocess.run([*cmd,'bad'],cwd=root,capture_output=True)
            assert res.returncode==1 and b'panicked' not in res.stderr, res
    print('malformed models rejected by both backends')
