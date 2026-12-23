// Machine code must be invisible except for speed. src/jit.rs compares numbers bit by bit;
// here whole programs run with it off and forced on.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-jit-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn command(program: impl AsRef<Path>, mode: &str) -> Command {
    let mut c = Command::new(program.as_ref());
    c.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases"))
        .env("TAI_JIT", mode);
    c
}
fn tai(mode: &str) -> Command {
    command(env!("CARGO_BIN_EXE_tai"), mode)
}
fn seen(out: Output) -> (Option<i32>, String, String) {
    let text = |b| String::from_utf8(b).unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}
const WORK: &str = "fn fib(n: Int) -> Int {\n    if n <= 1 { return n }\n    return fib(n - 1) + fib(n - 2)\n}\nvar x = 1.5\nfor i in 0..1000 { x = x * 0.99 + 0.1 }\nprint(fib(20), x)\n";

#[test]
fn every_case_agrees_with_the_interpreter() {
    let dir = Folder::new("cases");
    let mut count = 0;
    for kind in ["ok", "bad"] {
        for entry in
            fs::read_dir(format!("{}/tests/cases/{kind}", env!("CARGO_MANIFEST_DIR"))).unwrap()
        {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if !name.ends_with(".tai") {
                continue;
            }
            count += 1;
            let [off, always] = ["off", "always"].map(|mode| {
                // args()[0] is an empty folder of its own for every run.
                let folder = dir.0.join(format!("{name}-{kind}"));
                fs::create_dir(&folder).unwrap();
                let out = tai(mode)
                    .args(["run", &format!("{kind}/{name}")])
                    .arg(&folder)
                    .output()
                    .unwrap();
                fs::remove_dir_all(folder).unwrap();
                seen(out)
            });
            assert_eq!(off, always, "{kind}/{name}");
        }
    }
    assert!(count > 40, "{count}");
}
#[test]
fn built_programs_agree_too() {
    let dir = Folder::new("build");
    let src = dir.0.join("work.tai");
    fs::write(&src, WORK).unwrap();
    let exe = dir.0.join(format!("work{}", std::env::consts::EXE_SUFFIX));
    let built = tai("off")
        .arg("build")
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let off = seen(command(&exe, "off").output().unwrap());
    assert!(off.0 == Some(0) && off.1.starts_with("6765 "), "{off:?}");
    assert_eq!(off, seen(command(&exe, "always").output().unwrap()));
    assert_eq!(
        off,
        seen(tai("always").arg("run").arg(&src).output().unwrap())
    );
}
#[test]
fn a_mistyped_setting_is_reported() {
    let (code, out, err) = seen(tai("on").arg("--version").output().unwrap());
    assert!(code == Some(1) && out.is_empty(), "{out}");
    assert!(err.contains("TAI_JIT is 'on', use off or always"), "{err}");
}
// Signed for distribution without the right to make code, a Mac program must not be killed.
#[cfg(target_os = "macos")]
#[test]
fn a_hardened_program_falls_back() {
    let dir = Folder::new("signed");
    let exe = dir.0.join("tai");
    fs::copy(env!("CARGO_BIN_EXE_tai"), &exe).unwrap();
    let signed = Command::new("codesign")
        .args(["-f", "-s", "-", "-o", "runtime"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(signed.status.success(), "{signed:?}");
    let src = dir.0.join("work.tai");
    fs::write(&src, WORK).unwrap();
    let out = seen(
        command(&exe, "always")
            .arg("run")
            .arg(&src)
            .output()
            .unwrap(),
    );
    assert!(out.0 == Some(0) && out.1.starts_with("6765 "), "{out:?}");
}
