use std::{fs, process::Command};
#[test]
fn format_is_stable_and_preserves_invalid_input() {
    let path = std::env::temp_dir().join(format!("tai-editor-{}.tai", std::process::id()));
    let fmt = |arg: &str| {
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .arg("fmt")
            .arg(&path)
            .arg(arg)
            .output()
            .unwrap()
    };
    for f in fs::read_dir("examples").unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|e| e == "tai") {
            fs::copy(&p, &path).unwrap();
            assert!(fmt("--write").status.success(), "{p:?}");
            assert!(fmt("--check").status.success(), "{p:?}");
        }
    }
    fs::write(&path, "x=\"ไทย😀\" // hello\r\n").unwrap();
    assert!(!fmt("--check").status.success());
    assert!(fmt("--write").status.success());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "x = \"ไทย😀\"  // hello\r\n"
    );
    // The one that is written in Tai.
    fs::write(&path, "x=[1,-2]//a").unwrap();
    let ours = Command::new(env!("CARGO_BIN_EXE_tai"))
        .arg("fmt")
        .arg(&path)
        .env("TAI_FRONT", "tai")
        .output()
        .unwrap();
    assert_eq!(ours.stdout, "x = [1, -2]  //a\n".as_bytes());
    fs::write(&path, "x=(").unwrap();
    assert!(!fmt("--write").status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), "x=(");
    fs::remove_file(path).unwrap();
}

