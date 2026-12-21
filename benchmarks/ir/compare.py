"""From project root: python3 benchmarks/ir/compare.py OLD NEW"""
import csv, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path
root = Path(__file__).resolve().parent
versions = dict(zip(['0.0.5','0.0.6'],sys.argv[1:]))
for version,exe in versions.items():
    if subprocess.check_output([exe,'-V'],text=True).strip() != 'Nora Core '+version:
        raise ValueError(exe)
with tempfile.TemporaryDirectory() as work,(root/'raw.csv').open('w') as raw,(root/'summary.csv').open('w') as summary:
    w,s=csv.writer(raw),csv.writer(summary)
    w.writerow(['case','mode','version','round','wall_ms','rss_bytes'])
    s.writerow(['case','mode','version','wall_ms','peak_MiB'])
    for case,expected in [('stats','15499504 645802416'),('recurrence','143759 92750'),('train','2.999999999999445 45009.00180035612')]:
        src = root/(case+'.tai')
        cmds={}
        for v,exe in versions.items():
            binary=Path(work)/(case+v)
            subprocess.run([exe,'build',src,'--release','-o',binary],check=True)
            cmds['run',v]=[exe,'run',src]
            cmds['native',v]=[binary]
        data={k:[] for k in cmds}
        for i in range(9):
            for j in range(4):
                k=list(cmds)[(i+j)%4]
                start=time.perf_counter_ns()
                p=subprocess.run(['/usr/bin/time','-l',*cmds[k]],text=True,capture_output=True,check=True)
                wall=(time.perf_counter_ns()-start)/1e6
                if p.stdout.strip()!=expected: raise ValueError(p.stdout)
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                if i:
                    data[k].append((wall,rss))
                    w.writerow([case,*k,i,wall,rss])
        for k,values in data.items():
            t,m=zip(*values)
            row=[case,*k,round(statistics.median(t),3),round(statistics.median(m)/1048576,4)]
            s.writerow(row)
            print(*row,flush=True)
