// Small programs for beginner syntax. Every ok program must print the same text and
// exit 0 through run, build and build --native. Every bad program must fail with the
// exact recorded message, code, line and caret. Every program in fixed/ applies the help
// text of the bad program with the same name and must run. Those in whole/ use what --native
// cannot do yet: it must say so, and all the other ways must agree.
// Record new expectations with `TAI_BLESS=1 cargo test --test cases`, then read them.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn cases(kind: &str) -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut files: Vec<_> = fs::read_dir(dir.join(kind))
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "tai"))
        .collect();
    files.sort();
    assert!(files.len() >= 5, "{kind} has too few cases");
    files
}
fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases"));
    c
}
fn tai() -> Command {
    command(Path::new(env!("CARGO_BIN_EXE_tai")))
}
fn clean(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}
fn expect(case: &Path, got: &str) {
    let path = case.with_extension("txt");
    if std::env::var_os("TAI_BLESS").is_some() {
        fs::write(&path, got).unwrap();
    }
    let want = clean(&fs::read(&path).unwrap_or_else(|e| panic!("{path:?}: {e}")));
    assert_eq!(got, want, "{case:?}");
}
fn passed(case: &Path, out: Output) -> String {
    assert!(
        out.status.success(),
        "{case:?}: {} {}",
        out.status,
        clean(&out.stderr)
    );
    clean(&out.stdout)
}

#[test]
fn correct_programs_agree_in_every_mode() {
    let dir = std::env::temp_dir().join(format!("tai-cases-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let files = cases("ok");
    // Four rustc processes at a time keep small CI machines responsive.
    std::thread::scope(|s| {
        for worker in 0..4 {
            let (files, dir) = (&files, &dir);
            s.spawn(move || {
                for case in files.iter().skip(worker).step_by(4) {
                    let stem = case.file_stem().unwrap().to_str().unwrap();
                    // args()[0] is an empty folder of its own for every run.
                    let folder = |mode: &str| {
                        let path = dir.join(format!("{stem}-{mode}-files"));
                        fs::create_dir(&path).unwrap();
                        path
                    };
                    let mut first = tai();
                    first.arg("run").arg(case).arg(folder("run"));
                    let run = passed(case, first.output().unwrap());
                    expect(case, &run);
                    let checked = tai().arg("check").arg(case).output().unwrap();
                    passed(case, checked);
                    for mode in ["embed", "native"] {
                        let exe =
                            dir.join(format!("{stem}-{mode}{}", std::env::consts::EXE_SUFFIX));
                        let mut build = tai();
                        build.arg("build").arg(case).arg("-o").arg(&exe);
                        if mode == "native" {
                            build.arg("--native");
                        }
                        let built = build.output().unwrap();
                        // The Rust core links SQLite into a native program only on macOS.
                        if mode == "native" && stem == "deleted_rows" && !cfg!(target_os = "macos")
                        {
                            let err = clean(&built.stderr);
                            assert!(!built.status.success(), "{case:?} is built here now");
                            assert!(err.contains("requires macOS"), "{case:?}: {err}");
                            continue;
                        }
                        passed(case, built);
                        let out = passed(case, command(&exe).arg(folder(mode)).output().unwrap());
                        assert_eq!(out, run, "{case:?} {mode}");
                        fs::remove_file(exe).unwrap();
                    }
                }
            });
        }
    });
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn programs_that_native_cannot_build_agree_in_the_others() {
    let dir = std::env::temp_dir().join(format!("tai-whole-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let files = cases("whole");
    std::thread::scope(|s| {
        for worker in 0..4 {
            let (files, dir) = (&files, &dir);
            s.spawn(move || {
                for case in files.iter().skip(worker).step_by(4) {
                    let stem = case.file_stem().unwrap().to_str().unwrap();
                    let folder = |mode: &str| {
                        let path = dir.join(format!("{stem}-{mode}-files"));
                        fs::create_dir(&path).unwrap();
                        path
                    };
                    let mut first = tai();
                    first.arg("run").arg(case).arg(folder("run"));
                    let run = passed(case, first.output().unwrap());
                    expect(case, &run);
                    for mode in ["off", "always"] {
                        let mut again = tai();
                        again.arg("run").arg(case).arg(folder(mode));
                        let out = again.env("TAI_JIT", mode).output();
                        assert_eq!(passed(case, out.unwrap()), run, "{case:?} {mode}");
                    }
                    passed(case, tai().arg("check").arg(case).output().unwrap());
                    let exe = dir.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
                    let build = |more: &[&str]| {
                        let mut build = tai();
                        build.arg("build").arg(case).arg("-o").arg(&exe).args(more);
                        build.output().unwrap()
                    };
                    passed(case, build(&[]));
                    let out = passed(case, command(&exe).arg(folder("built")).output().unwrap());
                    assert_eq!(out, run, "{case:?} built");
                    fs::remove_file(&exe).unwrap();
                    let native = build(&["--native"]);
                    assert!(!native.status.success(), "{case:?} can be in ok/ now");
                    let err = clean(&native.stderr);
                    assert!(err.contains("build it without --native"), "{case:?}: {err}");
                }
            });
        }
    });
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wrong_programs_explain_the_mistake() {
    for case in cases("bad") {
        let name = case.file_name().unwrap().to_str().unwrap();
        let out = tai()
            .arg("run")
            .arg(format!("bad/{name}"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{name}");
        // Drop the path: parse errors print it in full and it differs per machine.
        let err = clean(&out.stderr);
        expect(&case, err.split_once(".tai: ").unwrap().1);
    }
}

#[test]
fn following_the_help_text_repairs_the_program() {
    for case in cases("fixed") {
        let bad = case.parent().unwrap().with_file_name("bad");
        assert!(bad.join(case.file_name().unwrap()).exists(), "{case:?}");
        passed(&case, tai().arg("run").arg(&case).output().unwrap());
    }
}

#[test]
fn errors_speak_thai_and_programs_do_not_change() {
    let dir = std::env::temp_dir().join(format!("tai-thai-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (file, exe) = (dir.join("a.tai"), dir.join("a.exe"));
    fs::write(&file, "print(attempt(1 / 0).error)\nprint([1][5])\n").unwrap();
    let mut build = tai();
    build.arg("build").arg(&file).arg("-o").arg(&exe);
    passed(&file, build.output().unwrap());
    for (set, value, thai) in [
        ("TAI_LANG", "th", true),
        ("TAI_LANG", "en", false),
        ("LANG", "th_TH.UTF-8", true),
        ("LANG", "en_US.UTF-8", false),
    ] {
        let mut run = tai();
        run.arg("run").arg(&file);
        for mut c in [run, command(&exe)] {
            for n in ["TAI_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
                c.env_remove(n);
            }
            let out = c.env(set, value).output().unwrap();
            assert_eq!(clean(&out.stdout), "division by zero\n");
            let err = clean(&out.stderr);
            assert_eq!(err.starts_with("ข้อผิดพลาด: "), thai, "{err}");
            assert_eq!(err.contains("บรรทัด 2: ไม่มีข้อมูลที่ตำแหน่งนี้"), thai, "{err}");
            assert_eq!(err.contains("line 2: index out of bounds"), !thai, "{err}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
