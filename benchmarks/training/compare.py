"""python3 benchmarks/training/compare.py candidate baseline (macOS)"""
import numpy as np
import csv, os, re, statistics, subprocess as sp, sys, tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags
here = Path(__file__).resolve().parent
rows = []
assert len(sys.argv)==3
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    names = ['candidate','baseline']
    for name,exe in zip(names,sys.argv[1:]):
        sp.run([exe,'build',here/'dense.tai',*native_flags(exe),'-o',root/name],check=True)
    for mode in ('cpu','metal','fallback'):
        reference = None
        for trial in range(-1,9):
            for name in names[::(-1 if trial%2 else 1)]:
                model = root/'model'
                env = os.environ.copy()
                if mode=='fallback':
                    env['TAI_DISABLE_METAL']='1'
                cmd = ['/usr/bin/time','-l',root/name,'auto' if mode=='fallback' else mode,model]
                p = sp.run(cmd,capture_output=True,text=True,check=True,env=env)
                info,result = p.stdout.splitlines()
                ms,device = info.split()
                assert device == ('metal' if mode=='metal' else 'cpu'),info
                rss = int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
                data = model.read_bytes()
                model.unlink()
                if reference is None:
                    reference = (data,result)
                assert data[:48]==reference[0][:48] and len(data)==48+5256*4
                w0,w1=[np.frombuffer(blob,offset=48,dtype='<f4') for blob in (reference[0],data)]
                delta=float(np.max(np.abs(w0-w1)))
                if mode=='metal':
                    np.testing.assert_allclose(w0,w1,atol=2e-6,rtol=0)
                    np.testing.assert_allclose(list(map(float,reference[1].split())),list(map(float,result.split())),atol=1e-9,rtol=2e-5)
                else:
                    assert reference==(data,result),(mode,trial,name,result,reference[1])
                if trial>=0:
                    rows.append([mode,name,trial,float(ms),rss,*map(float,result.split()),delta])
        for name in names:
            group=[r for r in rows if r[:2]==[mode,name]]
            print(mode,name,*[round(statistics.median(r[k] for r in group),4) for k in (3,4)],group[0][5:7],max(r[-1] for r in group),flush=True)
with (here/'raw.csv').open('w') as f:
    w=csv.writer(f)
    w.writerow(['mode','version','trial','train_ms','peak_MiB','loss','prediction_sum','max_param_delta'])
    w.writerows(rows)
