// Machine code from the maker in Tai (`TAI_CODE=tai`) against no machine code at all. The
// tests inside `src` do the same with many more programs when that variable is set.
#![cfg(all(target_arch = "aarch64", unix))]
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn programs(folder: &str) -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let files = fs::read_dir(dir.join(folder)).unwrap();
    let files = files.map(|f| f.unwrap().path());
    let mut files: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e == "tai"))
        .collect();
    files.sort();
    files
}
/// Runs every program in both ways, a few at a time.
fn same(files: &[PathBuf]) {
    let top = std::env::temp_dir().join(format!("tai-code-{}-{}", std::process::id(), files.len()));
    fs::create_dir(&top).unwrap();
    std::thread::scope(|s| {
        for worker in 0..4 {
            let top = &top;
            s.spawn(move || {
                for (i, case) in files.iter().enumerate().skip(worker).step_by(4) {
                    let run = |own: bool| {
                        // An empty folder of its own, with the same name for both.
                        let folder = top.join(i.to_string());
                        fs::create_dir(&folder).unwrap();
                        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
                        c.current_dir(case.parent().unwrap().parent().unwrap());
                        c.arg("run").arg(case).arg(&folder);
                        c.env("TAI_JIT", if own { "always" } else { "off" });
                        c.env("TAI_CODE", if own { "tai" } else { "" });
                        let out = c.output().unwrap();
                        fs::remove_dir_all(&folder).unwrap();
                        let text = |x| String::from_utf8(x).unwrap();
                        (out.status.code(), text(out.stdout), text(out.stderr))
                    };
                    assert_eq!(run(true), run(false), "{case:?}")
                }
            });
        }
    });
    fs::remove_dir_all(top).unwrap()
}
#[test]
fn programs_give_the_same() {
    same(&programs("ok"))
}
#[test]
fn whole_programs_give_the_same() {
    same(&programs("whole"))
}
#[test]
fn wrong_programs_have_the_same_messages() {
    same(&programs("bad"))
}
