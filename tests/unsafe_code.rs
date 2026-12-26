// Every place that the compiler cannot check says why it is right.
use std::{fs, path::Path};

/// The code of a line, without its comment.
fn code(line: &str) -> &str {
    line.split("//").next().unwrap_or("")
}
fn opens(line: &str) -> bool {
    let line = code(line);
    // Text that the compiler writes for `--native` is no code of this program.
    let Some((before, after)) = line.split_once("unsafe ") else {
        return line.trim_end().ends_with("unsafe");
    };
    // A declaration promises nothing yet, its body and its callers do.
    let declares = ["fn ", "extern ", "trait "]
        .iter()
        .any(|x| after.starts_with(x));
    !before.contains('"') && !declares
}
/// Looks up from the line to the start of the statements around it.
fn says_why(lines: &[&str], at: usize) -> bool {
    let up = lines[..at].iter().rev().take(14).map(|l| l.trim());
    let above = up.take_while(|l| !l.is_empty() && *l != "}");
    lines[at].contains("SAFETY") || above.into_iter().any(|l| l.contains("SAFETY"))
}
fn look(folder: &Path, missing: &mut Vec<String>, seen: &mut usize) {
    for file in fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            look(&path, missing, seen);
            continue;
        }
        if path.extension().is_none_or(|x| x != "rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        for at in (0..lines.len()).filter(|at| opens(lines[*at])) {
            *seen += 1;
            if !says_why(&lines, at) {
                missing.push(format!(
                    "{}:{}: {}",
                    path.display(),
                    at + 1,
                    lines[at].trim()
                ))
            }
        }
    }
}
#[test]
fn every_unsafe_block_says_why_it_is_right() {
    let (mut missing, mut seen) = (vec![], 0);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    look(&folder, &mut missing, &mut seen);
    assert!(seen > 50, "found only {seen}");
    assert!(
        missing.is_empty(),
        "no SAFETY comment:\n{}",
        missing.join("\n")
    );
}
#[test]
fn a_missing_reason_is_seen() {
    let bad = ["fn f() {", "    let x = 1;", "    unsafe { g(x) }", "}"];
    let good = [
        "fn f() {",
        "    // SAFETY: g takes any number.",
        "    unsafe { g(1) }",
        "}",
    ];
    assert!(opens(bad[2]) && !says_why(&bad, 2));
    assert!(opens(good[2]) && says_why(&good, 2));
    assert!(!opens("unsafe fn f() {") && !opens("// unsafe { }"));
}
