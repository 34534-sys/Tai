// `--sandbox` and `--no-jit`, from the outside. That the wall of the system stands without the
// checks of Tai is tested in src/sandbox.rs.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-box-{}-{name}", std::process::id()));
        fs::create_dir_all(path.join("app/src")).unwrap();
        fs::create_dir_all(path.join("app/data")).unwrap();
        fs::create_dir_all(path.join("app/out")).unwrap();
        let d = Self(path.canonicalize().unwrap());
        d.write("secret.txt", "secret");
        d.write("app/data/a.txt", "a");
        d
    }
    fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap()
    }
    fn app(&self, more: &str, src: &str) {
        let toml = format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n{more}");
        self.write("app/tai.toml", &toml);
        self.write("app/src/main.tai", src);
    }
    fn command(&self, program: &str, args: &[&str]) -> Command {
        let mut c = Command::new(program);
        c.args(args).current_dir(self.0.join("app"));
        c.env("HOME", self.0.join("home")).env_remove("TAI_JIT");
        c
    }
    fn tai(&self, args: &[&str]) -> Output {
        let mut c = self.command(env!("CARGO_BIN_EXE_tai"), args);
        c.output().unwrap()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(o: &Output) -> String {
    let part = |x: &[u8]| String::from_utf8_lossy(x).replace("\r\n", "\n");
    part(&o.stdout) + &part(&o.stderr)
}
#[cfg(not(target_os = "macos"))]
#[test]
fn a_system_without_it_says_so() {
    let d = Dir::new("other");
    d.app("", "print(1)\n");
    for args in [&["run", "--sandbox"][..], &["build", "--sandbox"]] {
        let o = d.tai(args);
        assert!(!o.status.success());
        assert!(text(&o).contains("--sandbox does not work on this system yet"));
        assert!(!text(&o).starts_with('1'));
    }
}
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{
        io::{Read as _, Write as _},
        process::Stdio,
    };

    const LOOP: &str =
        "var total = 0\nfor i in 0..3000000 { total = (total + i * 7) % 1000003 }\nprint(total)\n";

    const RULES: &str =
        "[permissions]\nread = [\"data\", \"out\"]\nwrite = [\"out\"]\napp_data = [\"box\"]\n";
    #[test]
    fn what_is_allowed_works() {
        let d = Dir::new("good");
        let work = r#"
print(read_text("data/a.txt"), read_text("./data/../data/a.txt"), exists("data/none"))
make_dir("out/deep/er")
write_text("out/deep/b.txt", "b")
overwrite_text("out/deep/b.txt", "c")
move_file("out/deep/b.txt", "out/b.txt")
print(join(list_dir("out"), " "), read_text("out/b.txt"))
db = db_open("out/x.db")
db_execute(db, "create table t(a)", [])
db_execute(db, "insert into t values (?)", [5])
print(db_query(db, "select a from t", []))
db_execute(db, "create temp table big as with recursive n(x) as (select 1 union all select x + 1 from n where x < 200000) select x, hex(x) y from n", [])
print(db_query(db, "select y from big order by y desc, x limit 1", []))
db_close(db)
overwrite_text(app_data_dir("box") + "/note.txt", "kept")
fn double(x) = x * 2
print(parallel_map(1, 4, double))
fn show(x) = print(x["ok"], contains(x["error"], "permission"))
show(attempt(read_text("../secret.txt")))
show(attempt(read_text("/etc/hosts")))
show(attempt(write_text("data/new.txt", "x")))
show(attempt(write_text("out/new.tai", "x")))
show(attempt(run("echo", [])))
"#;
        d.app(RULES, &(LOOP.to_owned() + work));
        let clean = || {
            let _ = fs::remove_dir_all(d.0.join("app/out"));
            fs::create_dir(d.0.join("app/out")).unwrap()
        };
        clean();
        let plain = d.tai(&["run"]);
        assert!(plain.status.success(), "{}", text(&plain));
        assert!(text(&plain).ends_with(&"false true\n".repeat(5)));
        for mode in ["", "off", "always"] {
            clean();
            let mut c = d.command(env!("CARGO_BIN_EXE_tai"), &["run", "--sandbox"]);
            if !mode.is_empty() {
                c.env("TAI_JIT", mode);
            }
            assert_eq!(text(&c.output().unwrap()), text(&plain), "{mode}");
        }
        for option in [&["--sandbox"][..], &["--sandbox", "--no-jit"]] {
            let args = [&["build", "-o", "made"], option].concat();
            let o = d.tai(&args);
            assert!(o.status.success(), "{}", text(&o));
            clean();
            let o = d.command("./made", &[]).output().unwrap();
            assert_eq!(text(&o), text(&plain), "{option:?}");
            fs::remove_file(d.0.join("app/made")).unwrap();
        }
    }
    #[test]
    fn nothing_is_allowed_that_nobody_listed() {
        let d = Dir::new("none");
        d.app("", "print(read_text(\"data/a.txt\"))\n");
        assert_eq!(text(&d.tai(&["run"])), "a\n");
        let o = d.tai(&["run", "--sandbox"]);
        assert!(!o.status.success());
        assert!(
            text(&o).contains("data/a.txt: no permission to read this"),
            "{}",
            text(&o)
        );
        // A file without a project.
        d.write(
            "alone.tai",
            "print(6 * 7)\nprint(read_text(\"secret.txt\"))\n",
        );
        let o = d.tai(&["run", "--sandbox", "../alone.tai"]);
        assert!(text(&o).starts_with("42\n"), "{}", text(&o));
        assert!(
            text(&o).contains("no permission to read this"),
            "{}",
            text(&o)
        );
    }
    #[test]
    fn what_cannot_work_is_said_before() {
        let d = Dir::new("before");
        let page = "print(1)\nfn act(event: Dict) -> Dict { return event }\nwindow({\"title\": \"x\"}, act)\n";
        for (rules, src, why) in [
            (
                "[permissions]\nrun = [\"echo\"]\n",
                "print(1)\n",
                "cannot start other programs",
            ),
            (
                "[permissions]\nserve = true\n",
                page,
                "cannot open windows yet",
            ),
        ] {
            d.app(rules, src);
            for args in [&["run", "--sandbox"][..], &["build", "--sandbox"]] {
                let o = d.tai(args);
                assert!(!o.status.success());
                assert!(text(&o).contains(why), "{}", text(&o));
                assert!(o.stdout.is_empty(), "{}", text(&o));
            }
        }
        d.app("", "print(1)\n");
        let o = d.tai(&["build", "--sandbox", "--native"]);
        assert!(
            text(&o).contains("build it without --native"),
            "{}",
            text(&o)
        );
    }
    #[test]
    fn a_server_behind_the_wall() {
        let d = Dir::new("server");
        let src = "fn page(q: Dict) -> Dict { return text_response(200, \"hello\") }\nserve_n(0, 1, page)\n";
        d.app("[permissions]\nserve = true\n", src);
        let mut c = d.command(env!("CARGO_BIN_EXE_tai"), &["run", "--sandbox"]);
        let mut child = c.stderr(Stdio::piped()).spawn().unwrap();
        let mut said = String::new();
        let mut from = std::io::BufReader::new(child.stderr.take().unwrap());
        std::io::BufRead::read_line(&mut from, &mut said).unwrap();
        let port = said.trim().rsplit(':').next().unwrap().parse::<u16>();
        let port = port.unwrap_or_else(|_| panic!("{said}"));
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        assert!(answer.ends_with("hello"), "{answer}");
        assert!(child.wait().unwrap().success());
    }
    /// The memory of a real process that ran a hot loop, as the system sees it.
    #[test]
    fn without_jit_no_memory_is_both_written_and_run() {
        let d = Dir::new("memory");
        d.app("", &(LOOP.to_owned() + "print(input(\"\"))\n"));
        let mut seen = vec![];
        for option in [&[][..], &["--no-jit"]] {
            let args = [&["build", "-o", "made"], option].concat();
            assert!(d.tai(&args).status.success());
            let mut c = d.command("./made", &[]);
            // The file decides, and not who starts it.
            c.env("TAI_JIT", "always");
            c.stdin(Stdio::piped()).stdout(Stdio::piped());
            let mut child = c.spawn().unwrap();
            let mut out = child.stdout.take().unwrap();
            let mut first = [0; 1];
            out.read_exact(&mut first).unwrap();
            let map = Command::new("/usr/bin/vmmap")
                .arg(child.id().to_string())
                .output()
                .unwrap();
            child.stdin.take().unwrap().write_all(b"x\n").unwrap();
            assert!(child.wait().unwrap().success());
            let map = text(&map);
            assert!(map.contains("r-x/"), "{map}");
            seen.push(map.lines().any(|l| l.contains(" rwx/")));
            fs::remove_file(d.0.join("app/made")).unwrap();
        }
        // The first shows that this test can see it at all.
        assert_eq!(seen, [true, false]);
    }
}
