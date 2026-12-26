use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn static_errors() {
    let path = std::env::temp_dir().join(format!("tai-check-{}.tai", std::process::id()));
    for (src, msg) in [
        ("x: Int = false", "expected Int"),
        ("if false { print(missing) }", "unknown variable"),
        ("var x = 0\nx = true", "expected Int"),
        ("x = 0\nx += 1", "immutable"),
        (
            "fn f(x:Int)->Int { if x <= 0 {return 1} }",
            "without returning",
        ),
        ("fn f(x:Bool)->Int { return x }", "expected Int"),
        ("fn f(x:Int)->Int = false", "expected Int"),
        ("struct P { a: Int }\np=P(2)\np.b", "no field"),
        ("len(3)", "cannot accept"),
        ("for i in 0..true {}", "expected Int"),
        ("x = [1,2]\nx[false]", "expected Int"),
        ("x: UnknownType = 3", "unknown type"),
        ("x: Missing = 3", "expected Missing, got Int"),
        ("return 1", "outside function"),
    ] {
        fs::write(&path, format!("print(999)\n{src}")).unwrap();
        let out = tai().arg("check").arg(&path).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.contains(msg), "{err}");
    }
    fs::remove_file(path).unwrap()
}
#[test]
fn standalone() {
    let dir = std::env::temp_dir().join(format!("tai-native-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("main.tai");
    let output = dir.join("app");
    fs::write(
        dir.join("model.tai"),
        "struct P { name: String, x: Int }\nfn twice(a:Int)->Int {return a*2}",
    )
    .unwrap();
    fs::write(
        &input,
        r#"import model
a = [2, 3, 4]
var s = 0
for j in 0..len(a) { s += twice(a[j]) }
p = P("ไทย", s)
d = {"p":p}
while s < 20 { s += 1 }
print(d.p.name, s, a, false && 1 / 0 == 0)
print(sum(matmul(fill(4,5,2),fill(5,16,3))))
fn rec(n:Int)->Int {if n<=1 {return 1} return n*rec(n-1)}
print(rec(6))
"#,
    )
    .unwrap();
    let run = tai().arg("run").arg(&input).output().unwrap();
    assert!(run.status.success(), "{:?}", run.stderr);
    let build = || {
        tai()
            .arg("build")
            .arg(&input)
            .arg("--native")
            .arg("--release")
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap()
    };
    let res = build();
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    assert!(!build().status.success());
    fs::remove_file(input).unwrap();
    fs::remove_file(dir.join("model.tai")).unwrap();
    let native = Command::new(output)
        .env_clear()
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(native.status.success());
    assert_eq!(run.stdout, native.stdout);
    assert_eq!(
        String::from_utf8(native.stdout).unwrap(),
        "ไทย 20 [2, 3, 4] false\n1920\n720\n"
    );
    fs::remove_dir_all(dir).unwrap()
}
#[test]
fn scalar_diagnostics() {
    let dir = std::env::temp_dir().join(format!("tai-scalar-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("scalar.tai");
    let binary = dir.join("scalar");
    fs::write(
        &input,
        r#"
fn step(n:Int, x:Int)->Int {
    if n == 0 { return 100 / x }
    if n < 0 { return x % 0 }
    return step(n-1,x*2)
}
print(step(parse_int(args()[0]),parse_int(args()[1])))
"#,
    )
    .unwrap();
    let built = tai()
        .arg("build")
        .arg(&input)
        .arg("--native")
        .args(["--release", "-o"])
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    for (n, x, msg) in [
        ("2", "5", "5"),
        ("0", "0", "division by zero"),
        ("-1", "5", "division by zero"),
        ("64", "1", "integer overflow"),
        ("10000", "0", "call depth exceeded"),
        ("9999", "0", "division by zero"),
    ] {
        let out = Command::new(&binary).args([n, x]).output().unwrap();
        if msg == "5" {
            assert!(out.status.success());
            assert_eq!(out.stdout, b"5\n");
        } else {
            assert!(!out.status.success());
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains(msg), "{err}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scalar_native_and_full_runtime_fallback() {
    let dir = std::env::temp_dir().join(format!("tai-runtime-choice-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("main.tai");
    for (case, source) in [
        (
            "scalar",
            r#"
fn fib(n:Int)->Int {if n<=1 {return n} return fib(n-1)+fib(n-2)}
fn greet(who:String)->String {return who}
var total = 0
for i in 0..100 {total += i}
print(greet("สวัสดี"),fib(12),total,3.125,false && 1 / 0 == 0)
print()
"#,
        ),
        (
            "fallback",
            r#"x = [1,2,3]
print(sum(x), "a" + "b", 1.5 + 2.0)"#,
        ),
        ("failure", "print(1 / 0)"),
    ] {
        fs::write(&input, source).unwrap();
        let output = dir.join(case);
        let run = tai().arg("run").arg(&input).output().unwrap();
        let build = tai()
            .arg("build")
            .arg(&input)
            .arg("--native")
            .args(["--release", "-o"])
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let app = Command::new(&output).env_clear().output().unwrap();
        assert_eq!(run.status.success(), case != "failure", "{run:?}");
        assert_eq!(app.status.success(), run.status.success(), "{app:?}");
        assert_eq!(app.stdout, run.stdout);
        if case == "failure" {
            assert!(String::from_utf8_lossy(&app.stderr).contains("division by zero"));
        }
        #[cfg(target_os = "macos")]
        if case == "scalar" {
            let deps = Command::new("otool")
                .arg("-L")
                .arg(&output)
                .output()
                .unwrap();
            assert!(deps.status.success());
            assert!(!String::from_utf8_lossy(&deps.stdout).contains("libobjc"));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
#[cfg(not(target_os = "macos"))]
fn build_error(name: &str, src: &str, extra: &[&str]) -> String {
    let dir = std::env::temp_dir().join(format!("tai-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("main.tai");
    fs::write(&input, src).unwrap();
    let out = tai()
        .arg("build")
        .arg(&input)
        .args(extra)
        .arg("-o")
        .arg(dir.join("out"))
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(!out.status.success());
    String::from_utf8(out.stderr).unwrap()
}
#[cfg(not(target_os = "macos"))]
const WINDOW: &str =
    "fn h(event: Dict) -> Dict { return {\"message\":\"x\"} }\nwindow({\"title\":\"t\"}, h)\n";
#[cfg(not(target_os = "macos"))]
#[test]
fn app_requires_macos() {
    let err = build_error("app", "print(1)\n", &["--app"]);
    assert!(err.contains("--app requires macOS"), "{err}");
    let err = build_error("app-window", WINDOW, &["--app"]);
    assert!(err.contains("--app requires macOS"), "{err}");
}
#[cfg(not(target_os = "macos"))]
#[test]
fn native_sqlite_and_window_require_macos() {
    let want = "native build of SQLite or window programs requires macOS in this version";
    let err = build_error("sqlite", "d = db_open(\":memory:\")\n", &["--native"]);
    assert!(err.contains(want), "{err}");
    let err = build_error("window", WINDOW, &["--native"]);
    assert!(err.contains(want), "{err}");
}

// Embed mode: the output is a copy of this `tai` carrying the program's sources.
struct Temp(std::path::PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("tai-embed-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    // Everything in the directory, so a leftover staging directory shows up.
    fn names(&self) -> Vec<std::ffi::OsString> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
// Built programs get `.exe` on Windows.
fn exe(path: &std::path::Path) -> std::path::PathBuf {
    if cfg!(windows) {
        path.with_extension("exe")
    } else {
        path.to_path_buf()
    }
}
fn embed_build(input: &std::path::Path, output: &std::path::Path) -> std::process::Output {
    build_without_rust(input, output, &[])
}
fn build_without_rust(
    input: &std::path::Path,
    output: &std::path::Path,
    more: &[&str],
) -> std::process::Output {
    // No rustc on this PATH: embed mode must not need it.
    tai()
        .env(
            "PATH",
            if cfg!(windows) {
                r"C:\Windows\System32"
            } else {
                "/usr/bin:/bin"
            },
        )
        .arg("build")
        .arg(input)
        .arg("-o")
        .arg(output)
        .args(more)
        .output()
        .unwrap()
}
#[test]
fn native_builds_work_without_rust() {
    let dir = Temp::new("no-rust");
    let input = dir.0.join("main.tai");
    // An enum is more than the way through Rust can do.
    let source = "enum Side { Left, Right }\n\
        fn fib(n: Int) -> Int { if n < 2 { return n }\n return fib(n - 1) + fib(n - 2) }\n\
        fn name(s: Side) -> String { match s { Left { return \"L\" }\n Right { return \"R\" } } }\n\
        print(fib(20), name(Right))\n";
    fs::write(&input, source).unwrap();
    for (name, more) in [
        ("one", &["--native"][..]),
        ("two", &["--native", "--release"]),
    ] {
        let output = dir.0.join(name);
        let built = build_without_rust(&input, &output, more);
        let said = String::from_utf8_lossy(&built.stderr);
        assert!(built.status.success(), "{said}");
        assert!(said.contains("no rustc here"), "{said}");
        for mode in ["off", "always"] {
            let out = Command::new(exe(&output))
                .env("TAI_JIT", mode)
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), "6765 R\n");
        }
    }
    // A mistake shows while it is built, as always.
    fs::write(&input, "print(1 + missing)\n").unwrap();
    let built = build_without_rust(&input, &dir.0.join("three"), &["--native"]);
    assert!(!built.status.success());
    assert!(String::from_utf8_lossy(&built.stderr).contains("unknown variable 'missing'"));
}
#[test]
fn embed_runs_without_sources() {
    let src = Temp::new("src");
    let elsewhere = Temp::new("elsewhere");
    fs::write(
        src.0.join("util.tai"),
        "fn twice(x: Int) -> Int { return x * 2 }\n",
    )
    .unwrap();
    let input = src.0.join("main.tai");
    fs::write(
        &input,
        "import util\nprint(\"สวัสดี\", twice(21))\nfor a in args() { print(a) }\n",
    )
    .unwrap();
    let output = src.0.join("app");
    let built = embed_build(&input, &output);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(String::from_utf8_lossy(&built.stdout).starts_with("built "));
    let moved = exe(&elsewhere.0.join("app"));
    fs::copy(exe(&output), &moved).unwrap();
    drop(src);
    let out = Command::new(&moved)
        .args(["--version", "build", "-x", "ไทย"])
        .current_dir(&elsewhere.0)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "สวัสดี 42\n--version\nbuild\n-x\nไทย\n"
    );
}
#[test]
fn embed_runtime_error_matches_run() {
    let d = Temp::new("error");
    let input = d.0.join("app.tai");
    fs::write(&input, "print(1)\nprint(1 / 0)\n").unwrap();
    let built = embed_build(&input, &d.0.join("app"));
    assert!(built.status.success(), "{built:?}");
    let run = tai()
        .current_dir(&d.0)
        .args(["run", "app.tai"])
        .output()
        .unwrap();
    let app = Command::new(exe(&d.0.join("app"))).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(app.status.code(), Some(1));
    assert_eq!(app.stdout, run.stdout);
    assert_eq!(
        String::from_utf8_lossy(&app.stderr),
        String::from_utf8_lossy(&run.stderr)
    );
}
#[test]
fn embed_refuses_bad_requests() {
    let d = Temp::new("refuse");
    let input = d.0.join("main.tai");
    fs::write(&input, "print(1)\n").unwrap();
    let taken = exe(&d.0.join("taken"));
    fs::write(&taken, "keep").unwrap();
    let out = embed_build(&input, &d.0.join("taken"));
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("already exists"),
        "{out:?}"
    );
    assert_eq!(fs::read_to_string(&taken).unwrap(), "keep");
    let out = tai().arg("build").arg(&input).arg("-o").output().unwrap();
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("missing output path"),
        "{out:?}"
    );
    let out = tai()
        .arg("build")
        .arg(&input)
        .arg("--fast")
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unknown option --fast"),
        "{out:?}"
    );
    assert_eq!(
        d.names(),
        [input.file_name().unwrap(), taken.file_name().unwrap()]
    );
}
#[test]
fn embed_rejects_static_errors_like_native() {
    let d = Temp::new("static");
    let input = d.0.join("main.tai");
    let output = d.0.join("app");
    for src in ["print(nope)\n", "print(1)\nx: Int = false\n"] {
        fs::write(&input, src).unwrap();
        let embed = embed_build(&input, &output);
        let native = tai()
            .arg("build")
            .arg(&input)
            .arg("--native")
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        let check = tai().arg("check").arg(&input).output().unwrap();
        assert_eq!(embed.status.code(), Some(1), "{embed:?}");
        let text = |o: &std::process::Output| String::from_utf8(o.stderr.clone()).unwrap();
        assert!(text(&embed).contains("main.tai: line "), "{embed:?}");
        assert_eq!(text(&embed), text(&native));
        assert_eq!(text(&embed), text(&check));
        assert_eq!(d.names(), ["main.tai"]);
    }
}
#[test]
fn embed_cleans_staging_after_a_late_failure() {
    let d = Temp::new("late");
    let input = d.0.join("main.tai");
    fs::write(&input, "print(1)\n").unwrap();
    // The name is longer than file systems allow, so staging succeeds and publishing fails.
    let out = embed_build(&input, &d.0.join("a".repeat(300)));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(d.names(), ["main.tai"]);
}
#[cfg(unix)]
#[test]
fn embed_output_respects_umask() {
    use std::os::unix::fs::PermissionsExt;
    let d = Temp::new("umask");
    let input = d.0.join("main.tai");
    fs::write(&input, "print(1)\n").unwrap();
    for (umask, want) in [("077", 0o700), ("022", 0o755), ("002", 0o775)] {
        let output = d.0.join(umask);
        let built = Command::new("/bin/sh")
            .args([
                "-c",
                "umask $1; exec \"$2\" build \"$3\" -o \"$4\"",
                "sh",
                umask,
            ])
            .arg(env!("CARGO_BIN_EXE_tai"))
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let mode = fs::metadata(&output).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, want, "umask {umask}: {mode:o}");
    }
}
#[cfg(target_os = "macos")]
#[test]
fn embed_output_passes_strict_codesign() {
    let d = Temp::new("sign");
    let input = d.0.join("main.tai");
    fs::write(&input, "print(1)\n").unwrap();
    let output = d.0.join("app");
    assert!(embed_build(&input, &output).status.success());
    let v = Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(v.status.success(), "{}", String::from_utf8_lossy(&v.stderr));
}
#[cfg(windows)]
#[test]
fn embed_adds_exe_on_windows() {
    let d = Temp::new("exe");
    let input = d.0.join("main.tai");
    fs::write(&input, "print(1)\n").unwrap();
    assert!(embed_build(&input, &d.0.join("app")).status.success());
    assert!(d.0.join("app.exe").is_file());
    assert!(!d.0.join("app").exists());
}
#[test]
fn embed_project_cache() {
    let d = Temp::new("cache");
    let new = tai()
        .current_dir(&d.0)
        .args(["new", "app"])
        .output()
        .unwrap();
    assert!(new.status.success(), "{new:?}");
    let build = || {
        let o = tai()
            .current_dir(d.0.join("app"))
            .arg("build")
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        String::from_utf8(o.stdout).unwrap()
    };
    let bin = exe(&d.0.join("app/build/debug/app"));
    let run = || String::from_utf8(Command::new(&bin).output().unwrap().stdout).unwrap();
    assert!(build().starts_with("built "));
    assert!(build().starts_with("fresh "));
    assert_eq!(run(), "Hello Tai 42\n");
    fs::write(d.0.join("app/src/main.tai"), "print(7)\n").unwrap();
    assert!(build().starts_with("built "));
    assert_eq!(run(), "7\n");
    assert!(build().starts_with("fresh "));
    // Switching modes is a different build of the same output.
    let native = tai()
        .current_dir(d.0.join("app"))
        .args(["build", "--native"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&native.stdout).starts_with("built "),
        "{native:?}"
    );
    assert!(build().starts_with("built "));
}
