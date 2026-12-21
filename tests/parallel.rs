use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn parallel_runtime() {
    let dir = std::env::temp_dir().join(format!("tai-jobs-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let src = dir.join("work.tai");
    let app = dir.join("work");
    fs::write(
        &src,
        r#"
fn square(i: Int) -> Int { return i * i }
fn ratio(i: Int) -> Int { return 1 / (i % 7) }
fn bad(i: Int) -> Int { return i + 9223372036854775807 }
set_workers(1)
a = parallel_map(-2500, 2500, square)
set_workers(cpu_count())
b = parallel_map(-2500, 2500, square)
print(a == b, b[0], b[4999], len(parallel_map(1, 0, square)))
print(attempt(parallel_map(1, 9000, ratio)).error)
print(attempt(parallel_map(0, 9000, bad)).error)
print(attempt(set_workers(-1)).ok, attempt(set_workers(cpu_count()+1)).ok)
set_workers(0)
task: ReadTask = read_async("examples/samples.csv")
other = task
print(len(csv_decode(await_text(other))), attempt(await_text(task)).ok)
print(attempt(await_text(read_async("missing-test-file.tai"))).ok)
var tasks = []
for i in 0..8 { tasks = push(tasks,read_async("examples/samples.csv")) }
print(attempt(read_async("examples/samples.csv")).ok)
for job in tasks { await_text(job) }
print(attempt(await_text(read_async("examples/samples.csv"))).ok)
"#,
    )
    .unwrap();
    let built = tai()
        .arg("build")
        .arg(&src)
        .arg("--native")
        .arg("--release")
        .arg("-o")
        .arg(&app)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    for o in [
        tai().arg("run").arg(&src).output().unwrap(),
        Command::new(app).output().unwrap(),
    ] {
        assert!(o.status.success(), "{o:?}");
        assert_eq!(
            String::from_utf8(o.stdout).unwrap(),
            "true 6250000 6245001 0\nparallel_map at 7: division by zero\nparallel_map at 1: integer overflow\nfalse false\n6 false\nfalse\nfalse\ntrue\n"
        )
    }
    fs::remove_dir_all(dir).unwrap()
}
#[test]
fn no_shared_mutation() {
    let path = std::env::temp_dir().join(format!("tai-map-{}.tai", std::process::id()));
    for code in [
        "print(i); return i",
        "return global + i",
        "return random()",
        "return write_text(\"unused\",\"bad\")",
        "return square(i)",
    ] {
        fs::write(&path,format!("fn square(i:Int)->Int {{ return i*i }}\nfn bad(i:Int)->Int {{ {code} }}\nparallel_map(0,100,bad)")).unwrap();
        for cmd in ["check", "run"] {
            let o = tai().arg(cmd).arg(&path).output().unwrap();
            assert_eq!(o.status.code(), Some(1));
            assert!(o.stdout.is_empty());
        }
    }
    fs::remove_file(path).unwrap();
}
