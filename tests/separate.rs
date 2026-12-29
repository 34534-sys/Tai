// Packages with `separate = true`, which run in a process of their own.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-sep-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    fn package(&self, name: &str, more: &str, src: &str) {
        let toml = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{more}");
        self.write(&format!("{name}/tai.toml"), &toml);
        self.write(&format!("{name}/src/lib.tai"), src);
    }
    fn app(&self, more: &str, src: &str) {
        self.package("app", more, "");
        fs::remove_file(self.0.join("app/src/lib.tai")).unwrap();
        self.write("app/src/main.tai", src);
        let o = self.tai(&["lock"]);
        assert!(o.status.success(), "{}", text(&o));
    }
    fn command(&self, program: &str, args: &[&str]) -> Command {
        let mut c = Command::new(program);
        c.args(args).current_dir(self.0.join("app"));
        c.env_remove("TAI_JIT").env("TAI_TEST_SECRET", "hidden");
        c
    }
    fn tai(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_tai"), args)
            .output()
            .unwrap()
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
const ONE: &str = "[dependencies]\nshout = { path = \"../shout\", separate = true }\n";

/// Every program asks for the processes of its separate packages, and most have none.
#[test]
fn without_such_packages_all_systems_run_and_build() {
    let d = Dir::new("none");
    d.package("shout", "", "fn shout(s) = upper(s)\n");
    let more = "[dependencies]\nshout = { path = \"../shout\" }\n";
    d.app(more, "import shout\nprint(shout(\"a\"))\n");
    d.write(
        "app/tests/a.tai",
        "import shout\nassert_eq(shout(\"b\"), \"B\")\n",
    );
    let o = d.tai(&["run"]);
    assert!(o.status.success() && text(&o) == "A\n", "{}", text(&o));
    let o = d.tai(&["test"]);
    assert!(o.status.success(), "{}", text(&o));
    let name = format!("made{}", std::env::consts::EXE_SUFFIX);
    let o = d.tai(&["build", "-o", &name]);
    assert!(o.status.success(), "{}", text(&o));
    let o = Command::new(d.0.join("app").join(name)).output().unwrap();
    assert!(o.status.success() && text(&o) == "A\n", "{}", text(&o));
}
#[cfg(not(target_os = "macos"))]
#[test]
fn a_system_without_it_says_so() {
    let d = Dir::new("other");
    d.package("shout", "", "fn shout(s) = upper(s)\n");
    d.app(ONE, "import shout\nprint(shout(\"a\"))\n");
    let o = d.tai(&["run"]);
    assert!(!o.status.success());
    assert!(text(&o).contains("separate packages do not work on this system yet"));
}
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    /// The output of `tai run` in each mode and of built programs, which must be the same.
    fn everywhere(d: &Dir) -> String {
        let mut all = vec![];
        for mode in ["", "off", "always"] {
            let mut c = d.command(env!("CARGO_BIN_EXE_tai"), &["run"]);
            if !mode.is_empty() {
                c.env("TAI_JIT", mode);
            }
            all.push((format!("run {mode}"), text(&c.output().unwrap())))
        }
        for option in [&[][..], &["--no-jit"]] {
            let o = d.tai(&[&["build", "-o", "made"], option].concat());
            assert!(o.status.success(), "{}", text(&o));
            let o = d.command("./made", &[]).output().unwrap();
            all.push((format!("build {option:?}"), text(&o)));
            fs::remove_file(d.0.join("app/made")).unwrap()
        }
        for (how, x) in &all {
            assert_eq!(*x, all[0].1, "{how}")
        }
        all.remove(0).1
    }
    const LIB: &str = r#"import tools
enum Size { Small, Big(n: Int) }
fn shout(s: String, end: String = "!") -> String {
    print("shouting")
    return upper(s) + end
}
fn total(rows: Array<Int>) {
    var all = 0
    for x in rows { all += x }
    return all
}
fn mixed(x) = {"was": x, "half": 0.5, "none": na()}
fn third(x) = tools.triple(x)
fn triple(x) = "mine"
fn broken(x: Int) -> Int {
    y = x - x
    return x / y
}
fn odd() = Big(3)
fn sizes(n) = match Big(n) { Small => 0, Big(k) => k }
"#;
    const MAIN: &str = r#"import shout
print("before")
print(shout("hi"), shout.shout("a", end = "?"))
print(total([1, 2, 3]), total([]), third(5), triple(1))
print(mixed([1.5, "ก", true]))
print(map([1, 2], third))
show = attempt(broken(4))
print(show["ok"], contains(show["error"], "division by zero"))
print("after")
"#;
    #[test]
    fn the_same_as_in_one_process() {
        let d = Dir::new("same");
        d.package("tools", "", "fn triple(x) = x * 3\n");
        let needs = "[dependencies]\ntools = \"../tools\"\n";
        let lib: String = LIB
            .lines()
            .filter(|l| !l.contains("match"))
            .map(|l| format!("{l}\n"))
            .collect();
        d.package("shout", needs, &lib);
        d.app("[dependencies]\nshout = \"../shout\"\n", MAIN);
        let near = text(&d.tai(&["run"]));
        d.app(ONE, MAIN);
        let far = everywhere(&d);
        assert_eq!(far, near);
        assert!(
            far.starts_with("before\nshouting\nshouting\nHI! A?\n6 0 15 mine\n"),
            "{far}"
        );
        assert!(far.ends_with("false true\nafter\n"), "{far}");
        // A mistake that ends the program says the same, with the same place.
        let src = MAIN.to_owned() + "print(broken(1))\n";
        d.app("[dependencies]\nshout = \"../shout\"\n", &src);
        let near = text(&d.tai(&["run"]));
        d.app(ONE, &src);
        assert_eq!(text(&d.tai(&["run"])), near);
        // What is no data stays where it is.
        for (call, why) in [("odd()", "not "), ("mixed(third)", "not ")] {
            d.app(ONE, &format!("import shout\nprint({call})\n"));
            let o = text(&d.tai(&["run"]));
            assert!(
                o.contains("takes and gives only numbers") && o.contains(why),
                "{o}"
            );
        }
    }
    #[test]
    fn it_gets_only_its_permissions() {
        let d = Dir::new("allowed");
        let lib = "fn look(p) = read_text(p)\nfn keep(p) { write_text(p, \"x\") }\n";
        d.package("shout", "", lib);
        d.write("app/data/a.txt", "a");
        d.write("app/other/b.txt", "b");
        let main = "import shout\nprint(look(\"data/a.txt\"))\nprint(attempt(look(\"other/b.txt\"))[\"ok\"])\n";
        let give = |what: &str, rules: &str| {
            let one = ONE.replace("true }", &format!("true, permissions = [{what}] }}"));
            d.app(&format!("{one}{rules}"), main)
        };
        // The program itself may do everything, and the package nothing.
        d.app(ONE, main);
        let o = text(&d.tai(&["run"]));
        assert!(o.contains("read_text needs the permission \"read\""), "{o}");
        // Which files is up to the project.
        give("\"read\", \"write\"", "");
        let o = text(&d.tai(&["run"]));
        assert!(o.contains("[permissions]") && o.contains("shout"), "{o}");
        give(
            "\"read\", \"write\"",
            "[permissions]\nread = [\"data\"]\nwrite = [\"out\"]\n",
        );
        assert_eq!(everywhere(&d), "a\nfalse\n");
        // Both walls at once.
        assert_eq!(text(&d.tai(&["run", "--sandbox"])), "a\nfalse\n");
        // It cannot start programs behind its wall.
        d.package("shout", "", "fn look(p) = run(\"echo\", [])\n");
        give("\"run\"", "[permissions]\nrun = [\"echo\"]\n");
        let o = text(&d.tai(&["run"]));
        assert!(
            o.contains("shout") && o.contains("cannot start other programs"),
            "{o}"
        );
    }
    #[test]
    fn mistakes_are_said() {
        let d = Dir::new("said");
        d.package("shout", "", "fn ask() = input(\"\")\n");
        d.app(ONE, "import shout\nprint(ask())\n");
        for args in [&["run"][..], &["build", "-o", "made"], &["check"]] {
            let o = text(&d.tai(args));
            assert!(o.contains("separate package shout cannot use input"), "{o}");
        }
        d.package("shout", "", "fn add(a: Int) -> Int = a + \"x\"\n");
        d.app(ONE, "import shout\nprint(1)\n");
        let o = d.tai(&["check"]);
        assert!(!o.status.success(), "{}", text(&o));
        d.package(
            "shout",
            "",
            "fn deep(n: Int) -> Int {\n    if n == 0 { return 0 }\n    return deep(n - 1) + 1\n}\n",
        );
        d.app(ONE, "import shout\nprint(deep(100))\n");
        let o = d.tai(&["build", "--native", "-o", "made"]);
        assert!(
            text(&o).contains("build it without --native"),
            "{}",
            text(&o)
        );
        d.package(
            "app",
            "[dependencies]\nshout = { path = \"../shout\", separate = 1 }\n",
            "",
        );
        let o = d.tai(&["run"]);
        assert!(
            text(&o).contains("separate must be true or false"),
            "{}",
            text(&o)
        );
    }
}
