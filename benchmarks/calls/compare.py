"""python3 benchmarks/calls/compare.py path/to/old/tai target/release/tai"""
from pathlib import Path
import csv, statistics, subprocess, sys, tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

root = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as tmp:
    bins = []
    for i, cli in enumerate(sys.argv[1:]):
        exe = Path(tmp)/str(i)
        version = subprocess.check_output([cli, '-V'], text=True).strip()
        subprocess.run([cli,'build',root/'calls.tai',*native_flags(cli),'-o',exe],check=True)
        bins.append((version,exe))
    rust = Path(tmp)/'rust'
    subprocess.run(['rustc','--edition=2024','-O','-Cpanic=abort','-Coverflow-checks=yes',root/'calls.rs','-o',rust],check=True)
    bins.append(('Rust',rust))
    rows = []
    for i in range(16):
        for name, exe in bins:
            ms, value = subprocess.check_output([exe,'34'],text=True).split()
            assert value == '5702887', value
            if i:
                rows.append((i,name,float(ms)))
        bins = bins[1:]+bins[:1]
    for name, _ in bins:
        print(name,statistics.median(t for _,v,t in rows if v==name))
    with (root/'raw.csv').open('w',newline='') as f:
        csv.writer(f).writerows([('round','compiler','ms'),*rows])
