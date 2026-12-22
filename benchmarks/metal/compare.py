"""macOS: python3 benchmarks/metal/compare.py ./tai"""
import csv,re,statistics,subprocess,sys,tempfile
from pathlib import Path
root=Path(__file__).resolve().parent
rows=[]
rounds=2 if '--pilot' in sys.argv else 6
with tempfile.TemporaryDirectory() as work:
    app=Path(work)/'bench'
    subprocess.run([sys.argv[1],'build',root/'product.tai','--native', '--release','-o',app],check=True)
    for size,reps in [(256,40),(512,20),(1024,10),(1536,6),(2048,4),(3072,3),(4096,2)]:
        modes=['cpu','metal','resident']
        if rounds>2:
            modes.append('auto')
        for r in range(rounds):
            for mode in modes:
                p=subprocess.run(['/usr/bin/time','-l',app,str(size),mode,str(reps)],text=True,capture_output=True)
                if p.returncode: raise RuntimeError(p.stderr)
                cold,first,total,warm,last,check=p.stdout.split()
                assert first==last and (mode=='auto' or first==('metal' if mode=='resident' else mode))
                assert float(total)==3*size**3 and float(check)==3*size*reps
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
                rows.append([size,mode,r,reps,last,float(cold),float(warm),rss])
            modes=modes[1:]+modes[:1]
        for m in sorted(modes):
            subset=[x for x in rows if x[:2]==[size,m]]
            print(size,m,subset[0][4],*[round(statistics.median(x[j] for x in subset),4) for j in [5,6,7]],flush=True)
if rounds>2:
    with (root/'raw.csv').open('w',newline='') as f:
        csv.writer(f).writerows([['size','mode','round','reps','backend','first_ms','warm_ms','peak_MiB'],*rows])
