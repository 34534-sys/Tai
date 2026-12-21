"""Run from project root with two Tai release binaries. macOS only."""
import csv, re, sys, time, subprocess, statistics, os, contextlib, io
from pathlib import Path
os.environ.update(VECLIB_MAXIMUM_THREADS="1", OPENBLAS_NUM_THREADS="1", MKL_NUM_THREADS="1", OMP_NUM_THREADS="1")
root = Path(__file__).parent
bins = [*sys.argv[1:3], sys.executable]
for b in bins:
    print(subprocess.check_output([b,'--version'],text=True).strip(),Path(b).stat().st_size)
def warmed(b,case,expected):
    if b != sys.executable:
        p = subprocess.run([b,'bench',f'benchmarks/{case}.tai'],capture_output=True,text=True,check=True)
        assert p.stdout.split()==[expected]*10
        return float(re.search(r'median ([\d.]+)',p.stderr)[1])
    code = compile((root/f'{case}.py').read_text(),case,'exec')
    timings = []
    for i in range(10):
        env = {}
        with contextlib.redirect_stdout(io.StringIO()) as out:
            start = time.perf_counter_ns()
            exec(code,env)
            timings.append((time.perf_counter_ns()-start)/1e6)
        assert out.getvalue().strip()==expected
        env.clear()
    return statistics.median(timings[1:])
with (root/'raw.csv').open('w') as raw, (root/'summary.csv').open('w') as summary:
    w, s = csv.writer(raw), csv.writer(summary)
    w.writerow(['case','runtime','round','wall_ms','rss_bytes'])
    s.writerow(['case','runtime','wall_ms','peak_MiB','warm_ms'])
    labels=['v0.0.2','v0.0.3','Python']
    for case,expected in [('sum','499999500000'),('fib','196418'),('index','2500000'),('matrix','402653184')]:
        data=[[],[],[]]
        for i in range(12):
            for j in range(3):
                k=(i+j)%3
                cmd=([bins[k],str(root/f'{case}.py')] if k==2 else [bins[k],'run',f'benchmarks/{case}.tai'])
                start=time.perf_counter_ns()
                p=subprocess.run(['/usr/bin/time','-l',*cmd],capture_output=True,text=True,check=True)
                ms=(time.perf_counter_ns()-start)/1e6
                assert p.stdout.strip()==expected
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                if i:
                    data[k].append((ms,rss))
                    w.writerow([case,labels[k],i,ms,rss])
        for k,samples in enumerate(data):
            t,r=zip(*samples)
            row=[case,labels[k],round(statistics.median(t),3),round(statistics.median(r)/1048576,4),round(warmed(bins[k],case,expected),3)]
            print(*row,flush=True)
            s.writerow(row)