#[test]
fn shortcut_and_actionable_errors() {
    let path = std::env::temp_dir().join(format!("tai-alpha-{}.tai", std::process::id()));
    let call = |src: &str| {
        fs::write(&path, src).unwrap();
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .arg(&path)
            .arg("hello")
            .output()
            .unwrap()
    };
    let out = call("print(args()[0])");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"hello\n");
    for (src, hint) in [
        ("pritn(42)", "did you mean 'print'"),
        ("print(missing)", "Define the name"),
        ("x = 1\nx += 1", "Write var x = "),
        ("print(1 / 0)", "n != 0"),
        ("print(1", "Close the expression"),
        ("if 1 { print(1) }", "comparison"),
    ] {
        let out = call(src);
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(err.contains(hint) && err.contains('^'), "{err}");
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn guided_repairs() {
    let root = std::env::temp_dir().join(format!("tai-repair-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let run = |text: &str| {
        fs::write(root.join("main.tai"), text).unwrap();
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .current_dir(&root)
            .arg("main.tai")
            .output()
            .unwrap()
    };
    for (wrong, correct) in [
        ("x = 1\nx += 1", "var x = 1\nx += 1"),
        (r#"print(f"{bad}")"#, r#"bad = 2; print(f"{bad}")"#),
        (r#"print(f"{name")"#, r#"name = 1; print(f"{name}")"#),
        (r#"print(f"{a+b}")"#, r#"total = 1+2; print(f"{total}")"#),
        ("print(1", "print(1)"),
        ("print([1", "print([1])"),
        ("if true {", "if true {}"),
        (r#"print("a)"#, r#"print("a")"#),
        (r#"print("\q")"#, r#"print("\\q")"#),
        ("x: Int = true", "x: Int = 1"),
        ("x: String = 2", "x: String = str(2)"),
        ("if 1 { print(0) }", "if 1 > 0 { print(0) }"),
        ("print(a)", "a = 0; print(a)"),
        ("pritn(2)", "print(2)"),
        ("print(2/0)", "print(2/1)"),
        (
            "print(9223372036854775807 + 1)",
            "print(9223372036854775806 + 1)",
        ),
        ("print([1][1])", "print([1][0])"),
        ("print(1) print(2)", "print(1)\nprint(2)"),
        ("var 1 = 2", "var n = 2"),
        ("print(9223372036854775808)", "print(9223372036854775807)"),
    ] {
        let o = run(wrong);
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            !o.status.success()
                && err.contains("[T")
                && (err.contains("help:") || err.contains("did you mean")),
            "{wrong}: {err}"
        );
        assert!(run(correct).status.success(), "{correct}");
    }
    let typo = run("score = 3\n\tprint(f\"สวัสดี😀 {socre}\")");
    let err = String::from_utf8_lossy(&typo.stderr);
    assert!(
        err.contains("did you mean 'score'") && err.contains("[T101]"),
        "{err}"
    );
    let text = r#"name = "Tai"; print(f"{{{name}}}", "{name}")"#;
    assert_eq!(run(text).stdout, b"{Tai} {name}\n");
    fs::write(root.join("mid.tai"), "import inner\n").unwrap();
    fs::write(
        root.join("inner.tai"),
        "fn demo(n) {\n\tprint(\"สวัสดี😀\", n / 0)\n}",
    )
    .unwrap();
    let o = run("import mid\ndemo(1)");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("inner.tai: line 2") && err.contains("T202") && err.contains("สวัสดี"),
        "{err}"
    );
    let exe = root.join(format!("moved{}", std::env::consts::EXE_SUFFIX));
    let build = Command::new(env!("CARGO_BIN_EXE_tai"))
        .current_dir(&root)
        .args(["build", "main.tai", "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    fs::remove_file(root.join("inner.tai")).unwrap();
    assert_eq!(Command::new(exe).output().unwrap().stderr, o.stderr);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn checked_reductions() {
    let path = std::env::temp_dir().join(format!("tai-fold-{}.tai", std::process::id()));
    let run = |src: &str| {
        fs::write(&path, src).unwrap();
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .arg(&path)
            .output()
            .unwrap()
    };
    for (src, result) in [
        ("var s=1; for i in -3..4 { s+=i }; print(s)", "1"),
        ("var s=9; for i in 8..2 { s+=i }; print(s)", "9"),
        (
            "a=[2,3,4,99]; var s=0; for i in 2..7 { s+=a[i%3] }; print(s)",
            "15",
        ),
        (
            "a=[1,2]; var s=0; for i in 0..5 { s+=a[i%2] }; print(s)",
            "7",
        ),
    ] {
        let o = run(src);
        assert!(o.status.success(), "{o:?}");
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), result);
    }
    for (src, err) in [
        (
            "var s=9223372036854775807; for i in 0..3 { s+=i }",
            "overflow",
        ),
        ("a=[1]; var s=0; for i in 0..3 { s+=a[i%2] }", "bounds"),
        (
            "a=[1]; var s=0; for i in 0..3 { s+=a[i%0] }",
            "division by zero",
        ),
    ] {
        let o = run(src);
        assert!(
            !o.status.success() && String::from_utf8_lossy(&o.stderr).contains(err),
            "{o:?}"
        );
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn thai_names_work_everywhere() {
    let dir = std::env::temp_dir().join(format!("tai-thai-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let main = dir.join("main.tai");
    let run = |cmd: &str| {
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .arg(cmd)
            .arg(&main)
            .output()
            .unwrap()
    };
    fs::write(
        dir.join("ร้านค้า.tai"),
        "struct สินค้า { ชื่อ: String, ราคา: Int }\nfn เพิ่ม(ก่อน) = ก่อน + 1\n",
    )
    .unwrap();
    fs::write(
        &main,
        "import ร้านค้า\nชื่อ = \"ก้อย\"\nน้ำ = 1\nที่อยู่ = 2\nวันที่ = 3\nปี๒ = เพิ่ม(4)\nของ = สินค้า(ชื่อ, 25)\nprint(f\"{ชื่อ} {ปี๒}\", น้ำ + ที่อยู่ + วันที่, ของ.ชื่อ, ของ.ราคา)\n",
    )
    .unwrap();
    for cmd in ["check", "run"] {
        let out = run(cmd);
        assert!(out.status.success(), "{out:?}");
        if cmd == "run" {
            assert_eq!(String::from_utf8(out.stdout).unwrap(), "ก้อย 5 6 ก้อย 25\n");
        }
    }
    fs::write(&main, "ชื่อ = 1\nprint(ชือ)\n").unwrap();
    let err = String::from_utf8(run("run").stderr).unwrap();
    assert!(err.contains("did you mean 'ชื่อ'"), "{err}");
    // A mark cannot start a name.
    fs::write(&main, "่ก = 1\n").unwrap();
    assert!(!run("check").status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn errors_name_one_line_and_the_opening_bracket() {
    let path = std::env::temp_dir().join(format!("tai-lines-{}.tai", std::process::id()));
    let check = |src: &str| {
        fs::write(&path, src).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tai"))
            .arg("check")
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{src}");
        String::from_utf8(out.stderr).unwrap()
    };
    for (src, want) in [
        (
            "print((1 + 2)\nprint(3)\n",
            "line 2: expected ')', opened at line 1",
        ),
        (
            "x = [1,\n2\nprint(x)\n",
            "line 3: expected ']', opened at line 1",
        ),
        (
            "fn f() {\n  if true {\n    print(1)\n  }\n",
            "expected '}', opened at line 1",
        ),
        ("x = (1 +\n\n", "expected ')', opened at line 1"),
        ("print(\"(\"\nx = 1\n", "expected ')', opened at line 1"),
    ] {
        let err = check(src);
        assert!(
            err.contains(want) && err.contains("help: Close the"),
            "{err}"
        );
    }
    let err = check("if true {\n  if true {\n    x: Int = false\n  }\n}\n");
    assert!(
        err.contains("line 3: expected Int") && err.contains("3 | "),
        "{err}"
    );
    assert!(
        !err.contains("line 1:") && !err.contains("line 2:"),
        "{err}"
    );
    fs::remove_file(path).unwrap();
}
