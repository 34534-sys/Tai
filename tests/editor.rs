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
        ("x = 1\nx += 1", "var total"),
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
