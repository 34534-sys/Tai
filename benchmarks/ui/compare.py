"""macOS GUI session. Run python3 benchmarks/ui/compare.py ./tai [previous-tai]."""
from pathlib import Path
import csv, re, shutil, statistics, subprocess as sp, sys, tempfile, time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags
root=Path(__file__).resolve().parents[2]
tai=Path(sys.argv[1]).resolve()
before=Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None
samples=[]
def measure(name,cmd,index,expected):
    start=time.perf_counter_ns()
    p=sp.run(["/usr/bin/time","-l",*cmd],capture_output=True,text=True,timeout=45)
    elapsed=(time.perf_counter_ns()-start)/1e6
    assert p.returncode==0 and p.stdout.strip()==expected,(name,p.stdout,p.stderr)
    rss=int(re.search(r"(\d+)\s+maximum resident set size",p.stderr)[1])/2**20
    if index>=0:
        samples.append([name,index,elapsed,rss])

with tempfile.TemporaryDirectory() as tmp:
    d=Path(tmp)
    shutil.copy(root/"examples/history_store.tai",d)
    src=d/"studio.tai"
    src.write_text((root/"examples/desktop.tai").read_text().replace("window(config, desktop)",'''
if args()[0] == "click" {
    events = [{"action":"คำนวณและบันทึก","text":"12,18,24"},{"action":"ลบรายการ","row":0}]
    last = window_test(config, events, desktop)
    assert_eq(len(last.rows),0)
} else {
    initial = window_test(config, [], desktop)
    assert_eq(len(initial.rows),0)
}
print("ok")
''').replace("if len(args()) == 1 { return args()[0] }",'if len(args()) == 1 { return ":memory:" }'))
    sp.run([tai,"build",src,*native_flags(tai),"-o",d/"studio"],check=True)
    cases={"native open":[d/"studio","open"],"run open":[tai,"run",src,"open"],
           "native click":[d/"studio","click"],"run click":[tai,"run",src,"click"]}
    for i in range(-1,8):
        for name in list(cases)[::(-1 if i%2 else 1)]:
            measure(name,cases[name],i,"ok")
    baseline={"current":[tai],"previous":[before]} if before else {"current":[tai]}
    fib=root/"examples/fibonacci.tai"
    expected=sp.check_output([tai,"run",fib],text=True).strip()
    for name,cli in baseline.items():
        sp.run([*cli,"build",fib,*native_flags(cli[0]),"-o",d/name],check=True)
    for i in range(-1,30):
        for name in list(baseline)[::(-1 if i%2 else 1)]:
            measure(name+" CLI",[*baseline[name],"run",fib],i,expected)
            measure(name+" native",[d/name],i,expected)
with (Path(__file__).parent/"raw.csv").open("w",newline="") as f:
    csv.writer(f).writerows([["mode","round","wall_ms","peak_MiB"],*samples])
for name in sorted({s[0] for s in samples}):
    print(name,*[round(statistics.median(s[j] for s in samples if s[0]==name),3) for j in (2,3)])
