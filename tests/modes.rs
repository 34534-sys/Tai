// The interpreter, its machine code, embedded builds and native builds must agree on
// every operator and on how a program stops: same output, same exit code, same reason.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const OPERATORS: &[&str] = &[
    "+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&", "||",
];
// Every kind of value with the edges where languages usually differ.
const VALUES: &str = r#"values = [0, 1, -7, 9223372036854775807, -9223372036854775807 - 1,
    0.0, 2.5, -7.5, 9007199254740993.0, 1e308 * 10.0, 1e308 * 10.0 - 1e308 * 10.0,
    f32(0.0), f32(0.1), f32(3), true, false, "", "ab", [], [1, 2], [1.0, 2.0], {}, {"a": 1}]
"#;
// Programs that pass `tai check` and then stop, with the reason every mode must give.
const STOPS: &[(&str, &str)] = &[
    ("xs = [1, 2]\nprint(xs[2])", "index out of bounds"),
    ("xs = [1.5]\nprint(xs[-1])", "index out of bounds"),
    ("print(\"ab\"[2])", "index out of bounds"),
    ("var xs = [1]\nxs = set_at(xs, 1, 5)", "index out of bounds"),
    (
        "xs = [1, 2]\nvar n = 0\nfor i in 0..100000 { n += xs[i] }",
        "index out of bounds",
    ),
    ("d = {\"a\": 1}\nprint(d[\"b\"])", "missing key b"),
    ("d = {\"a\": 1}\nprint(d.b)", "missing field b"),
    ("print(any(5).b)", "expected struct or Dict"),
    ("var x = 1\nx /= 0", "division by zero"),
    ("var x = 1.5\nx /= 0", "division by zero"),
    (
        "var n = 0\nfor i in 0..100000 { n += 10 / (99999 - i) }",
        "division by zero",
    ),
    ("print((-9223372036854775807 - 1) / -1)", "integer overflow"),
    ("print((-9223372036854775807 - 1) % -1)", "integer overflow"),
    (
        "var n = 1\nfor i in 0..100 { n *= 3 }\nprint(n)",
        "integer overflow",
    ),
    ("print(down(50000))", "call depth exceeded"),
    ("var x = 1\nx = any(2.5)", "expected Int, got Float64"),
    ("print(whole(any(\"a\")))", "expected Int, got String"),
    ("print(result(any(true)))", "expected Int, got Bool"),
    (
        "for i in 0..any(2.5) { print(i) }",
        "expected Int, got Float64",
    ),
    ("for x in any(5) { print(x) }", "expected Array, got Int"),
    (
        "var n = 0\nfor x in [1, 2.5] { n += x }",
        "expected Int, got Float64",
    ),
    ("if any(1) { print(1) }", "expected Bool, got Int"),
    ("while any(1) { print(1) }", "expected Bool, got Int"),
    ("print(!any(1))", "expected Bool, got Int"),
    ("print(any(\"a\") + 1)", "expected String, got Int"),
    ("print(1.5 + any(\"a\"))", "expected String, got Float64"),
    ("print(any(\"a\") < \"b\")", "expected number, got String"),
    ("print(len(any(5)))", "len cannot accept Int"),
    ("print([say(1), say(2)][say(5)])", "index out of bounds"),
    ("print(int(1e19))", "integer overflow"),
];
const HELPERS: &str = r#"fn any(x) {
    d = {"x": x}
    return d["x"]
}
fn down(n: Int) -> Int {
    if n == 0 { return 0 }
    return down(n - 1) + 1
}
fn whole(x: Int) -> Int = x
fn result(x) -> Int = x
fn say(x) {
    print(x)
    return x
}
"#;

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tai-modes-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}
// Interpreters also show the place and a help text, which native programs leave out.
fn outcome(out: Output) -> (Option<i32>, String, String) {
    let err = text(&out.stderr);
    let mut reason = err.lines().next().unwrap_or("");
    reason = reason.strip_prefix("error: ").unwrap_or(reason);
    if let Some((_, rest)) = reason.split_once(".tai: line ") {
        reason = rest.split_once(": ").unwrap().1;
    }
    reason = reason.split(" — help: ").next().unwrap();
    reason = reason.split(" [T").next().unwrap();
    let reason = match reason.split_once(": ") {
        Some((place, rest)) if place.starts_with("in ") => rest,
        _ => reason,
    };
    (out.status.code(), text(&out.stdout), reason.into())
}
// Checks and builds one program, then returns a runner for each mode.
fn modes(dir: &Path, source: &str) -> Vec<(&'static str, PathBuf, Option<&'static str>)> {
    let tai = PathBuf::from(env!("CARGO_BIN_EXE_tai"));
    let file = dir.join("program.tai");
    fs::write(&file, source).unwrap();
    let ok = |args: &[&str]| {
        let out = Command::new(&tai)
            .arg(args[0])
            .arg(&file)
            .args(&args[1..])
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
    };
    ok(&["check"]);
    let exe = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let (embed, native) = (exe("embed"), exe("native"));
    ok(&["build", "-o", embed.to_str().unwrap()]);
    ok(&["build", "--native", "-o", native.to_str().unwrap()]);
    vec![
        ("statements", tai.clone(), Some("off")),
        ("machine code", tai, Some("always")),
        ("embed", embed, None),
        ("native", native, None),
    ]
}
fn run(dir: &Path, mode: &(&str, PathBuf, Option<&str>), args: &[String]) -> Output {
    let mut c = Command::new(&mode.1);
    if let Some(jit) = mode.2 {
        c.env("TAI_JIT", jit).arg(dir.join("program.tai"));
    }
    c.args(args).output().unwrap()
}

