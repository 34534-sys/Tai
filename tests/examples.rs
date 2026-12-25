// Golden-output tests: each deterministic example runs through `tai run` and its embedded executable from the repo
// root and its stdout must match tests/golden/<name>.txt (after \r\n -> \n). Numbers are
// compared with a relative tolerance so last-digit float differences between OSes do not
// fail CI. Regenerate goldens with `TAI_BLESS=1 cargo test --test examples`.
//
// Trailing newline: a missing or extra final newline is a failure (checked explicitly).
// Each example runs with a 60 s timeout.
//
// Not covered, and why: api, stats_api, dashboard, history (HTTP servers that never exit);
// window, desktop (need a window); history_store, models (libraries, print nothing);
// metal (output depends on the GPU); math is covered with its wall-clock "elapsed ms" line ignored;
// train_csv, predict, infer_model (write or need a model file at a caller-chosen path).
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
enum Tol {
    /// f64 arithmetic: relative 1e-9.
    F64,
    /// Values derived from f32 tensors or training loops: relative 1e-4, absolute 1e-9.
    F32,
    /// Outputs close to 0 after hundreds of steps of training, where the rounding of each
    /// step adds up and processors with and without fused multiply-add round differently:
    /// relative 1e-4, absolute 1e-5.
    Trained,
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
    // Pure integers are compared exactly; only float-looking tokens get a tolerance.
    if !word.contains(['.', 'e', 'E']) {
        return None;
    }
    let body = word.strip_prefix('-').unwrap_or(word);
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    word.parse().ok()
}

fn close(a: f64, b: f64, tol: Tol) -> bool {
    let (rel, abs) = match tol {
        Tol::F64 => (1e-9, 0.0),
        Tol::F32 => (1e-4, 1e-9),
        Tol::Trained => (1e-4, 1e-5),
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

fn run(command: &mut Command) -> String {
    let mut child = command
        .current_dir(root())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            buf
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{command:?} did not finish within {TIMEOUT:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let text = |h: std::thread::JoinHandle<Vec<u8>>| {
        String::from_utf8(h.join().unwrap())
            .unwrap()
            .replace("\r\n", "\n")
    };
    let (stdout, stderr) = (text(out), text(err));
    assert!(status.success(), "{command:?} failed: {stderr}");
    stdout
}

/// Drops lines starting with any ignored prefix, keeping the final-newline state.
fn drop_ignored(text: &str, ignore: &[&str]) -> String {
    let mut out: Vec<&str> = text
        .lines()
        .filter(|l| !ignore.iter().any(|p| l.starts_with(p)))
        .collect();
    if text.ends_with('\n') {
        out.push("");
    }
    out.join("\n")
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn check(name: &str, args: &[&str], tol: Tol, ignore: &[&str]) {
    let script = Path::new("examples").join(format!("{name}.tai"));
    let cli = env!("CARGO_BIN_EXE_tai");
    let interpreted = run(Command::new(cli).arg("run").arg(&script).args(args));
    let got = drop_ignored(&interpreted, ignore);
    let dir = std::env::temp_dir().join(format!("tai golden {} {name}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let scratch = Scratch(dir);
    let exe = scratch
        .0
        .join(format!("app{}", std::env::consts::EXE_SUFFIX));
    run(Command::new(cli)
        .arg("build")
        .arg(&script)
        .arg("-o")
        .arg(&exe));
    let embedded = drop_ignored(&run(Command::new(&exe).args(args)), ignore);
    let golden = root().join("tests/golden").join(format!("{name}.txt"));
    let bless = std::env::var("TAI_BLESS").as_deref() == Ok("1");
    let want = if bless {
        got.clone()
    } else {
        std::fs::read_to_string(&golden)
            .unwrap_or_else(|e| panic!("{}: {e} (TAI_BLESS=1 creates it)", golden.display()))
            .replace("\r\n", "\n")
    };
    for (mode, actual) in [("run", &got), ("embedded", &embedded)] {
        if let Some(diff) = first_difference(&want, actual, tol) {
            panic!("{name} ({mode}): output differs from tests/golden/{name}.txt\n{diff}");
        }
        assert_eq!(
            want.ends_with('\n'),
            actual.ends_with('\n'),
            "{name} ({mode}): final newline differs"
        );
    }
    if bless {
        std::fs::write(golden, got).unwrap();
    }
}

macro_rules! golden {
    ($($test:ident: $name:literal, [$($arg:literal),*], $tol:ident $(, ignore [$($skip:literal),*])?;)*) => {
        $(#[test] fn $test() { check($name, &[$($arg),*], Tol::$tol, &[$($($skip),*)?]); })*
    };
}

golden! {
    autograd: "autograd", [], F32;
    background: "background", [], F64;
    basics: "basics", [], F64;
    branches: "branches", [], F64;
    classify: "classify", [], F32;
    collections: "collections", [], F64;
    dataframe: "dataframe", ["examples/sales.csv"], F64;
    fast_arrays: "fast_arrays", [], F64;
    fast_calls: "fast_calls", [], F64;
    fibonacci: "fibonacci", [], F64;
    hello: "hello", [], F64;
    infer: "infer", [], F64;
    join: "join", [], F64;
    machine_code: "machine_code", [], F64;
    math: "math", [], F64, ignore ["elapsed ms"];
    network: "network", [], F32;
    parallel: "parallel", [], F64;
    pricing: "pricing", [], F64;
    regression: "regression", [], F64;
    shop: "shop", [], F64;
    short: "short", [], F64;
    sqlite: "sqlite", [], F64;
    stats: "stats", ["examples/samples.csv"], F64;
    stream: "stream", ["examples/sales.csv"], F64;
    table_lesson: "table_lesson", ["examples/orders.csv"], F64;
    students: "students", [], F64;
    tensor: "tensor", [], F32;
    train_device: "train_device", [], F32;
    xor: "xor", [], Trained;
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
    assert!(!line_matches("n 100000", "n 100001", Tol::F32));
    assert!(!line_matches("n 10000000000", "n 10000000001", Tol::F64));
    assert!(!line_matches("v 1e-6", "v 2e-6", Tol::F32));
}
