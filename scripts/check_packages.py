"""Copy the example to a new path, export it, then run without the source directories."""
from pathlib import Path
import shutil, subprocess as sp, sys, tempfile

tai=Path(sys.argv[1]).resolve()
fixture=Path(__file__).resolve().parents[1]/"examples/packages"
def run(path,*args,ok=True):
    p=sp.run([tai,*args],cwd=path,capture_output=True,text=True,timeout=60)
    assert (p.returncode==0)==ok,(args,p.stdout,p.stderr)
    return p.stdout if ok else p.stderr

with tempfile.TemporaryDirectory() as name:
    tmp=Path(name)
    workspace=tmp/"ต้นฉบับ ทดสอบ"
    shutil.copytree(fixture,workspace)
    project=workspace/"report"
    expected="ค่าเฉลี่ยจาก 3 ค่า = 18\n"
    assert run(project,"run")==expected
    tree=run(project,"tree")
    assert "samples 0.1.0 (*)" in tree
    lock=(project/"tai.lock").read_bytes()
    run(project,"lock","--check")
    dest=tmp/"ย้ายได้"
    run(project,"vendor",dest)
    run(project,"vendor",dest,ok=False)
    assert (project/"tai.lock").read_bytes()==lock
    shutil.rmtree(workspace)
    relocated=tmp/"offline project"
    dest.rename(relocated)
    assert run(relocated,"tree")==tree
    run(relocated,"lock","--check")
    assert "1 passed" in run(relocated,"test")
    assert run(relocated,"run")==expected
    for flags in ([], ["--native"]):
        assert "built " in run(relocated,"build",*flags,"--release")
        assert "fresh " in run(relocated,"build",*flags,"--release")
        assert sp.check_output([relocated/"build/release/report"],cwd=tmp,text=True)==expected
    for name in ("samples","labels","statslib"):
        run(relocated/"vendor"/name,"lock","--check")
    copied_lock=(relocated/"tai.lock").read_bytes()
    (relocated/"vendor/samples/src/lib.tai").write_text("fn readings() = [0]\n")
    for args in (["lock","--check"],["run"],["build","--release"],["build","--native","--release"],["vendor"]):
        assert "samples" in run(relocated,*args,ok=False)
    assert (relocated/"tai.lock").read_bytes()==copied_lock
    print("Offline project verified: transitive imports, relocation, tests, embedded and native cache and changed source")
