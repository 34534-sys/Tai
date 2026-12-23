// tai compare from the outside. Nothing here depends on how fast this machine is.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-compare-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, body: &str) -> &Self {
        fs::write(self.0.join(name), body).unwrap();
        self
    }
    fn compare(&self, args: &[&str]) -> (bool, String, String) {
        let out: Output = Command::new(env!("CARGO_BIN_EXE_tai"))
            .current_dir(&self.0)
            .arg("compare")
            .args(args)
            .output()
            .unwrap();
        let text = |b| String::from_utf8(b).unwrap().replace("\r\n", "\n");
        (out.status.success(), text(out.stdout), text(out.stderr))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn line<'a>(table: &'a str, name: &str) -> &'a str {
    table
        .lines()
        .find(|l| l.starts_with(name))
        .unwrap_or_else(|| panic!("no {name} in\n{table}"))
}
// "240.1 MB" in the row of `name`.
fn megabytes(table: &str, name: &str) -> f64 {
    let words: Vec<_> = line(table, name).split_whitespace().collect();
    let unit = words.iter().position(|w| *w == "MB").unwrap();
    words[unit - 1].parse().unwrap()
}

#[test]
fn memory_is_measured_in_the_right_unit() {
    let dir = Folder::new("memory");
    dir.write("empty.tai", "print(1)").write(
        "full.tai",
        "a = tensor_fill([50000000], 1.0)\nprint(tensor_at(a, [7]))",
    );
    let (ok, out, err) = dir.compare(&["empty.tai", "full.tai", "--runs", "1"]);
    assert!(ok, "{err}");
    let (empty, full) = (megabytes(&out, "empty.tai"), megabytes(&out, "full.tai"));
    // 200 MB of numbers. A wrong unit is off by a thousand.
    assert!(full - empty > 150. && full < 1000. && empty > 0.5, "{out}");
    assert!(out.contains("quality was not compared") && out.contains("fewer than 3 runs"));
}
#[test]
fn a_low_or_missing_score_is_out() {
    let dir = Folder::new("score");
    dir.write(
        "ดี มาก.tai",
        "print(\"score:\", 0.5)\nprint(\"score:\", 0.95)",
    )
    .write("low.tai", "print(\"score:\", 0.2)")
    .write("none.tai", "print(1)")
    .write("odd.tai", "print(\"score:\", \"ดี\")");
    let files = ["ดี มาก.tai", "low.tai", "none.tai", "odd.tai"];
    let (ok, out, err) =
        dir.compare(&[&files[..], &["--min-score", "0.9", "--runs", "3"]].concat());
    assert!(ok, "{err}");
    assert!(line(&out, "ดี มาก.tai").ends_with("0.95   best"), "{out}");
    assert!(
        line(&out, "low.tai").ends_with("score 0.2 is below 0.9"),
        "{out}"
    );
    assert!(line(&out, "none.tai").ends_with("no score"), "{out}");
    assert!(
        line(&out, "odd.tai").ends_with("not a score: score: ดี"),
        "{out}"
    );
    let (ok, _, err) = dir.compare(&["low.tai", "none.tai"]);
    assert!(
        !ok && err.contains("none.tai prints no score but others do"),
        "{err}"
    );
    let (ok, out, err) = dir.compare(&["low.tai", "none.tai", "--min-score", "0.9", "--runs", "1"]);
    assert!(!ok && err.contains("no program passed") && out.contains("below 0.9"));
}
#[test]
fn a_failure_does_not_stop_the_others() {
    let dir = Folder::new("failure");
    dir.write("ok.tai", "print(args()[0])")
        .write("first.tai", "print(1 / 0)")
        // write_text refuses to replace a file, so the second run fails.
        .write("later.tai", "write_text(\"once.txt\", \"x\")");
    let (ok, out, err) = dir.compare(&[
        "first.tai",
        "later.tai",
        "ok.tai",
        "--runs",
        "2",
        "--",
        "data.csv",
    ]);
    assert!(ok, "{err}");
    assert!(line(&out, "ok.tai").ends_with("best"), "{out}");
    for name in ["first.tai", "later.tai"] {
        assert!(
            line(&out, name).ends_with("failed with exit code 1"),
            "{out}"
        );
    }
    assert!(
        err.contains("division by zero") && err.contains("once.txt"),
        "{err}"
    );
    assert_eq!(
        err.matches("first.tai\n").count(),
        1,
        "stopped after one run\n{err}"
    );
}
#[test]
fn mistakes_are_found_before_anything_runs() {
    let dir = Folder::new("before");
    dir.write("ok.tai", "write_text(\"ran.txt\", \"x\")")
        .write("bad.tai", "x = (");
    for (args, message) in [
        (&["ok.tai", "bad.tai"][..], "bad.tai"),
        (&["ok.tai", "missing.tai"], "missing.tai"),
        (&["ok.tai", "./ok.tai"], "listed twice"),
        (&["ok.tai"], "at least 2 files"),
        (&["ok.tai", "ok.tai", "--runs", "0"], "--runs needs"),
    ] {
        let (ok, out, err) = dir.compare(args);
        assert!(
            !ok && out.is_empty() && err.contains(message),
            "{args:?}\n{err}"
        );
    }
    assert!(!dir.0.join("ran.txt").exists());
}
#[test]
fn large_output_does_not_block() {
    let dir = Folder::new("output");
    // 4 MB to stdout, then an error message of 4 MB.
    let grow = "var s = \"0123456789abcdef\"\nfor i in 0..18 { s = s + s }\nprint(s)\n";
    dir.write("quiet.tai", "print(1)")
        .write("loud.tai", &format!("{grow}fail(s)"));
    let (ok, out, err) = dir.compare(&["quiet.tai", "loud.tai", "--runs", "1"]);
    assert!(ok, "{out}");
    assert!(
        line(&out, "loud.tai").ends_with("failed with exit code 1"),
        "{out}"
    );
    assert!(err.len() < 70_000, "{}", err.len());
}
#[test]
fn programs_started_by_a_pipeline_are_mentioned() {
    let dir = Folder::new("external");
    dir.write("own.tai", "fn run(x) = x\nprint(run(1))")
        .write("plain.tai", "print(1)")
        .write(
            "child.tai",
            "print(attempt(run(\"tai-no-such-program\", [])).ok)",
        );
    let note = "run or run_live";
    let (ok, out, err) = dir.compare(&["own.tai", "plain.tai", "--runs", "1"]);
    assert!(ok && !out.contains(note), "{out}{err}");
    let (ok, out, err) = dir.compare(&["child.tai", "plain.tai", "--runs", "1"]);
    assert!(ok && out.contains(note), "{out}{err}");
}
#[test]
fn the_example_works() {
    let out = Command::new(env!("CARGO_BIN_EXE_tai"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "compare",
            "examples/compare/small.tai",
            "examples/compare/large.tai",
        ])
        .args([
            "--runs",
            "1",
            "--min-score",
            "0.8",
            "--",
            "examples/points.csv",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!text.contains("below"), "{text}");
}
