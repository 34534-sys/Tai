//! What a program prints goes out in larger pieces when nobody watches a terminal. Whoever
//! reads it must not notice, apart from the time it takes.
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tai-printing-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
/// The program run by the interpreter, as an embedded build and as a native build.
fn modes(dir: &Path, src: &str) -> Vec<Command> {
    let file = dir.join("p.tai");
    fs::write(&file, src).unwrap();
    let tai = env!("CARGO_BIN_EXE_tai");
    let mut run = Command::new(tai);
    run.arg("run").arg(&file);
    let mut all = vec![run];
    for flags in [&[][..], &["--native"]] {
        let exe = dir.join(format!("p{}{}", flags.len(), std::env::consts::EXE_SUFFIX));
        let built = Command::new(tai)
            .arg("build")
            .arg(&file)
            .args(flags)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        all.push(Command::new(exe))
    }
    all
}
#[test]
fn everything_is_there_when_the_program_ends() {
    let dir = folder("end");
    // More than one piece, a line longer than a piece, and an error after all of it.
    let src = "for i in 0..30000 { print(i, \"line\") }\nvar s = \"x\"\nfor i in 0..17 { s = s + s }\nprint(s, 0.5, [1])\nprint(\"last\")\nprint([1][3])";
    let long = "x".repeat(1 << 17);
    let mut wanted: String = (0..30000).map(|i| format!("{i} line\n")).collect();
    wanted += &format!("{long} 0.5 [1]\nlast\n");
    for mut program in modes(&dir, src) {
        let out = program.output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("index out of bounds"));
        assert!(out.stdout == wanted.as_bytes(), "{program:?}");
        // Into a file too.
        let file = dir.join("out.txt");
        program.stdout(fs::File::create(&file).unwrap());
        assert_eq!(
            program.stderr(Stdio::null()).status().unwrap().code(),
            Some(1)
        );
        assert!(fs::read(&file).unwrap() == wanted.as_bytes(), "{program:?}");
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn lines_come_while_the_program_works() {
    let dir = folder("while");
    let src = "for i in 0..500 { print(i) }\nstart = clock_ms()\nwhile clock_ms() - start < 3000.0 {}\nprint(\"end\")";
    for mut program in modes(&dir, src) {
        let start = Instant::now();
        let mut child = program.stdout(Stdio::piped()).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        for i in 0..500 {
            assert_eq!(lines.next().unwrap().unwrap(), i.to_string());
        }
        let first = start.elapsed();
        assert_eq!(lines.next().unwrap().unwrap(), "end");
        assert!(child.wait().unwrap().success());
        let rest = start.elapsed() - first;
        assert!(rest > Duration::from_millis(1500), "{first:?} {rest:?}");
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[cfg(unix)]
fn other_programs_write_in_between() {
    let dir = folder("between");
    let src = "for i in 0..300 {\n print(i)\n if i % 100 == 99 { run_live(\"echo\", [\"echo \" + str(i)]) }\n}";
    let mut wanted = String::new();
    for i in 0..300 {
        wanted += &format!("{i}\n");
        if i % 100 == 99 {
            wanted += &format!("echo {i}\n")
        }
    }
    for mut program in modes(&dir, src) {
        let out = program.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), wanted);
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[cfg(unix)]
fn a_program_ends_when_nobody_reads() {
    use std::io::Read;
    let dir = folder("closed");
    let src = "var i = 0\nwhile true {\n i = i + 1\n print(i)\n}";
    for mut program in modes(&dir, src) {
        let mut child = program
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut some = [0; 1000];
        child.stdout.take().unwrap().read_exact(&mut some).unwrap();
        // It is closed now.
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("Broken pipe"), "{error}");
    }
    fs::remove_dir_all(dir).unwrap();
}
