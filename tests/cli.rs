use std::{
    fs,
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
        "สวัสดี Tai\nผลรวม = 60\n"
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
fn lost_fractions_get_a_note() {
    let (out, err) = repl("5 / 2\n7 / 3\n6 / 2\n5 / 2.0\n");
    assert!(out.contains("tai> 2\ntai> 2\ntai> 3\ntai> 2.5\n"), "{out}");
    assert_eq!(err.matches("note: ").count(), 1, "{err}");
    assert!(err.contains("write 5 / 2.0"), "{err}");
    let file = std::env::temp_dir().join(format!("tai-fraction-{}.tai", std::process::id()));
    let src = "a = 7\nb = 9\nprint(a / b * 100.0)\nprint(fixed(a / b, 2), fixed(a / b, 0), a / b)\n\
               print(6 / 3 * 1.5, f64(a / 2) * 0.5)\nfn half(n: Int) = 0.5 + n / 2\n";
    fs::write(&file, src).unwrap();
    let checked = tai().arg("check").arg(&file).output().unwrap();
    let said = String::from_utf8(checked.stderr).unwrap();
    let lines: Vec<_> = said
        .lines()
        .filter_map(|s| s.split_once(".tai: "))
        .collect();
    let note = |line: usize, write: &str| {
        format!("line {line}: Int / Int drops the fraction, to keep it write {write}")
    };
    let want = [
        note(3, "a / f64(b)"),
        note(4, "a / f64(b)"),
        note(6, "n / 2.0"),
    ];
    assert_eq!(lines.iter().map(|x| x.1).collect::<Vec<_>>(), want);
    assert!(checked.status.success());
    // Whatever reads the output of a program sees only that.
    let run = tai().arg("run").arg(&file).output().unwrap();
    assert!(run.status.success() && run.stderr.is_empty());
    fs::remove_file(file).unwrap()
}
/// A value from outside that becomes part of an SQL statement gets a note, also after a detour.
#[test]
fn statements_for_databases_get_a_note() {
    let file = std::env::temp_dir().join(format!("tai-sql-{}.tai", std::process::id()));
    let src = r#"fn find(db, sql) = db_query(db, sql, [])
fn build(name) { return "select * from t where a = '" + name + "'" }
fn again(db, text) = find(db, text)
fn who(db, req: Dict) {
    q = "select * from t where n = '" + req["name"] + "'"
    db_query(db, q, [])
    db_query(db, build(req["name"]), [])
    find(db, "select '" + req["name"] + "'")
    again(db, "select '" + req["name"] + "'")
    var s = "select 1"
    if len(req) > 2 { s += " where x = " + str(req["x"]) }
    db_frame(db, s, [])
    db_execute(db, replace("delete from X", "X", req["name"]), [])
    db_query(db, "select * from t where id in (" + join(req["ids"], ",") + ")", [])
    # Nobody can change these.
    find(db, "select 1")
    db_query(db, "select * from t where n = ?", [req["name"]])
    for t in ["a", "b"] { db_execute(db, "drop table " + t, []) }
    n = 5
    db_query(db, "select " + str(n) + " limit " + str(len(req)), [])
    marks = join(["?", "?"], ",")
    db_query(db, "select * from t where id in (" + marks + ")", [1, 2])
}
"#;
    fs::write(&file, src).unwrap();
    let checked = tai().arg("check").arg(&file).output().unwrap();
    fs::remove_file(file).unwrap();
    let said = String::from_utf8(checked.stderr).unwrap();
    let lines = said.lines().filter_map(|s| {
        let (line, note) = s.split_once(": line ")?.1.split_once(": ")?;
        assert!(note.contains("write ? in the statement"), "{note}");
        line.parse().ok()
    });
    assert_eq!(
        lines.collect::<Vec<usize>>(),
        [6, 7, 8, 9, 12, 13, 14],
        "{said}"
    );
    assert!(checked.status.success());
}
#[test]
fn a_program_that_needs_too_much_is_stopped() {
    let file = std::env::temp_dir().join(format!("tai-bounds-{}.tai", std::process::id()));
    let run = |args: &[&str], src: &str| {
        fs::write(&file, src).unwrap();
        let start = std::time::Instant::now();
        let o = tai()
            .arg("run")
            .args(args)
            .arg(&file)
            .arg("x")
            .output()
            .unwrap();
        let text = |x: &[u8]| String::from_utf8_lossy(x).replace("\r\n", "\n");
        (
            o.status.code(),
            text(&o.stdout),
            text(&o.stderr),
            start.elapsed(),
        )
    };
    let long = "print(\"start\")\nfor i in 0..100 { print(i) }\nvar n = 0\nwhile true { n += 1 }\n";
    let (code, out, err, time) = run(&["--max-time", "0.3"], long);
    assert_eq!(
        (code, &*err),
        (Some(1), "error: stopped after 0.3 s, see --max-time\n")
    );
    assert!(
        out.starts_with("start\n") && out.ends_with("\n99\n"),
        "{out}"
    );
    assert!(time.as_secs() < 60);
    let waits = "x = attempt(run(\"none\", []))\nprint(input())\n";
    let (code, ..) = run(&["--max-time", "5"], waits);
    assert_eq!(code, Some(1), "there is nothing to read");
    let large = "var a = []\nvar n = 0\nwhile true { a = push(a, str(n) + \"abcdefghijklmnop\")\n n += 1 }\n";
    let (code, _, err, _) = run(&["--max-time", "120", "--max-memory", "150"], large);
    assert_eq!(
        (code, &*err),
        (
            Some(1),
            "error: needs more than 150 MB of memory, see --max-memory\n"
        )
    );
    // Enough of both, and the program gets its own arguments only.
    let args = "print(args())\n";
    let (code, out, err, _) = run(&["--max-memory", "4000", "--max-time", "60"], args);
    assert_eq!((code, &*out, &*err), (Some(0), "[x]\n", ""));
    for bad in ["0", "-1", "nan", "inf", "x"] {
        let (code, out, err, _) = run(&["--max-time", bad], args);
        assert!(
            code == Some(1) && out.is_empty() && err.contains("needs a number of seconds"),
            "{err}"
        );
    }
    fs::remove_file(file).unwrap();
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
fn blocks_and_lists_go_on_over_lines() {
    let (out, err) = repl(
        "fn twice(x) {\n  return x * 2\n}\nxs = [\n1,\n2]\nprint(twice(len(xs)))\nvar n = 3\nprint(f\"{n + 1}\")\n",
    );
    assert!(err.is_empty(), "{err}");
    assert!(
        out.contains("tai> ...> ...> tai> ...> ...> tai> 4\n"),
        "{out}"
    );
}
#[test]
fn unknown_commands_are_named() {
    let out = Command::new(env!("CARGO_BIN_EXE_tai"))
        .arg("instal")
        .output()
        .unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(err.contains("unknown command 'instal'"), "{err}");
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
        // An empty line ends what is still open.
        let (out, err) = repl(&format!("{src}\n\n42\n"));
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
fn run_checks_the_whole_program_first() {
    let dir = std::env::temp_dir().join(format!("tai-first-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let program = r#"print("starts")
write_text("made.txt", "x")
fn double(x: Int) -> Int = x * 2
if 1 > 2 { print(double("a")) }
"#;
    std::fs::write(dir.join("main.tai"), program).unwrap();
    for command in ["run", "bench", "check"] {
        let out = tai()
            .args([command, "main.tai"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert!(out.stdout.is_empty(), "{command} ran a line");
        assert!(
            error.starts_with("error: main.tai: line 4: expected Int, got String"),
            "{command}: {error}"
        );
        assert!(!dir.join("made.txt").exists(), "{command} wrote a file");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn arguments_of_a_program() {
    let file = std::env::temp_dir().join(format!("tai-args-{}.tai", std::process::id()));
    std::fs::write(&file, "print(args())").unwrap();
    let file = file.to_str().unwrap();
    for (given, seen) in [
        (vec!["run", file, "--", "a", "-b"], "[a, -b]\n"),
        (vec!["run", file, "a", "--", "b"], "[a, --, b]\n"),
        (vec!["run", file, "--", "--", "b"], "[--, b]\n"),
        (vec!["run", file, "--"], "[]\n"),
        (vec![file, "--", "b"], "[--, b]\n"),
    ] {
        let o = tai().args(&given).output().unwrap();
        assert_eq!(String::from_utf8(o.stdout).unwrap(), seen, "{given:?}");
    }
    std::fs::remove_file(file).unwrap()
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
fn a_mistake_two_modules_away_names_the_line_of_the_main_file() {
    let dir = std::env::temp_dir().join(format!("tai-far-mistake-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write("inner.tai", "fn deep(x) {\n    y = 1\n    return [1][x]\n}");
    write(
        "outer.tai",
        "import inner\n\n\n\n\nfn mid(x) {\n    return deep(x)\n}",
    );
    write("main.tai", "import outer\nprint(1)\n\nprint(mid(9))");
    for mode in ["off", "always"] {
        let main = dir.join("main.tai");
        let out = tai().arg("run").arg(main).env("TAI_JIT", mode).output();
        let text = String::from_utf8(out.unwrap().stderr).unwrap();
        assert!(
            text.contains("main.tai: line 4: inner.tai: line 3: index out of bounds"),
            "{mode}: {text}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_file_saved_by_notepad_with_a_mark_in_front_runs() {
    let dir = std::env::temp_dir().join(format!("tai-mark-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    write("part.tai", "\u{feff}fn สองเท่า(x) = x * 2\r\n");
    write(
        "main.tai",
        "\u{feff}import part\r\nprint(สองเท่า(21), dot([], []))\r\n",
    );
    write("wrong.tai", "\u{feff}print(nothing)\r\n");
    let run = |args: &[&str], mode: &str| {
        let mut tai = tai();
        let out = tai.args(args).current_dir(&dir).env("TAI_JIT", mode);
        let out = out.output().unwrap();
        let text = |x| String::from_utf8(x).unwrap();
        (out.status.success(), text(out.stdout), text(out.stderr))
    };
    for mode in ["off", "always"] {
        let done = run(&["main.tai"], mode);
        assert_eq!(done, (true, "42 0\n".into(), "".into()), "{mode}");
    }
    assert!(run(&["check", "main.tai"], "off").0);
    let (good, _, text) = run(&["wrong.tai"], "off");
    assert!(!good && text.contains("  1 | print(nothing)"), "{text:?}");
    assert!(!run(&["fmt", "main.tai", "--check"], "off").0);
    let done = run(&["fmt", "main.tai", "--write"], "off");
    assert!(done.0, "{}", done.2);
    let text = fs::read_to_string(dir.join("main.tai")).unwrap();
    assert!(text.starts_with("import part\r\n"), "{text:?}");
    assert!(run(&["fmt", "main.tai", "--check"], "off").0);
    fs::remove_dir_all(dir).unwrap();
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

#[test]
fn else_if_and_compound_assignment() {
    let (out, err) = repl(
        "fn grade(n: Int) -> String { if n >= 80 { return \"A\" } else if n >= 70 { return \"B\" } else { return \"C\" } }\n\
         print(grade(90), grade(75), grade(1))\nvar x = 7\nx *= 2 + 1\nprint(x)\nx /= -2\nprint(x)\n\
         x++\nif false { } elif true { }\n",
    );
    assert!(out.contains("A B C\n") && out.contains("21\n") && out.contains("-10\n"));
    assert!(
        err.contains("write x += 1") && err.contains("Write else if"),
        "{err}"
    );
    let chain = |n: usize| {
        let links = (0..n)
            .map(|i| format!(" else if x == {i} {{ print({i}) }}"))
            .collect::<String>();
        repl(&format!("x = 49\nif x < 0 {{ }}{links}\n"))
    };
    assert!(chain(50).0.contains("49\n"));
    let (_, err) = chain(100);
    assert!(err.contains("syntax nesting exceeds 64 levels"), "{err}");
}

#[test]
fn break_and_continue() {
    let csv = std::env::temp_dir().join(format!("tai-flow-{}.csv", std::process::id()));
    std::fs::write(&csv, "a\nb\nc\n").unwrap();
    let path = csv.to_str().unwrap().replace('\\', "/");
    let (out, err) = repl(&format!(
        "for i in 0..9 {{ if i == 1 {{ continue }} else if i == 4 {{ break }}; print(\"r\", i) }}\n\
         for x in [5, 6, 7] {{ if x == 6 {{ continue }}; print(\"a\", x) }}\n\
         var n = 0\nwhile true {{ n += 1; if n < 3 {{ continue }}; break }}\nprint(\"w\", n)\n\
         for row in csv_rows(\"{path}\") {{ if row[0] == \"b\" {{ break }}; print(\"c\", row[0]) }}\n\
         for i in 0..2 {{ for j in 0..5 {{ if j == 1 {{ break }}; print(\"n\", i, j) }} }}\n\
         fn first(xs: Array) -> Int {{ for x in xs {{ if x < 0 {{ continue }}; return x }}; return 0 }}\n\
         print(\"f\", first([-1, 8, 9]))\n"
    ));
    std::fs::remove_file(csv).unwrap();
    assert!(err.is_empty(), "{err}");
    let lines = out.replace("tai> ", "");
    assert!(
        lines.contains("r 0\nr 2\nr 3\na 5\na 7\nw 3\nc a\nn 0 0\nn 1 0\nf 8\n"),
        "{out}"
    );
    let (out, err) = repl("break\nif true { continue }\nbreak = 1\nprint(continue)\nprint(42)\n");
    for msg in [
        "break outside a loop",
        "continue outside a loop",
        "'break' is a reserved word",
        "'continue' is a reserved word",
    ] {
        assert!(err.contains(msg), "{err}");
    }
    assert!(out.contains("42\n"));
}

#[test]
fn numbers_and_text() {
    for (src, want) in [
        ("int(-2.7)", "-2"),
        ("int(f32(2.5))", "2"),
        ("round(2.5)", "3"),
        ("round(-2.5)", "-3"),
        ("round(0.49999999999999994)", "0"),
        ("round(7)", "7"),
        ("int(-9223372036854775808.0) + 1", "-9223372036854775807"),
        ("fixed(3, 2)", "3.00"),
        ("fixed(9223372036854775807, 1)", "9223372036854775807.0"),
        ("fixed(0.125, 2)", "0.13"),
        ("fixed(1.005, 2)", "1.00"),
        ("fixed(9.5, 0)", "10"),
        ("fixed(-99.95 - 0.00000001, 1)", "-100.0"),
        ("fixed(-0.001, 2)", "0.00"),
        ("replace(\"a-b-c\", \"-\", \"\")", "abc"),
        ("starts_with(\"frame_1\", \"frame\")", "true"),
        ("ends_with(\"a.jpg\", \".png\")", "false"),
        ("slice(\"สวัสดี\", 0, 3)", "สวั"),
        ("slice([1, 2, 3], 1, 3)", "[2, 3]"),
        ("slice([1, 2], 1, 1) == []", "true"),
        ("len(slice(\"\", 0, 0))", "0"),
    ] {
        let (out, err) = repl(&format!("{src}\n"));
        assert!(err.is_empty(), "{src}: {err}");
        assert!(out.contains(&format!("tai> {want}\n")), "{src}: {out}");
    }
    for (src, msg) in [
        ("int(\"12\")", "int expects a number, got String"),
        ("round(exp(1000))", "expected a finite number"),
        ("int(9223372036854775808.0)", "integer overflow"),
        ("fixed(1.5, 16)", "0 to 15 digits"),
        ("fixed(1.5, -1)", "0 to 15 digits"),
        ("replace(\"a\", \"\", \"b\")", "empty String"),
        ("slice([1], 0, 2)", "slice out of bounds"),
        ("slice([1], 1, 0)", "slice out of bounds"),
        ("slice(\"a\", -1, 1)", "slice out of bounds"),
        ("slice(3, 0, 1)", "slice expects String or Array, got Int"),
        ("round(1, 2)", "round expects 1 arguments"),
    ] {
        let (_, err) = repl(&format!("{src}\n"));
        assert!(err.contains(msg), "{src}: {err}");
    }
    let (out, err) = repl(
        "a = [1, 2, 3]\nvar b = slice(a, 0, 2)\nb = push(b, 9)\nprint(a, b)\nfn round(x) = 42\nround(1.5)\n",
    );
    assert!(err.is_empty(), "{err}");
    assert!(out.contains("[1, 2, 3] [1, 2, 9]\n") && out.contains("tai> 42\n"));
}
