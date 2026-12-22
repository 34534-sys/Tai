"""macOS. From Tai root run python3 benchmarks/native09/compare.py path/to/tai."""
import csv, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path
root = Path(__file__).resolve().parent
cli = sys.argv[1]
with tempfile.TemporaryDirectory() as work, (root/'raw.csv').open('w') as raw, (root/'summary.csv').open('w') as summary:
    rust = Path(work)/'rust'
    subprocess.run(['rustc','--edition=2024','-O','-Cpanic=abort','-Coverflow-checks=yes','-Cstrip=symbols','benchmarks/rust/main.rs','-o',rust],check=True)
    w,s = csv.writer(raw),csv.writer(summary)
    w.writerow(['case','mode','round','wall_ms','rss_bytes'])
    s.writerow(['case','mode','wall_ms','peak_MiB','executable_bytes'])
    for name,expected in [('sum','499999500000'),('index','2500000'),('fib','196418'),('matrix','402653184')]:
        src = root.parent/(name+'.tai')
        if name == 'matrix':
            single = Path(work)/'single.tai'
            single.write_text('set_workers(1)\n' + src.read_text())
            src = single
        binary = Path(work)/name
        subprocess.run([cli,'build',src,'--native', '--release','-o',binary],check=True)
        cmds = {'run':[cli,'run',src],'native':[binary],'rust':[rust,name]}
        samples = {k:[] for k in cmds}
        for i in range(13):
            for j in range(3):
                k=list(cmds)[(i+j)%3]
                start=time.perf_counter_ns()
                p=subprocess.run(['/usr/bin/time','-l',*cmds[k]],text=True,capture_output=True,check=True)
                elapsed=(time.perf_counter_ns()-start)/1e6
                if p.stdout.strip()!=expected: raise ValueError(p.stdout)
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                if i:
                    samples[k].append((elapsed,rss))
                    w.writerow([name,k,i,elapsed,rss])
        for k,values in samples.items():
            t,m=zip(*values)
            row=[name,k,round(statistics.median(t),4),statistics.median(m)/1048576,Path(cmds[k][0]).stat().st_size]
            print(*row,flush=True)
            s.writerow(row)
