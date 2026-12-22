"""From project root run python3 benchmarks/csv/compare.py target/release/tai."""
import csv, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path
root=Path(__file__).resolve().parent
cli=sys.argv[1]
with tempfile.TemporaryDirectory() as temp,(root/'raw.csv').open('w') as raw,(root/'summary.csv').open('w') as summary:
    path=Path(temp)/'input.csv'
    with path.open('w',encoding='utf-8',newline='') as f:
        csv.writer(f).writerows((i,'ตัวอย่าง,ข้อมูล',i%31) for i in range(100000))
    print('bytes',path.stat().st_size)
    w,s=csv.writer(raw),csv.writer(summary)
    w.writerow(['method','mode','round','wall_ms','peak_bytes'])
    s.writerow(['method','mode','wall_ms','peak_MiB'])
    cmds={}
    for method in ['full','stream']:
        src=root/(method+'.tai')
        app=Path(temp)/method
        subprocess.run([cli,'build',src,'--native', '--release','-o',app],check=True)
        cmds[method,'native']=[app,path]
        cmds[method,'run']=[cli,'run',src,path]
    data={k:[] for k in cmds}
    for i in range(9):
        for j in range(4):
            k=list(data)[(i+j)%4]
            start=time.perf_counter_ns()
            p=subprocess.run(['/usr/bin/time','-l',*cmds[k]],capture_output=True,text=True,check=True)
            ms=(time.perf_counter_ns()-start)/1e6
            if p.stdout.strip()!='4999950000': raise ValueError(p.stdout)
            rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
            if i:
                data[k].append((ms,rss))
                w.writerow([*k,i,ms,rss])
    for k,v in data.items():
        t,m=zip(*v)
        row=[*k,round(statistics.median(t),3),round(statistics.median(m)/1048576,3)]
        print(*row)
        s.writerow(row)
