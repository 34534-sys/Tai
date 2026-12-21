use std::{fs, process::Command};

#[test]
fn per_call_inference() {
    let dir = std::env::temp_dir().join(format!("tai-inference-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("main.tai");
    let exe = dir.join("app");
    let tai = || Command::new(env!("CARGO_BIN_EXE_tai"));
    fs::write(
        dir.join("lib.tai"),
        r#"
fn add(a,b) = a+b
fn identity(x) = x
fn scale(x, k:Int) = x*k
fn score(i) {
    local = i%5
    return local * local
}
fn fact(n) {
    if n <= 1 { return 1 }
    return n * fact(n-1)
}
"#,
    )
    .unwrap();
    fs::write(
        &file,
        r#"
import lib
fn pair(x) = add(x,x)
fn greet(x) -> String = "hi " + x
fn bigger(x,y) = x > y
fn negate(x) = !x
print(add(1,2), add("a","b"), add(1,2.5))
print(scale(2,3), scale(1.5,3))
print(fact(6), pair(7), pair("a"))
print(parallel_map(0,6,score))
print(identity([3,4])[0], greet("Tai"), bigger(2,1), negate(false))
print(attempt(fact(25)).error)
"#,
    )
    .unwrap();
    let run = tai().arg("run").arg(&file).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "3 ab 3.5\n6 4.5\n720 14 aa\n[0, 1, 4, 9, 16, 0]\n3 hi Tai true true\ninteger overflow\n"
    );
    let build = tai()
        .arg("build")
        .arg(&file)
        .arg("--native")
        .args(["--release", "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let native = Command::new(&exe).output().unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, run.stdout);
    for (code, err) in [
        ("import lib\nx: Bool = add(1,2)", "expected Bool"),
        ("import lib\nx: Int = add(\"a\",\"b\")", "expected Int"),
        ("import lib\nscale(2,false)", "expected Int"),
        ("import lib\nadd(1,false)", "in add"),
        ("fn f(x,x) = x", "duplicate parameter"),
        ("fn f(x) -> Int = x\nf(false)", "expected Int"),
    ] {
        fs::write(&file, code).unwrap();
        let out = tai().arg("check").arg(&file).output().unwrap();
        assert!(!out.status.success(), "{code}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(err),
            "{code}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
