// `TAI_FRONT=tai` reads, checks and runs programs with the front end that is written in Tai.
// Everything that a user sees must be what the one in Rust gives.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn tai(front: &str, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    c.args(args).env("TAI_FRONT", front).stdin(Stdio::null());
    c.output().unwrap()
}
fn same(args: &[&str]) -> Output {
    let (rust, ours) = (tai("", args), tai("tai", args));
    let shown = |x: &Output| {
        let text = |x: &[u8]| String::from_utf8_lossy(x).into_owned();
        // The whole status, as it names the signal that stopped a program.
        (x.status.to_string(), text(&x.stdout), text(&x.stderr))
    };
    assert_eq!(shown(&ours), shown(&rust), "{args:?}");
    ours
}
fn programs(folder: &str) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|x| x.unwrap().path())
        .filter(|x| x.extension().is_some_and(|x| x == "tai"))
        .collect();
    all.sort();
    assert!(!all.is_empty(), "{folder}");
    all
}
/// Several at a time, as each one starts two programs.
fn each(all: Vec<PathBuf>, look: impl Fn(&Path) + Sync) {
    let half = all.len().div_ceil(2);
    std::thread::scope(|s| {
        for part in all.chunks(half) {
            s.spawn(|| part.iter().for_each(|x| look(x)));
        }
    })
}
#[test]
fn wrong_programs_have_the_same_messages() {
    each(programs("tests/cases/bad"), |p| {
        same(&["check", p.to_str().unwrap()]);
    })
}
#[test]
fn examples_have_the_same_notes() {
    each(programs("examples"), |p| {
        same(&["check", p.to_str().unwrap()]);
    })
}
/// A type that will go: each place says once what to write with Tensor, and the program runs as before.
#[test]
fn matrix_notes_are_the_same() {
    let file = "tests/cases/ok/matrix_notes.tai";
    let said = same(&["check", file]);
    assert!(said.status.success());
    let said = String::from_utf8(said.stderr).unwrap();
    let lines: Vec<_> = said
        .lines()
        .filter_map(|x| {
            x.split_once(".tai: line ")?
                .1
                .split_once(": Matrix will go in a later version, write ")
        })
        .collect();
    const AT: &str = "tensor_at(x, [row, col]) in place of at(...)";
    const FILL: &str = "tensor_fill([rows, cols], value) in place of fill(...)";
    const ZEROS: &str = "tensor_fill([rows, cols], 0.0) in place of zeros(...)";
    let want = [
        ("3", AT),
        ("5", ZEROS),
        ("6", FILL),
        ("8", "tensor(rows) in place of matrix(...)"),
        ("9", AT),
        ("11", FILL),
        ("11", ZEROS),
        ("13", AT),
    ];
    assert_eq!(lines, want, "{said}");
    assert!(same(&["run", file]).stderr.is_empty());
}
#[test]
fn programs_give_the_same() {
    const LIKE_THIS: [&str; 6] = ["enum", "loop", "own", "default", "named", "thai"];
    let all = programs("tests/cases/ok").into_iter();
    let all = all.filter(|x| {
        let name = x.file_stem().unwrap().to_str().unwrap();
        LIKE_THIS.iter().any(|x| name.contains(x))
    });
    each(all.collect(), |p| {
        same(&["run", p.to_str().unwrap()]);
    })
}
#[test]
fn modules_and_their_mistakes() {
    let dir = std::env::temp_dir().join(format!("tai-front-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tai");
    let main_name = main.to_str().unwrap();
    let write = |name: &str, src: &str| fs::write(dir.join(name), src).unwrap();
    write(
        "shape.tai",
        "fn area(x: Int) = x / 2 * 1.5\nfn far(x) = later(x)\nfn later(x) = x\n",
    );
    write(
        "other.tai",
        "import shape\nfn area(x) = shape.area(x) + 1.0\n",
    );
    let program = "import shape\nimport other\nprint(shape.area(5), other.area(5), fail_or(2))\n\
                   fn fail_or(n) { if n > 2 { fail(\"big\") }\n    return map([n], fn(x) = x + n) }\n";
    write("main.tai", program);
    let out = same(&["run", main_name]);
    assert!(out.status.success(), "{out:?}");
    let out = same(&["check", main_name]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("shape.tai: line 1"));
    // While it runs, in a module.
    write("other.tai", "fn area(x) = [1][x]\n");
    assert!(!same(&["run", main_name]).status.success());
    for wrong in [
        "fn area(x) = missing\n",
        "fn area(x) = (\n",
        "fn area(x: Int) -> String = x\n",
        "print(1)\n",
        "import main\n",
        "import nothing\n",
        "fn area(x) = shape.area(x)\n",
        "import shape\nfn area(x) = shape.area(1, 2)\n",
        "fn area(x, x) = 1\n",
    ] {
        write("other.tai", wrong);
        for command in ["check", "run"] {
            assert!(!same(&[command, main_name]).status.success(), "{wrong}")
        }
    }
    fs::remove_dir_all(dir).unwrap()
}
/// All answers of the language server for these texts.
#[test]
fn editors_see_the_same() {
    let frame = |x: String| format!("Content-Length: {}\r\n\r\n{x}", x.len());
    let quoted = |x: &str| {
        let x = x.replace('\\', "\\\\").replace('"', "\\\"");
        x.replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    };
    let mut input = frame(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#.into());
    for (i, p) in programs("tests/cases/bad").iter().enumerate() {
        let Ok(src) = fs::read_to_string(p) else {
            continue;
        };
        let text = quoted(&src);
        input += &frame(format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"untitled:{i}","version":1,"text":"{text}"}}}}}}"#
        ));
        input += &frame(format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"textDocument/formatting","params":{{"textDocument":{{"uri":"untitled:{i}"}},"options":{{"tabSize":2,"insertSpaces":true}}}}}}"#,
            i + 10
        ));
        for (k, method) in ["hover", "definition", "completion"].iter().enumerate() {
            input += &frame(format!(
                r#"{{"jsonrpc":"2.0","id":{},"method":"textDocument/{method}","params":{{"textDocument":{{"uri":"untitled:{i}"}},"position":{{"line":0,"character":{}}}}}}}"#,
                1000 + 10 * i + k,
                i % 7
            ))
        }
    }
    input += &frame(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#.into());
    input += &frame(r#"{"jsonrpc":"2.0","method":"exit"}"#.into());
    let [rust, ours] = ["", "tai"].map(|front| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.arg("lsp").env("TAI_FRONT", front);
        c.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut c = c.spawn().unwrap();
        let mut to = c.stdin.take().unwrap();
        let input = input.clone();
        let writer = std::thread::spawn(move || to.write_all(input.as_bytes()));
        let out = c.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        String::from_utf8(out.stdout).unwrap()
    });
    assert!(rust.matches("publishDiagnostics").count() > 50);
    assert_eq!(ours, rust)
}