#[test]
fn every_operator_agrees_on_every_pair_of_values() {
    let dir = Scratch::new("operators");
    let mut source = String::from(VALUES);
    let mut calls = String::new();
    for (i, op) in OPERATORS.iter().enumerate() {
        source += &format!("fn op{i}(a, b) = a {op} b\n");
        calls += &format!("        print(\"{op}\", a, b, attempt(op{i}(a, b)))\n");
    }
    source += &format!("for a in values {{\n    for b in values {{\n{calls}    }}\n}}\n");
    // Known types take other paths through the compiler.
    for (ty, list) in [
        (
            "Int",
            "[0, 1, -7, 9223372036854775807, -9223372036854775807 - 1]",
        ),
        (
            "Float64",
            "[0.0, 2.5, -7.5, 1e308 * 10.0, 1e308 * 10.0 - 1e308 * 10.0]",
        ),
    ] {
        let mut calls = String::new();
        for (i, op) in OPERATORS[..11].iter().enumerate() {
            source += &format!("fn {ty}{i}(a: {ty}, b: {ty}) = a {op} b\n");
            calls += &format!("        print(\"{op}\", a, b, attempt({ty}{i}(a, b)))\n");
        }
        source += &format!(
            "{ty}s: Array<{ty}> = {list}\nfor a in {ty}s {{\n    for b in {ty}s {{\n{calls}    }}\n}}\n"
        );
    }
    let modes = modes(&dir.0, &source);
    let mut wanted = String::new();
    for mode in &modes {
        let out = run(&dir.0, mode, &[]);
        assert!(out.status.success(), "{}: {}", mode.0, text(&out.stderr));
        let got = text(&out.stdout);
        if wanted.is_empty() {
            wanted = got;
            assert_eq!(wanted.lines().count(), 23 * 23 * 13 + 2 * 5 * 5 * 11);
            continue;
        }
        for (a, b) in wanted.lines().zip(got.lines()) {
            assert_eq!(a, b, "{}", mode.0);
        }
        assert_eq!(wanted.len(), got.len(), "{}", mode.0);
    }
}

#[test]
fn programs_stop_for_the_same_reason() {
    let dir = Scratch::new("stops");
    let mut source = String::from(HELPERS);
    let mut calls = String::from("k = parse_int(args()[0])\n");
    for (i, (body, _)) in STOPS.iter().enumerate() {
        source += &format!("fn stop{i}() {{\n{body}\n}}\n");
        calls += &format!("if k == {i} {{ stop{i}() }}\n");
    }
    let modes = modes(&dir.0, &(source + &calls));
    for (i, (body, reason)) in STOPS.iter().enumerate() {
        let wanted = outcome(run(&dir.0, &modes[0], &[i.to_string()]));
        assert_eq!((wanted.0, wanted.2.as_str()), (Some(1), *reason), "{body}");
        for mode in &modes[1..] {
            let got = outcome(run(&dir.0, mode, &[i.to_string()]));
            assert_eq!(got, wanted, "{}: {body}", mode.0);
        }
    }
}
