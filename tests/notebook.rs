// `tai repl --json`, which notebooks use: pieces of a program one after another.
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};
struct Notebook {
    child: Child,
    to: Option<ChildStdin>,
    lines: Receiver<String>,
}
fn quoted(s: &str) -> String {
    let s = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", s.replace('\n', "\\n"))
}
impl Notebook {
    fn new(mode: &str) -> Self {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        match mode {
            "" => c.env_remove("TAI_JIT"),
            mode => c.env("TAI_JIT", mode),
        };
        c.args(["repl", "--json"]).env("TAI_LANG", "en");
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let from: ChildStdout = child.stdout.take().unwrap();
        let (add, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(from).lines() {
                if add.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        let to = child.stdin.take();
        Self { child, to, lines }
    }
    fn send(&mut self, name: &str, text: &str) {
        let to = self.to.as_mut().unwrap();
        writeln!(to, "{{\"{name}\": {}}}", quoted(text)).unwrap()
    }
    fn line(&self) -> String {
        let line = self.lines.recv_timeout(Duration::from_secs(60));
        line.expect("an answer in time")
    }
    fn rest(&self) -> String {
        let mut all = String::new();
        loop {
            let line = self.line();
            if line == "{\"done\":true}" {
                return all;
            }
            all += &line;
            all.push('\n')
        }
    }
    fn run(&mut self, src: &str) -> String {
        self.send("run", src);
        self.rest()
    }
}
impl Drop for Notebook {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
const MODES: [&str; 3] = ["", "off", "always"];

#[test]
fn pieces_go_on_after_each_other() {
    for mode in MODES {
        let mut n = Notebook::new(mode);
        assert_eq!(n.run("x = 20\nfn twice(n: Int) -> Int = n * 2"), "");
        assert_eq!(n.run("twice(x) + 2"), "{\"value\":\"42\"}\n");
        assert_eq!(
            n.run("print(\"a\\\"b\")\nprint(\"ไทย\", 1)"),
            "{\"print\":\"a\\\"b\\u000a\"}\n{\"print\":\"ไทย 1\\u000a\"}\n"
        );
        let e = n.run("y = 1\nprint(z)");
        assert!(
            e.contains("\"error\":\"error: line 2: unknown variable 'z'"),
            "{e}"
        );
        // Before and after the mistake.
        assert_eq!(n.run("[x, y]"), "{\"value\":\"[20, 1]\"}\n");
        let e = n.run("x = = 2");
        assert!(e.starts_with("{\"error\""), "{e}");
        assert_eq!(n.run("x"), "{\"value\":\"20\"}\n");
        let chart = n.run("chart(\"line\", [1, 2], [3, 4])");
        assert!(chart.contains("\"svg\":\"<svg"), "{chart}");
        let bad = n.run("json_decode(\"[\")");
        assert!(bad.contains("error"), "{bad}");
    }
}
#[test]
fn a_piece_can_run_again() {
    for mode in MODES {
        let mut n = Notebook::new(mode);
        let first = "struct P { a: Int }\nenum E { A, B(n: Int) }\nx = 1\nvar all = [x]\nfn f(n: Int) -> Int = n + 1\nfn g(n: Int) -> Int = f(n) * 10\nvar t = 0\nfor i in 0..300 { t += g(i) }\nt";
        let wanted = "{\"value\":\"451500\"}\n";
        assert_eq!(n.run(first), wanted);
        assert_eq!(n.run(first), wanted);
        // The functions that call it use the new one, also those that are machine code.
        assert_eq!(n.run("fn f(n: Int) -> Int = n + 2"), "");
        assert_eq!(
            n.run("t = 0\nfor i in 0..300 { t += g(i) }\nt"),
            "{\"value\":\"454500\"}\n"
        );
        // A variable with `var` keeps it, and one without gets another value or type.
        assert_eq!(
            n.run("t = 5\nt += 1\nx = \"new\"\nprint(t, x)"),
            "{\"print\":\"6 new\\u000a\"}\n"
        );
        assert_eq!(n.run("all = push(all, 2)\nall"), "{\"value\":\"[1, 2]\"}\n");
        // It fails before there is a new one.
        assert!(n.run("x = [1][5]").contains("index out of bounds"));
        assert_eq!(n.run("x"), "{\"value\":\"new\"}\n");
        assert!(n.run("x = x + 1").contains("error"));
        let e = n.run("struct P { a: String }");
        assert!(
            e.contains("'P' is there already and looks different"),
            "{e}"
        );
        let e = n.run("enum E { A, C }");
        assert!(
            e.contains("'E' is there already and looks different"),
            "{e}"
        );
        assert_eq!(n.run("P(3).a"), "{\"value\":\"3\"}\n");
    }
}
#[test]
fn endless_programs_stop_and_variables_stay() {
    for mode in MODES {
        let mut n = Notebook::new(mode);
        n.run("kept = 7\nvar count = 0\nfn fib(n: Int) -> Int {\n    if n < 2 { return n }\n    return fib(n - 1) + fib(n - 2)\n}");
        for src in [
            "while true { count += 1 }",
            "while true { }",
            "for i in 0..9223372036854775807 { count += i % 2 }",
            "for i in 0..10 { while true { } }",
            "fib(90)",
            "fn go() { while true { x = attempt(fib(40)) } }\ngo()",
            "a = map([1], fn(x) = fib(80))",
            "var s = \"\"\nwhile true { s = str(count) }",
            "for x in [1, 2] { for i in 0..9000000000000000 { count += 1 } }",
        ] {
            n.send("run", &format!("print(\"on\")\n{src}"));
            assert_eq!(n.line(), "{\"print\":\"on\\u000a\"}");
            std::thread::sleep(Duration::from_millis(150));
            n.send("stop", "");
            let e = n.rest();
            assert!(
                e.contains("\"error\":\"error: line") && e.contains("stopped"),
                "{mode} {src}: {e}"
            );
            assert_eq!(
                n.run("print(kept, count >= 0)"),
                "{\"print\":\"7 true\\u000a\"}\n"
            );
        }
        // With nothing to stop, the next piece is not harmed.
        n.send("stop", "");
        assert_eq!(n.run("fib(10)"), "{\"value\":\"55\"}\n");
    }
}
#[test]
fn questions_get_answers() {
    let mut n = Notebook::new("");
    n.send("run", "name = input(\"Name? \")\nprint(\"Hello\", name)");
    assert_eq!(n.line(), "{\"ask\":\"Name? \"}");
    n.send("answer", "ส้ม");
    assert_eq!(n.rest(), "{\"print\":\"Hello ส้ม\\u000a\"}\n");
    n.send("run", "input()");
    assert_eq!(n.line(), "{\"ask\":\"\"}");
    n.send("stop", "");
    assert!(n.rest().contains("stopped"));
    assert_eq!(n.run("name"), "{\"value\":\"ส้ม\"}\n");
    // It ends with the program that started it, also in the middle of a piece.
    n.send("run", "print(1)\nwhile true { }");
    n.line();
    n.to = None;
    assert!(n.child.wait().unwrap().success());
}
