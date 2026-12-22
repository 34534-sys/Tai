"""macOS: python3 benchmarks/packages/compare.py ./tai [previous-tai]"""
from pathlib import Path
import csv, re, statistics, subprocess as sp, sys, tempfile, time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

here = Path(__file__).resolve().parent
current = Path(sys.argv[1]).resolve()
versions = {"current":current}
if len(sys.argv)>2:
    versions["previous"]=Path(sys.argv[2]).resolve()
samples=[]

def measure(exe, cwd, label, task, trial, args, prefix):
    start=time.perf_counter_ns()
    p=sp.run(["/usr/bin/time","-l",exe,*args],cwd=cwd,text=True,capture_output=True,timeout=90)
    ms=(time.perf_counter_ns()-start)/1e6
    assert p.returncode==0 and prefix in p.stdout,(task,p.stdout[:160],p.stderr[:360])
    peak=int(re.search(r"(\d+)\s+maximum resident set size",p.stderr)[1])/2**20
    if trial>=0:
        samples.append([label,task,trial,ms,peak])
    return p.stdout

def make_package(path,name,deps):
    (path/"src").mkdir(parents=True)
    (path/"tai.toml").write_text(f'[package]\nname="{name}"\nversion="0.1.0"\n[dependencies]\n'+''.join(f'{k}="../{k}"\n' for k in deps))

with tempfile.TemporaryDirectory() as temp:
    d=Path(temp)
    source=d/"workspace"
    app=source/"app"
    libs=[f"lib{i:02d}" for i in range(32)]
    make_package(source/"base","base",[])
    (source/"base/src/lib.tai").write_text("fn twice(x) = x * 2\n")
    make_package(app,"app",libs)
    (app/"tests").mkdir()
    for name in libs:
        path=source/name
        make_package(path,name,["base"])
        (path/"src/lib.tai").write_text(f"import base\nfn {name}_answer() = twice(21)\n")
        (path/"src/data.tai").write_text("//"+"a"*32765+"\n")
        (app/"tests"/f"test_{name}.tai").write_text(f"import {name}\nassert_eq({name}_answer(),42)\n")
    (app/"src/main.tai").write_text("import lib00\nimport lib31\nprint(lib00_answer()+lib31_answer())\n")
    sp.run([current,"lock"],cwd=app,check=True)
    for i in range(-1,8):
        for label in list(versions)[::(-1 if i%2 else 1)]:
            exe=versions[label]
            lines=measure(exe,app,label,"list",i,["list"],"base 0.1.0")
            assert len(lines.splitlines())==33
            measure(exe,app,label,"test",i,["test"],"32 passed, 0 failed")
        measure(current,app,"current","verify",i,["lock","--check"],"verified 33")
        measure(current,app,"current","tree",i,["tree"],"base 0.1.0 (*)")
    for i in range(-1,4):
        target=d/f"offline {i}"
        measure(current,app,"current","vendor",i,["vendor",target],"exported 33")
    source.rename(d/"not referenced")
    sizes=[p.stat().st_size for p in target.rglob("*") if p.is_file()]
    print("snapshot",len(sizes),"files",sum(sizes),"bytes",flush=True)
    assert sp.check_output([current,"run"],cwd=target,text=True)=="84\n"
    for i in range(3):
        for label in list(versions)[::(-1 if i%2 else 1)]:
            exe=versions[label]
            binary=target/"build/release/app"
            if binary.exists():
                binary.unlink()
            measure(exe,target,label,"cold build",i,["build",*native_flags(exe)],"built ")
            assert sp.check_output([binary],text=True)=="84\n"
            measure(exe,target,label,"warm build",i,["build",*native_flags(exe)],"fresh ")
            assert sp.check_output([binary],text=True)=="84\n"
with (here/"raw.csv").open("w",newline="") as f:
    csv.writer(f).writerows([["version","operation","trial","wall_ms","peak_MiB"],*samples])
with (here/"summary.csv").open("w",newline="") as f:
    writer=csv.writer(f)
    writer.writerow(["version","operation","samples","wall_ms","peak_MiB"])
    for key in sorted(set((s[0],s[1]) for s in samples)):
        rows=[s for s in samples if tuple(s[:2])==key]
        stats=[round(statistics.median(r[i] for r in rows),3) for i in (3,4)]
        writer.writerow([*key,len(rows),*stats])
        print(*key,len(rows),*stats)
