"""Run from project root on macOS with old and new release binaries as arguments."""
import csv, re, statistics, subprocess, sys, time
from pathlib import Path

old, new = sys.argv[1:]
for binary in (old, new):
    print(subprocess.check_output([binary, '--version'], text=True).strip(), Path(binary).stat().st_size, 'bytes')
with open('benchmarks/results.csv','w') as output:
    writer = csv.writer(output)
    writer.writerow(['case','version','round','wall_ms','peak_rss_bytes'])
    for case, expected in [('sum','499999500000'),('fib','196418'),('index','2500000'),('matrix','402653184')]:
        binaries = [old,new] if case != 'matrix' else [new]
        data = {b: [] for b in binaries}
        for i in range(12):
            for b in binaries[::1 if i%2 else -1]:
                start = time.perf_counter_ns()
                p = subprocess.run(['/usr/bin/time','-l',b,'run',f'benchmarks/{case}.tai'],capture_output=True,text=True,check=True)
                elapsed = (time.perf_counter_ns()-start)/1e6
                if p.stdout.strip()!=expected:
                    raise ValueError(p.stdout)
                rss = int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                if i:
                    writer.writerow([case,'0.0.1' if b==old else '0.0.2',i,elapsed,rss])
                    data[b].append((elapsed,rss))
        for b in binaries:
            t, mem = zip(*data[b])
            print(case,b,statistics.median(t),'ms',statistics.median(mem)/1048576,'MiB')
