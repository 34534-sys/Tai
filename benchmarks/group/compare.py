"""macOS: python3 benchmarks/group/compare.py ./tai OLD_TAI [Rscript]"""
import csv
import hashlib
import math
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

root = Path(__file__).resolve().parent
tai = Path(sys.argv[1]).resolve()
r = sys.argv[3] if len(sys.argv)>3 else "Rscript"
src = root / "sales.tai"
rows = []
with tempfile.TemporaryDirectory() as tmp:
    app = Path(tmp) / "sales"
    data = Path(tmp) / "data.csv"
    expected = {}
    with data.open("w", encoding="ascii", newline="") as f:
        f.write("id,category,price,units\n")
        for i in range(500000):
            key = f"G{(i*19+i//113)%64:02d}"
            price = (i*73 + i//11) % 1000 + 1
            f.write(f"{i},{key},{price},{i%9+1}\n")
            if price > 500:
                acc = expected.setdefault(key,[0,0])
                acc[0] += price
                acc[1] += 1
    print(data.stat().st_size, hashlib.sha256(data.read_bytes()).hexdigest(),
          sum(a[1] for a in expected.values()), sum(a[0] for a in expected.values()),flush=True)
    subprocess.run([tai,"build",src,*native_flags(tai),"-o",app],check=True)
    commands = {"Tai native":[app], "Python pandas":[sys.executable,root/"sales.py"],
                "Python csv":[sys.executable,root/"stream.py"], "Tai run":[tai,"run",src], "R base":[r,root/"sales.R"]}
    for name,cli,source in [
        ("Tai v18",sys.argv[2],src),("Tai v19 stream",tai,root/"stream.tai"),
        ("Tai v18 stream",sys.argv[2],root/"stream.tai")]:
        exe = Path(tmp)/name
        subprocess.run([cli,"build",source,*native_flags(cli),"-o",exe],check=True)
        commands[name]=[exe]
    order=list(commands)
    for run in range(11):
        for name in order:
            start=time.perf_counter_ns()
            p=subprocess.run(["/usr/bin/time","-l",*commands[name],data],
                             text=True,capture_output=True)
            wall=(time.perf_counter_ns()-start)/1e6
            if p.returncode:
                raise RuntimeError(p.stderr)
            results=p.stdout.strip().splitlines()
            if len(results)!=len(expected)+1:
                raise ValueError((name,results[:3],p.stderr))
            for line,key in zip(results[1:],sorted(expected)):
                label,total,count,avg=line.split()
                a,b=expected[key]
                if (label!=key or float(total)!=a or float(count)!=b or
                    not math.isclose(float(avg),a/b,rel_tol=1e-12)):
                    raise ValueError((name,line,key,a,b))
            peak=int(re.search(r"(\d+)\s+maximum resident set size",p.stderr)[1])
            if run:
                rows.append([name,run,float(results[0]),wall,peak])
        order=order[1:]+order[:1]
        print("verified round",run,flush=True)
    with (root/"raw.csv").open("w",newline="") as f:
        csv.writer(f).writerows([["system","round","processing_ms","wall_ms","rss_bytes"],*rows])
    with (root/"summary.csv").open("w",newline="") as f:
        w=csv.writer(f)
        w.writerow(["system","processing_ms","wall_ms","peak_MiB"])
        for name in commands:
            a,b,c=zip(*(v[2:] for v in rows if v[0]==name))
            result=[name,round(median(a),3),round(median(b),3),round(median(c)/1048576,3)]
            w.writerow(result)
            print(*result)
