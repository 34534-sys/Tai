// The promises of docs/SECURITY-CONTRACT-TH.md, one test for each row of its table, next to the
// same thing written in Rust. The Rust side shows what the comparison is about, and that
// it is fair: if Rust ever does otherwise, the table has to change.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-sec-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    fn run(&self, program: &str, args: &[&str], jit: &str) -> Output {
        let mut c = Command::new(program);
        c.args(args).current_dir(&self.0).env_remove("TAI_JIT");
        if !jit.is_empty() {
            c.env("TAI_JIT", jit);
        }
        c.output().unwrap()
    }
    fn tai(&self, args: &[&str]) -> Output {
        self.run(env!("CARGO_BIN_EXE_tai"), args, "")
    }
    /// Builds and runs a Rust program as it would be released.
    fn rust(&self, src: &str) -> Output {
        self.write("r.rs", src);
        let exe = format!("rust-side{}", std::env::consts::EXE_SUFFIX);
        let o = self.run("rustc", &["-O", "--edition=2024", "r.rs", "-o", &exe], "");
        assert!(o.status.success(), "{}", text(&o));
        let exe = self.0.join(exe);
        self.run(exe.to_str().unwrap(), &["7"], "")
    }
    /// The output of a Tai program, the same in every way to run it.
    fn everywhere(&self, src: &str) -> Output {
        self.write("t.tai", src);
        let mut all = vec![];
        for jit in ["", "off", "always"] {
            all.push(self.run(env!("CARGO_BIN_EXE_tai"), &["run", "t.tai", "7"], jit))
        }
        for (i, more) in [&[][..], &["--no-jit"], &["--native", "--release"]]
            .iter()
            .enumerate()
        {
            let exe = format!("made{i}{}", std::env::consts::EXE_SUFFIX);
            let o = self.tai(&[&["build", "t.tai", "-o", &exe], *more].concat());
            assert!(o.status.success(), "{}", text(&o));
            let exe = self.0.join(exe);
            all.push(self.run(exe.to_str().unwrap(), &["7"], ""))
        }
        for o in &all {
            assert_eq!(o.stdout, all[0].stdout);
            assert_eq!(o.status.code(), all[0].status.code());
        }
        all.remove(0)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
#[test]
fn nobody_can_turn_off_the_checks_of_memory() {
    let d = Dir::new("memory");
    // One past the end of what the program may read, and still a number comes back.
    let o = d.rust("fn main() { let v = vec![1u8, 2, 3, 4]; let part = &v[..2]; println!(\"{}\", unsafe { *part.as_ptr().add(3) }) }");
    assert_eq!(text(&o).trim(), "4");
    let o = d.everywhere("items = [1, 2]\nprint(items[1])\nprint(items[parse_int(args()[0])])\n");
    assert!(!o.status.success());
    assert_eq!(o.stdout, b"2\n");
    assert!(text(&o).contains("index"), "{}", text(&o));
    // There is no word for it.
    d.write("u.tai", "unsafe { print(1) }\n");
    assert!(!d.tai(&["check", "u.tai"]).status.success());
}
#[test]
fn numbers_never_go_around_in_a_release() {
    let d = Dir::new("overflow");
    let o = d.rust("fn main() { let n: i64 = std::env::args().nth(1).unwrap().parse().unwrap(); println!(\"{}\", i64::MAX - 7 + n + 1) }");
    assert_eq!(text(&o).trim(), "-9223372036854775808");
    let o = d.everywhere("n = parse_int(args()[0])\nprint(9223372036854775807 - 7 + n)\nprint(9223372036854775807 - 7 + n + 1)\n");
    assert!(!o.status.success());
    assert_eq!(o.stdout, b"9223372036854775807\n");
    assert!(text(&o).contains("integer overflow"), "{}", text(&o));
}
#[test]
fn a_package_runs_nothing_when_it_is_added_or_built() {
    let d = Dir::new("install");
    d.write(
        "rs/Cargo.toml",
        "[package]\nname = \"seen\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n",
    );
    d.write("rs/src/main.rs", "fn main() {}\n");
    d.write(
        "rs/build.rs",
        "fn main() { std::fs::write(\"ran\", \"x\").unwrap() }\n",
    );
    let mut c = Command::new(env!("CARGO"));
    c.args(["build", "--offline"]).current_dir(d.0.join("rs"));
    c.env("CARGO_TARGET_DIR", d.0.join("rs/target"));
    assert!(c.output().unwrap().status.success());
    assert!(d.0.join("rs/ran").exists());
    let write = "overwrite_text(\"ran\", \"x\")\n";
    d.write(
        "pack/tai.toml",
        "[package]\nname = \"pack\"\nversion = \"0.1.0\"\n",
    );
    d.write("pack/src/lib.tai", &format!("fn f() = 1\n{write}"));
    // What other tools would run by themselves.
    for name in ["build.tai", "build.rs", "src/build.tai", "setup.tai"] {
        d.write(&format!("pack/{name}"), write)
    }
    d.write(
        "app/tai.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    );
    d.write("app/src/main.tai", "import pack\nprint(f())\n");
    let app = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(args).current_dir(d.0.join("app")).output().unwrap()
    };
    app(&["add", "../pack"]);
    let o = app(&["build", "-o", "made"]);
    assert!(
        text(&o).contains("modules accept definitions and imports only"),
        "{}",
        text(&o)
    );
    d.write("pack/src/lib.tai", "fn f() = 1\n");
    for args in [
        &["lock"][..],
        &["audit"],
        &["check"],
        &["build", "-o", "made"],
    ] {
        let o = app(args);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
    }
    for place in ["ran", "app/ran", "pack/ran"] {
        assert!(!d.0.join(place).exists(), "{place}")
    }
}
#[test]
fn a_project_says_which_files_a_program_gets() {
    let d = Dir::new("files");
    d.write("secret.txt", "hidden");
    let o =
        d.rust("fn main() { println!(\"{}\", std::fs::read_to_string(\"secret.txt\").unwrap()) }");
    assert_eq!(text(&o).trim(), "hidden");
    d.write(
        "tai.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[permissions]\nread = [\"data\"]\n",
    );
    let o = d.everywhere("print(1)\nprint(read_text(\"secret.txt\"))\n");
    assert!(!o.status.success());
    assert_eq!(o.stdout, b"1\n");
    assert!(
        text(&o).contains("no permission to read this"),
        "{}",
        text(&o)
    );
}
#[test]
fn values_in_a_statement_are_found_before_it_runs() {
    let d = Dir::new("sql");
    // Rust has no opinion about the text of a statement.
    let sql = "x' or '1'='1";
    let o = d.rust(&format!(
        "fn main() {{ let name = \"{sql}\"; println!(\"select * from t where n = '{{name}}'\") }}"
    ));
    assert!(text(&o).contains(sql));
    d.write(
        "tai.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[permissions]\n",
    );
    d.write("src/main.tai", "print(1)\nname = args()[0]\ndb = db_open(\":memory:\")\ndb_query(db, \"select * from t where n = '\" + name + \"'\", [])\n");
    for args in [
        &["check"][..],
        &["run", "--", "x"],
        &["build", "-o", "made"],
    ] {
        let o = d.tai(args);
        assert!(!o.status.success(), "{args:?}");
        assert!(
            text(&o).contains('?') && !text(&o).starts_with('1'),
            "{}",
            text(&o)
        );
    }
}
#[test]
fn a_program_gets_only_so_much_time_and_memory() {
    let d = Dir::new("much");
    d.write("time.tai", "var i = 0\nwhile true { i = (i + 1) % 1000 }\n");
    d.write(
        "memory.tai",
        "var all: Array = []\nwhile true { all = push(all, \"text \" + str(len(all))) }\n",
    );
    let start = std::time::Instant::now();
    let o = d.tai(&["run", "--max-time", "0.5", "time.tai"]);
    assert!(
        text(&o).contains("--max-time") && !o.status.success(),
        "{}",
        text(&o)
    );
    let o = d.tai(&[
        "run",
        "--max-memory",
        "150",
        "--max-time",
        "60",
        "memory.tai",
    ]);
    assert!(
        text(&o).contains("--max-memory") && !o.status.success(),
        "{}",
        text(&o)
    );
    assert!(start.elapsed().as_secs() < 60);
}
