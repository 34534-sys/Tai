"""macOS GUI session only. Exercise real AppKit controls offscreen with temporary data."""
from pathlib import Path
import os, plistlib, shutil, sqlite3, subprocess as sp, sys, tempfile

tai=Path(sys.argv[1]).resolve()
root=Path(__file__).resolve().parents[1]

def call(cmd,ok=True,env=None):
    result=sp.run(cmd,timeout=60,capture_output=True,text=True,env=env)
    assert (result.returncode==0)==ok,(cmd,result.returncode,result.stdout,result.stderr)
    return result.stdout

with tempfile.TemporaryDirectory(prefix="Tai UI ") as tmp:
    work=Path(tmp)
    src=work/"studio.tai"
    shutil.copy(root/"examples/history_store.tai",work)
    example=(root/"examples/desktop.tai").read_text()
    assert example.count("window(config, desktop)")==1
    src.write_text(example.replace("window(config, desktop)",'''
fn verify(event: Dict) -> Dict {
    if event.action == "open" { return {"state":1} }
    if event.action == "เพิ่ม" {
        assert_eq(event.state,1)
        assert_eq(event.text,"ไทย ☕")
        return {"rows":[{"id":7,"title":event.text}],"state":2}
    }
    assert_eq(event.state,2)
    assert_eq(event.selected.id,7)
    return {"message":event.selected.title}
}
if args()[0] == "test" {
    cfg = {"buttons":["เพิ่ม","เลือก"],"columns":["title"]}
    actions = [{"action":"เพิ่ม","text":"ไทย ☕"},{"action":"เลือก","row":0}]
    assert(!attempt(window_test(cfg,[{"action":"เลือก","row":10}],verify)).ok)
    assert(!attempt(window_test({"buttons":[]},[],verify)).ok)
    assert(!attempt(window_test({"columns":["x"],"headers":[]},[],verify)).ok)
    assert(!attempt(app_data_dir("..")).ok)
    for i in 0..3 {
        last = window_test(cfg,actions,verify)
        assert_eq(last.message,"ไทย ☕")
    }
} else {
    if args()[0] == "save" {
        events = [
            {"action":"ลบรายการ"},
            {"action":"คำนวณและบันทึก","text":"ไทย"},
            {"action":"คำนวณและบันทึก","text":"3, 1, 2"},
            {"action":"คำนวณและบันทึก","text":"12, 18, 24"},
            {"action":"ค้นหา","text":"18"}
        ]
        found = window_test(config,events,desktop)
        assert_eq(len(found.rows),1)
        assert_eq(found.rows[0].avg,18.0)
    } else {
        original = window_test(config,[],desktop)
        assert_eq(len(original.rows),2)
        final = window_test(config,[{"action":"ลบรายการ","row":0}],desktop)
        assert_eq(len(final.rows),1)
        assert_eq(final.rows[0].avg,2.0)
    }
}
''').replace("if len(args()) == 1 { return args()[0] }","if len(args()) == 1 { return app_data_dir(\"Test Studio\") + \"/history.sqlite\" }"))
    # Both build modes: embed (default, a copy of this tai) and --native (rustc).
    for build_mode in ([],["--native"]):
        tag="native" if build_mode else "embed"
        bundle=work/tag/"Test & ไทย.app"
        bundle.parent.mkdir()
        call([tai,"build",src,*build_mode,"--release","--app","-o",bundle])
        call([tai,"build",src,*build_mode,"--app","-o",bundle],False)
        call(["codesign","--verify","--strict",bundle])
        plist=plistlib.loads((bundle/"Contents/Info.plist").read_bytes())
        assert plist["CFBundleName"]=="Test & ไทย"
        binary=bundle/"Contents/MacOS"/plist["CFBundleExecutable"]
        modes=[[tai,"run",src],[binary]]
        for i,cmd in enumerate(modes):
            home=work/f"test-{tag}-{i}"
            home.mkdir()
            env={**os.environ,"HOME":str(home)}
            call([*cmd,"test"],env=env)
            call([*cmd,"save"],env=env)
            call([*modes[1-i],"delete"],env=env)
            db=home/"Library/Application Support/Test Studio/history.sqlite"
            conn=sqlite3.connect(db)
            assert conn.execute("SELECT id,numbers,avg FROM tai_history").fetchall()==[(1,"3, 1, 2",2.0)]
            conn.close()
    for invalid in ['window({},"bad")','window({},missing)','fn f(x: Int) -> Int { return x }\nwindow({},f)']:
        src.write_text(invalid)
        for action in ("check","run"):
            call([tai,action,src],False)
    src.write_text('print("CLI")')
    for build_mode in ([],["--native"]):
        tag="native" if build_mode else "embed"
        call([tai,"build",src,*build_mode,"--app","-o",work/f"invalid-{tag}"],False)
        call([tai,"build",src,*build_mode,"--release","-o",work/f"cli-{tag}"])
        assert "AppKit" not in call(["otool","-L",work/f"cli-{tag}"])
        assert call([work/f"cli-{tag}"])=="CLI\n"
    print("AppKit UTF-8, callback state, selection, repeated windows, SQLite and signed bundle verified for run, embed and native builds")
