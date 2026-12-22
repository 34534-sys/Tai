"""macOS: python3 benchmarks/sqlite/compare.py ./tai [Rscript]"""
from pathlib import Path
import csv,re,sqlite3,statistics,subprocess as sp,sys,tempfile,time

root=Path(__file__).resolve().parent
tai=Path(sys.argv[1]).resolve()
r=sys.argv[2] if len(sys.argv)>2 else "Rscript"
with tempfile.TemporaryDirectory() as d:
    tmp=Path(d)
    sp.run([tai,"build",root/"shop.tai","--native", "--release","-o",tmp/"native"],check=True)
    sp.run(["rustc","--edition=2024","-O",root/"shop.rs","-o",tmp/"rust"],check=True)
    cmds={"Tai native":[tmp/"native"],"Python":[sys.executable,root/"shop.py"],
          "Rust":[tmp/"rust"],"Tai run":[tai,"run",root/"shop.tai"],"R":[r,root/"shop.R"]}
    order=list(cmds)
    rows=[]
    for i in range(11):
        for mode in order:
            path=tmp/f"{mode}-{i}.db"
            start=time.perf_counter()
            p=sp.run(["/usr/bin/time","-l",*cmds[mode],path],text=True,capture_output=True,timeout=30)
            wall=(time.perf_counter()-start)*1000
            if p.returncode:
                raise RuntimeError(p.stderr)
            insert,read,count,total=map(float,p.stdout.split())
            assert (count,total)==(50000,24975000)
            db=sqlite3.connect(path)
            assert db.execute("select count(*),min(id),max(id),sum(amount),sum(amount!=id%1000) from items").fetchone()==(50000,0,49999,24975000,0)
            db.close()
            rss=int(re.search(r"(\d+)\s+maximum resident set size",p.stderr)[1])/2**20
            if i:
                rows.append([mode,i,insert,read,wall,rss])
        order=order[1:]+order[:1]
        print("verified",i,flush=True)
    fields=["system","round","write_ms","read_sum_ms","wall_ms","peak_MiB"]
    with (root/"raw.csv").open("w",newline="") as f:
        csv.writer(f).writerows([fields,*rows])
    with (root/"summary.csv").open("w",newline="") as f:
        writer=csv.writer(f)
        writer.writerow([fields[0],*fields[2:]])
        for mode in cmds:
            values=[round(statistics.median(row[j] for row in rows if row[0]==mode),3) for j in range(2,6)]
            writer.writerow([mode,*values])
            print(mode,*values)
