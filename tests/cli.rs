use std::{
    io::Write,
    process::{Command, Stdio},
};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn fibonacci() {
    let o = tai()
        .args(["run", "examples/fibonacci.tai"])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        o.stdout,
        b"0\n1\n1\n2\n3\n5\n8\n13\n21\n34\n55\n89\n144\n233\n377\n"
    );
}
#[test]
fn demo() {
    let o = tai().args(["run", "examples/hello.tai"]).output().unwrap();
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "สวัสดี Norapol\nผลรวม = 60\n"
    );
}
fn repl(src: &str) -> (String, String) {
    let mut p = tai()
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(src.as_bytes()).unwrap();
    let o = p.wait_with_output().unwrap();
    assert!(o.status.success());
    (
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}
#[test]
fn state_and_scope() {
    let (out, err) = repl(
        "var x = 1\nx += 2 * 4\nif x == 9 { print(x) } else { print(0) }\n[1,2,3][1]\n:quit\n",
    );
    assert!(err.is_empty());
    assert!(out.contains("9\ntai> 2\n"));
}
#[test]
fn errors() {
    for (src, msg) in [
        ("x = 1\nx = 2", "immutable"),
        ("a: Int = true", "expected Int"),
        ("1 / 0", "division by zero"),
        ("9223372036854775807 + 1", "overflow"),
        ("if true {", "expected '}'"),
        ("[][-1]", "bounds"),
        ("fn f(x: Int) -> Bool { return x }\nf(1)", "expected Bool"),
        ("fn f() { return f() }\nf()", "depth"),
        ("if true { y = 4 }\ny", "unknown variable"),
    ] {
        let (out, err) = repl(&format!("{src}\n42\n"));
        assert!(err.contains(msg), "{err}");
        assert!(out.contains("42\n"));
    }
}
// The main thread needs the same stack on every system: with the 1 MiB Windows default
// this crashed instead of printing a result.
#[test]
fn nested_calls_fit_the_stack() {
    let (out, err) = repl(
        "fn g(x: Int) -> Int { if x == 0 { return 0 }; if x > 0 { return [[g(x - 1) + 1]][0][0] }; return 0 }\ng(120)\n",
    );
    assert!(err.is_empty(), "{err}");
    assert!(out.contains("tai> 120\n"), "{out}");
}
#[test]
fn file_error() {
    let path = std::env::temp_dir().join(format!("tai-file-error-{}.tai", std::process::id()));
    std::fs::write(&path, "x = 1\nx += 1").unwrap();
    let o = tai().arg("run").arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("line 2"));
}
fn check(src: &str, expected: &str) {
    let (out, err) = repl(src);
    assert!(err.is_empty(), "{err}");
    assert!(out.contains(&format!("tai> {expected}\n")), "{out}");
}
#[test]
fn floats() {
    check(
        "a: Float32 = f32(16777216)\nb: Float64 = 1.25e-2\nprint(a + f32(1), b * 100, sqrt(9), pow(2, 3), log(1), cos(0), sin(0), exp(0), abs(-2))",
        "16777216 1.25 3 8 0 1 0 1 2",
    );
}
#[test]
fn loops_logic() {
    check(
        "var i = 0\nwhile i < 5 && !false { x = i; i += 1 }\nprint(i, true || false && false, false && 1 / 0 == 0)",
        "5 true false",
    );
}
#[test]
fn matrices() {
    check(
        "a = matrix([[1,2,3],[4,5,6]])\nb = matmul(a, matrix([[2],[3],[4]]))\nprint(at(b,0,0), at(b,1,0), sum(b), sum(zeros(3,4)), sum(fill(2,2,3)))",
        "20 47 67 0 12",
    );
}
#[test]
fn vectors() {
    check(
        "print(dot([2,3],[4,5]), vadd([2,3],[4,5]), sum([2,3]))",
        "23 [6, 8] 5",
    );
}
#[test]
fn random_time() {
    check(
        "seed(7)\na = random()\nseed(7)\nt = clock_ms()\nprint(a == random(), a >= 0 && a < 1, clock_ms() >= t)",
        "true true true",
    );
}
#[test]
fn bad_inputs() {
    for (src, msg) in [
        ("matrix([[1],[1,2]])", "ragged"),
        ("matmul(zeros(1,2),zeros(1,2))", "shape"),
        ("dot([1],[])", "length"),
        ("while 3 {}", "Bool"),
        ("at(zeros(1,1),-1,0)", "bounds"),
        ("zeros(999999999,999999999)", "dimensions"),
        ("1.0 / 0", "division"),
        ("fn f(x: Int) { return x + bad }\nf(1)", "unknown variable"),
    ] {
        let (o, e) = repl(&format!("{src}\n42\n"));
        assert!(e.contains(msg), "{e}");
        assert!(o.contains("42\n"));
    }
}
#[test]
fn bench() {
    let o = tai()
        .args(["bench", "examples/hello.tai"])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8(o.stderr).unwrap().contains("median"));
}
#[test]
fn import_shop() {
    let o = tai().args(["run", "examples/shop.tai"]).output().unwrap();
    assert!(o.status.success());
    assert_eq!(o.stdout, "ชา 90\n2 true\n".as_bytes());
}
#[test]
fn dict_and_struct() {
    check(
        "struct Point { x: Int, y: Int }\np = Point(2,3)\na = {\"p\":p}\nb = put(a,\"x\",4)\nprint(a[\"p\"].y, b.x, has(a,\"x\"))",
        "3 4 false",
    );
    for (s, msg) in [
        ("struct X { x: Int }\nX(true)", "expected Int"),
        ("a = {}\na[\"x\"]", "missing key"),
        ("{\"x\":1,\"x\":2}", "duplicate key"),
        ("struct X { x:Int, x:Int }", "duplicate field"),
    ] {
        assert!(repl(s).1.contains(msg));
    }
}
#[test]
fn fast_loops_and_fallback() {
    check("var s = 7\nfor i in 1..11 { s -= i * 2 }\ns", "-103");
    check("var s = 1\nfor i in 0..4 { s += s + i }\ns", "27");
    let (out, err) = repl("var s = 0\na = [3,4]\nfor i in 0..3 { s += a[i] }\ns\n");
    assert!(out.contains("tai> 7\n") && err.contains("bounds"));
    assert!(
        repl("var s = 9223372036854775807\nfor i in 1..3 { s += i }")
            .1
            .contains("overflow")
    );
}
#[test]
fn recursive_integer() {
    check(
        "fn product(x:Int) -> Int { if x <= 1 { return 1 } return x * product(x-1) }\nproduct(6)",
        "720",
    );
    assert!(
        repl("fn forever(x:Int) -> Int { return forever(x) }\nforever(1)")
            .1
            .contains("depth")
    );
}
#[test]
fn modules() {
    let dir = std::env::temp_dir().join(format!("tai-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let run = |src: &str| {
        std::fs::write(dir.join("main.tai"), src).unwrap();
        tai().arg("run").arg(dir.join("main.tai")).output().unwrap()
    };
    std::fs::write(dir.join("a.tai"), "fn value() { return 9 }").unwrap();
    assert_eq!(run("use a\nimport a\nprint(value())").stdout, b"9\n");
    assert!(!run("import missing").status.success());
    std::fs::write(dir.join("a.tai"), "import main").unwrap();
    assert!(
        String::from_utf8(run("import a").stderr)
            .unwrap()
            .contains("cyclic")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn tai_name_and_legacy_imports() {
    let version = tai().arg("-V").output().unwrap();
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("Tai Core ", env!("CARGO_PKG_VERSION"))
    );
    let dir = std::env::temp_dir().join(format!("tai-migration-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for ext in ["tai", "nora"] {
        std::fs::write(
            dir.join(format!("lib.{ext}")),
            format!("fn identify() {{ return \"{ext}\" }}"),
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("app.{ext}")),
            "import lib\nprint(identify())",
        )
        .unwrap();
    }
    for ext in ["tai", "nora"] {
        let o = tai()
            .arg("run")
            .arg(dir.join(format!("app.{ext}")))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(o.stdout).unwrap().trim(), ext)
    }
    std::fs::remove_file(dir.join("lib.tai")).unwrap();
    let o = tai().arg("run").arg(dir.join("app.tai")).output().unwrap();
    assert_eq!(o.stdout, b"nora\n");
    std::fs::remove_dir_all(dir).unwrap();
}
