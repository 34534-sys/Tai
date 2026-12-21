// Golden-output tests: each deterministic example runs through the `tai` binary from the repo
// root and its stdout must match tests/golden/<name>.txt (after \r\n -> \n). Numbers are
// compared with a relative tolerance so last-digit float differences between OSes do not
// fail CI. Regenerate goldens with `TAI_BLESS=1 cargo test --test examples`.
//
// Not covered, and why: api, stats_api, dashboard, history (HTTP servers that never exit);
// window, desktop (need a window); history_store, models (libraries, print nothing);
// metal (output depends on the GPU); math (prints elapsed wall-clock time);
// train_csv, predict, infer_model (write or need a model file at a caller-chosen path).
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy)]
enum Tol {
    /// f64 arithmetic: relative 1e-9.
    F64,
    /// Values derived from f32 tensors or training loops: relative 1e-4, absolute 1e-6.
    F32,
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_')
}

/// Splits a line into word runs and separator runs; separators must match exactly.
fn pieces(line: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut kind = None;
    for (i, c) in line.char_indices() {
        let k = is_word(c);
        if kind != Some(k) {
            if let Some(prev) = kind {
                out.push((prev, &line[start..i]));
            }
            start = i;
            kind = Some(k);
        }
    }
    if let Some(prev) = kind {
        out.push((prev, &line[start..]));
    }
    out
}

fn number(word: &str) -> Option<f64> {
    let body = word.strip_prefix('-').unwrap_or(word);
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    word.parse().ok()
}

fn close(a: f64, b: f64, tol: Tol) -> bool {
    let (rel, abs) = match tol {
        Tol::F64 => (1e-9, 0.0),
        Tol::F32 => (1e-4, 1e-6),
    };
    (a - b).abs() <= abs || (a - b).abs() <= rel * a.abs().max(b.abs())
}

fn line_matches(want: &str, got: &str, tol: Tol) -> bool {
    if want == got {
        return true;
    }
    let (w, g) = (pieces(want), pieces(got));
    w.len() == g.len()
        && w.iter().zip(&g).all(|(&(wk, ws), &(gk, gs))| {
            wk == gk
                && (ws == gs
                    || match (number(ws), number(gs)) {
                        (Some(a), Some(b)) => close(a, b, tol),
                        _ => false,
                    })
        })
}

fn first_difference(want: &str, got: &str, tol: Tol) -> Option<String> {
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    for i in 0..w.len().max(g.len()) {
        let (a, b) = (w.get(i).copied(), g.get(i).copied());
        if !matches!((a, b), (Some(a), Some(b)) if line_matches(a, b, tol)) {
            return Some(format!(
                "first difference at line {}:\n  expected: {}\n  actual:   {}",
                i + 1,
                a.unwrap_or("<end of output>"),
                b.unwrap_or("<end of output>")
            ));
        }
    }
    None
}

fn check(name: &str, args: &[&str], tol: Tol) {
    let root = root();
    let script = Path::new("examples").join(format!("{name}.tai"));
    let output = Command::new(env!("CARGO_BIN_EXE_tai"))
        .current_dir(&root)
        .arg("run")
        .arg(&script)
        .args(args.iter().map(|a| Path::new(a)))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let got = String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n");
    let golden = root
        .join("tests")
        .join("golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("TAI_BLESS").is_some() {
        std::fs::write(&golden, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&golden)
        .unwrap_or_else(|e| panic!("{}: {e} (TAI_BLESS=1 creates it)", golden.display()))
        .replace("\r\n", "\n");
    if let Some(diff) = first_difference(&want, &got, tol) {
        panic!("{name}: output differs from tests/golden/{name}.txt\n{diff}");
    }
}

macro_rules! golden {
    ($($test:ident: $name:literal, [$($arg:literal),*], $tol:ident;)*) => {
        $(#[test] fn $test() { check($name, &[$($arg),*], Tol::$tol); })*
    };
}

golden! {
    autograd: "autograd", [], F32;
    background: "background", [], F64;
    classify: "classify", [], F32;
    collections: "collections", [], F64;
    dataframe: "dataframe", ["examples/sales.csv"], F64;
    fibonacci: "fibonacci", [], F64;
    hello: "hello", [], F64;
    infer: "infer", [], F64;
    join: "join", [], F64;
    network: "network", [], F32;
    parallel: "parallel", [], F64;
    pricing: "pricing", [], F64;
    regression: "regression", [], F64;
    shop: "shop", [], F64;
    short: "short", [], F64;
    sqlite: "sqlite", [], F64;
    stats: "stats", ["examples/samples.csv"], F64;
    stream: "stream", ["examples/sales.csv"], F64;
    students: "students", [], F64;
    tensor: "tensor", [], F32;
    train_device: "train_device", [], F32;
    xor: "xor", [], F32;
}

#[test]
fn tolerance_logic() {
    assert!(line_matches(
        "x 1.0000000001 [1, 2]",
        "x 1.0000000002 [1, 2]",
        Tol::F64
    ));
    assert!(!line_matches("x 1.001", "x 1.002", Tol::F64));
    assert!(!line_matches("a 1", "a 2", Tol::F32));
    assert!(!line_matches("ok", "no", Tol::F32));
}
