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
