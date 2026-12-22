"""python3 benchmarks/training/phases.py candidate baseline"""
import csv, statistics, subprocess as sp, sys, tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags
here=Path(__file__).resolve().parent
rows=[]
with tempfile.TemporaryDirectory() as d:
    for name,exe in zip(('candidate','baseline'),sys.argv[1:]):
        app=Path(d)/name
        sp.run([exe,'build',here/'phases.tai',*native_flags(exe),'-o',app],check=True)
        for mode in ['cpu','metal']:
            lines=sp.check_output([app,mode],text=True).splitlines()
            assert len(lines)==12
            group=[]
            for i,line in enumerate(lines[2:]):
                *times,backend=line.split()
                assert backend==mode
                group.append([float(t) for t in times])
                rows.append([name,mode,i,*group[-1]])
            print(name,mode,*[round(statistics.median(col),5) for col in zip(*group)])
with (here/'phases.csv').open('w') as f:
    w=csv.writer(f)
    w.writerow(['version','device','trial','prep_ms','transfer_branch_ms','forward_ms','backward_ms'])
    w.writerows(rows)
