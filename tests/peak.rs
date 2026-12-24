//! How much memory programs take, measured by the system. Work that is repeated must not
//! take more, and many small values must stay small.
#![cfg(unix)]
use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
};
/// Runs `tai` to the end and gives back its output and its peak memory in bytes.
#[allow(clippy::zombie_processes, reason = "wait4 waits for it")]
fn measure(args: &[&str], jit: Option<&str>, input: Vec<u8>) -> (String, i64) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tai"))
        .args(args)
        .envs(jit.map(|mode| ("TAI_JIT", mode)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    writer.join().unwrap().unwrap();
    let mut status = 0;
    // SAFETY: `usage` is plain data that wait4 fills, for a child nobody else waits for.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        assert_eq!(
            libc::wait4(child.id() as i32, &mut status, 0, &mut usage),
            child.id() as i32
        );
        usage
    };
    assert_eq!(status, 0, "{out}");
    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    (out, usage.ru_maxrss as i64 * unit)
}
fn program(name: &str, jit: Option<&str>, src: &str) -> (String, i64) {
    let path = std::env::temp_dir().join(format!("tai-peak-{name}-{}.tai", std::process::id()));
    fs::write(&path, src).unwrap();
    let result = measure(&["run", path.to_str().unwrap()], jit, vec![]);
    fs::remove_file(path).unwrap();
    result
}
const MB: i64 = 1 << 20;

#[test]
fn small_values_stay_small() {
    // Bytes for each of 100,000 values, with room for how systems round.
    for (name, value, most) in [
        ("int", "i", 40),
        ("bool", "i % 2 == 0", 60),
        ("struct", "P(i, i)", 320),
        ("dict", "{\"id\": i, \"name\": \"a\", \"ok\": true}", 480),
    ] {
        // The same loop with only the last value left, so that machine code for it counts for
        // neither.
        let run = |to: &str, count: &str| {
            let src = format!(
                "struct P {{ x: Int, y: Int }}\nvar xs = []\nfor i in 0..100000 {{ xs = push({to}, {value}) }}\nprint(len(xs))"
            );
            let (out, peak) = program(name, None, &src);
            assert_eq!(out, count);
            peak
        };
        let each = (run("xs", "100000\n") - run("[]", "1\n")) / 100_000;
        assert!(each < most, "{name}: {each} bytes");
    }
}
#[test]
fn repeated_work_takes_no_more() {
    for (name, setup, work) in [
        (
            "array",
            "fn f(k) {\n var xs = []\n for i in 0..500 { xs = push(xs, i) }\n ys = set_at(xs, 0, \"a\")\n return len(ys)\n}",
            "f(k)",
        ),
        (
            "text",
            "fn f(k) {\n var s = \"\"\n for i in 0..200 { s = s + str(i) }\n return len(split(s, \"1\"))\n}",
            "f(k)",
        ),
        (
            "dict",
            "fn f(k) {\n var d = {}\n for i in 0..100 { d = put(d, str(i), [i]) }\n return len(put(d, \"x\", [1]))\n}",
            "f(k)",
        ),
        (
            "error",
            "fn f(k) {\n xs = [k, k]\n return xs[5]\n}",
            "len(attempt(f(k)).error)",
        ),
        (
            "tensor",
            "fn f(k) {\n a = tensor_fill([40, 40], 0.5)\n return sum(a @ a)\n}",
            "len(str(f(k)))",
        ),
    ] {
        // Machine code takes memory once, so both have all of it or none.
        for jit in ["off", "always"] {
            let run = |rounds: usize| {
                let src = format!(
                    "{setup}\nvar t = 0\nfor k in 0..{rounds} {{ t = t + {work} }}\nprint(t)"
                );
                program(&format!("{name}{rounds}"), Some(jit), &src).1
            };
            let (few, many) = (run(1000), run(5000));
            assert!(many - few < MB, "{name}, {jit}: {few} then {many}")
        }
    }
}
#[test]
fn editing_a_file_for_long_takes_no_more() {
    let session = |edits: usize| {
        let mut input = vec![];
        let mut send =
            |body: String| write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let text = "fn f(a: Int) {\\n  return a + 1\\n}\\nprint(f(1))\\n".repeat(20);
        for v in 1..=edits {
            // Every other version does not parse.
            let end = if v % 2 == 0 {
                "x = (".into()
            } else {
                format!("n{v} = {v}")
            };
            let td = format!(
                r#""textDocument":{{"uri":"file:///a.tai","version":{v},"text":"{text}{end}"}}"#
            );
            let (kind, change) = match v {
                1 => ("didOpen", String::new()),
                _ => (
                    "didChange",
                    format!(r#","contentChanges":[{{"text":"{text}{end}"}}]"#),
                ),
            };
            send(format!(
                r#"{{"jsonrpc":"2.0","method":"textDocument/{kind}","params":{{{td}{change}}}}}"#
            ));
        }
        send(r#"{"jsonrpc":"2.0","method":"exit"}"#.into());
        let (out, peak) = measure(&["lsp"], None, input);
        assert_eq!(out.matches("publishDiagnostics").count(), edits);
        peak
    };
    let (few, many) = (session(100), session(1000));
    assert!(many - few < MB, "{few} then {many}");
}
