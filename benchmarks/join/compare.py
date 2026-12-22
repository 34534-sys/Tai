"""macOS. python3 benchmarks/join/compare.py ./tai"""
from collections import defaultdict
import csv
import re
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile

base = Path(__file__).resolve().parent
tai = Path(sys.argv[1]).resolve()
src = base/"sales.tai"
rows = []
with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp)
    stores = folder/"stores.csv"
    sales = folder/"sales.csv"
    index = defaultdict(list)
    with stores.open("w") as f:
        f.write("store,market,region\n")
        for k in range(10000):
            for j in range(1 + int(k%20 == 0)):
                region = f"R{(k*7+j)%64:02d}"
                f.write(f"{k//4},{k%4},{region}\n")
                index[k//4,k%4].append(region)
    expected = defaultdict(lambda: [0,0])
    with sales.open("w") as f:
        f.write("store,market,price\n")
        for i in range(500000):
            k = i*37%11000
            price = i%701+1
            f.write(f"{k//4},{k%4},{price}\n")
            for key in index.get((k//4,k%4), ["Unknown"]):
                expected[key][0] += price
                expected[key][1] += 1
    print("groups",len(expected),"joined",sum(v[1] for v in expected.values()),"unmatched",expected["Unknown"][1])
    commands = {"Tai run":[tai,"run",src], "pandas":[sys.executable,base/"sales.py"]}
    for mode in ["scan_csv","read_csv"]:
        program = folder/(mode+".tai")
        program.write_text(src.read_text().replace("scan_csv(",mode+"("))
        binary = folder/mode
        subprocess.run([tai,"build",program,"--native", "--release","-o",binary],check=True)
        commands[mode] = [binary]
    order = list(commands)
    for i in range(9):
        for name in order:
            proc = subprocess.run(["/usr/bin/time","-l",*commands[name],sales,stores],
                                  capture_output=True,text=True,check=True)
            lines = proc.stdout.splitlines()
            if len(lines)!=len(expected)+1:
                raise ValueError(lines[:2])
            for k,line in zip(sorted(expected),lines[1:]):
                key,amount,n = line.split()
                if k!=key or [int(amount),int(n)]!=expected[k]:
                    raise ValueError((k,line,expected[k]))
            if i:
                rss=int(re.search(r"(\d+)\s+maximum resident set size",proc.stderr)[1])
                rows.append([i,name,float(lines[0]),rss])
        order=order[1:]+order[:1]
        print("verified",i,flush=True)
with (base/"raw.csv").open("w",newline="") as f:
    csv.writer(f).writerows([["round","system","ms","peak_bytes"],*rows])
with (base/"summary.csv").open("w",newline="") as f:
    w=csv.writer(f)
    w.writerow(["system","median_ms","median_peak_MiB"])
    for name in commands:
        ms,rss=zip(*(row[2:] for row in rows if row[1]==name))
        result=[name,round(median(ms),3),round(median(rss)/1048576,3)]
        print(*result)
        w.writerow(result)
