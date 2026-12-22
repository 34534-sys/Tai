"""macOS: python3 benchmarks/autograd/compare.py ./tai"""
import csv, json, math, re, statistics, subprocess, sys, tempfile
from pathlib import Path

root=Path(__file__).resolve().parent
cli=Path(sys.argv[1]).resolve()
rows=[]
with tempfile.TemporaryDirectory() as tmp:
    exe=Path(tmp)/'xor'
    subprocess.run([cli,'build',root/'train.tai','--native', '--release','-o',exe],check=True)
    commands={'Native':[exe], 'Run':[cli,'run',root/'train.tai'], 'NumPy':[sys.executable,root/'train.py']}
    for epochs in [500,10000]:
        order=list(commands)
        for r in range(9):
            for name in order:
                proc=subprocess.run(['/usr/bin/time','-l',*commands[name],str(epochs)],text=True,capture_output=True)
                if proc.returncode:
                    raise RuntimeError(proc.stderr)
                ms,out,loss=proc.stdout.splitlines()
                values=json.loads(out)
                if len(values)!=4 or not all(abs(x-y)<.001 for x,y in zip(values,[0,1,1,0])):
                    raise ValueError(values)
                if not math.isclose(float(loss),sum((x-y)**2 for x,y in zip(values,[0,1,1,0]))/4,abs_tol=1e-10):
                    raise ValueError(loss)
                rss=int(re.search(r'(\d+)\s+maximum resident set size',proc.stderr)[1])
                if r:
                    rows.append((epochs,name,r,float(ms),rss/2**20,float(loss)))
            order=order[1:]+order[:1]
        for name in commands:
            results=[v for v in rows if v[:2]==(epochs,name)]
            print(epochs,name,*[statistics.median(row[i] for row in results) for i in [3,4,5]],flush=True)
with (root/'raw.csv').open('w',newline='') as f:
    csv.writer(f).writerows([['epochs','system','round','train_ms','peak_MiB','mse'],*rows])
