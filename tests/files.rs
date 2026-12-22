// File operations never lose data and never leave temporary files, and other programs
// receive their arguments untouched. tests/cases covers the same functions in every mode.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, body: &str) {
        fs::write(self.0.join(name), body).unwrap()
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| !n.ends_with(".tai"))
            .collect();
        v.sort();
        v
    }
    // Runs `code` in this folder. Extra arguments reach args().
    fn command(&self, name: &str, code: &str, args: &[&str]) -> Command {
        self.write(name, code);
        let mut c = Command::new(tai());
        c.current_dir(&self.0).args(["run", name]).args(args);
        c
    }
    fn run(&self, code: &str, args: &[&str]) -> String {
        text(self.command("main.tai", code, args).output().unwrap())
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tai() -> &'static str {
    env!("CARGO_BIN_EXE_tai")
}
fn text(out: Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn two_processes_never_share_a_name() {
    for action in ["copy_file", "move_file"] {
        let dir = Folder::new(&format!("race-{action}"));
        for who in ["a", "b"] {
            for i in 0..200 {
                dir.write(&format!("{who}{i}"), &who.repeat(3000));
            }
        }
        let code = format!(
            "who = args()[0]\nvar won = 0\nfor i in 0..200 {{\n    r = attempt({action}(who + str(i), \"to\" + str(i)))\n    if r.ok {{ won += 1 }} else if !ends_with(r.error, \"already exists\") {{ fail(r.error) }}\n}}\nprint(won)\n"
        );
        let children = ["a", "b"].map(|who| {
            dir.command(&format!("{who}.tai"), &code, &[who])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        });
        let won: usize = children
            .into_iter()
            .map(|c| {
                text(c.wait_with_output().unwrap())
                    .trim()
                    .parse::<usize>()
                    .unwrap()
            })
            .sum();
        assert_eq!(won, 200, "{action}");
        for i in 0..200 {
            let body = dir.read(&format!("to{i}"));
            assert!(
                body == "a".repeat(3000) || body == "b".repeat(3000),
                "{action} {i}"
            );
        }
        // A copy keeps both sources, a move keeps the source that lost.
        let left = if action == "copy_file" { 600 } else { 400 };
        assert_eq!(dir.names().len(), left, "{action}");
    }
}

#[test]
fn organize_example_keeps_every_file() {
    let dir = Folder::new("organize");
    fs::create_dir_all(dir.0.join("in/ย่อย")).unwrap();
    for (name, body) in [
        ("in/a.JPG", "1"),
        ("in/ย่อย/a.JPG", "2"),
        ("in/b.csv", "3"),
        ("in/c", "4"),
    ] {
        dir.write(name, body);
    }
    let code = include_str!("../examples/organize.tai");
    assert_eq!(
        dir.run(code, &["in", "out"]),
        "รูป: a.JPG\nข้อมูล: b.csv\nอื่นๆ: c\nรูป: a-2.JPG\n"
    );
    assert_eq!(dir.read("out/รูป/a.JPG") + &dir.read("out/รูป/a-2.JPG"), "12");
    assert_eq!(dir.read("in/ย่อย/a.JPG"), "2");
    let again = dir
        .command("main.tai", code, &["in", "out"])
        .output()
        .unwrap();
    assert!(!again.status.success());
}

#[test]
fn unusual_names_and_long_paths() {
    let dir = Folder::new("names");
    dir.write("a", "ข้อมูล");
    let deep = "ยาวมาก".repeat(4) + "/";
    let code = format!(
        "deep = {:?}\nmake_dir(deep)\nfor name in [\"-rf\", \"มี ช่องว่าง\", \"🙂.txt\", deep + \"x\"] {{\n    copy_file(\"a\", name)\n    move_file(name, name + \".2\")\n    overwrite_text(name + \".2\", read_text(name + \".2\") + \"!\")\n    print(read_text(name + \".2\"))\n}}\nprint(len(list_files(\".\")))\n",
        deep.repeat(6)
    );
    assert_eq!(dir.run(&code, &[]), "ข้อมูล!\n".repeat(4) + "6\n");
}

#[test]
fn impossible_names_have_one_message() {
    let dir = Folder::new("impossible");
    let name = "x".repeat(300);
    let out = dir.run(
        &format!("for r in [attempt(make_dir(\"{name}\")), attempt(overwrite_text(\"{name}\", \"\"))] {{ print(ends_with(r.error, \": file name is too long or has a character this system does not allow\")) }}\n"),
        &[],
    );
    assert_eq!(out, "true\ntrue\n");
}

#[test]
fn ten_thousand_files_are_listed_in_order() {
    let dir = Folder::new("many");
    fs::create_dir(dir.0.join("d")).unwrap();
    for i in 0..10_000 {
        dir.write(&format!("d/{i}"), "");
    }
    let started = std::time::Instant::now();
    let out = dir.run("for path in list_files(\"d\") { print(path) }\n", &[]);
    println!("10,000 files: {:?}", started.elapsed());
    let mut want: Vec<_> = (0..10_000).map(|i| format!("d/{i}")).collect();
    want.sort();
    assert_eq!(out.lines().collect::<Vec<_>>(), want);
}

#[test]
fn arguments_output_and_exit_codes_pass_through() {
    let dir = Folder::new("child");
    dir.write("echo.tai", "for x in args() { print(\"<\" + x + \">\") }\n");
    dir.write(
        "loud.tai",
        "var s = \"0123456789abcdef\"\nfor i in 0..18 { s = s + s }\nprint(s)\nfail(s)\n",
    );
    dir.write(
        "flood.tai",
        "var s = \"0123456789abcdef\"\nfor i in 0..16 { s = s + s }\nfor i in 0..80 { print(s) }\n",
    );
    let special =
        "[\"a b; rm x\", \"$HOME\", \"*\", \"| >\", \"\\\"q\\\"\", \"\", \"ไทย\", \"-x\"]";
    let code = format!(
        "tai = args()[0]\nr = run(tai, join_args([\"run\", \"echo.tai\"], {special}))\nprint(r.code, r.output)\nloud = run(tai, [\"run\", \"loud.tai\"])\nprint(loud.code, len(loud.output) > 4000000, len(loud.error) > 4000000)\nprint(attempt(run(tai, [\"run\", \"flood.tai\"])).error == \"run: \" + tai + \": output is larger than 64 MB, use run_live or write to a file\")\nprint(\"before\")\nprint(run_live(tai, [\"run\", \"echo.tai\", \"live\"]))\n"
    );
    let code = "fn join_args(a: Array<String>, b: Array<String>) -> Array<String> {\n    var out = a\n    for x in b { out = push(out, x) }\n    return out\n}\n".to_owned() + &code;
    let out = dir.run(&code, &[tai()]).replace('\r', "");
    assert_eq!(
        out,
        "0 <a b; rm x>\n<$HOME>\n<*>\n<| >>\n<\"q\">\n<>\n<ไทย>\n<-x>\n\n1 true true\ntrue\nbefore\n<live>\n0\n"
    );
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };
    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
    }

    #[test]
    fn links_are_listed_once_and_written_through() {
        let dir = Folder::new("links");
        fs::create_dir(dir.0.join("d")).unwrap();
        dir.write("d/real", "1");
        symlink("..", dir.0.join("d/loop")).unwrap();
        symlink("real", dir.0.join("d/file")).unwrap();
        symlink("gone", dir.0.join("d/broken")).unwrap();
        let out = dir.run(
            "print(list_files(\"d\"), list_dir(\"d\"))\nprint(exists(\"d/broken\"), is_dir(\"d/broken\"), is_dir(\"d/loop\"))\noverwrite_text(\"d/file\", \"2\")\nprint(attempt(copy_file(\"d/real\", \"d/broken\")).ok, attempt(move_file(\"d/real\", \"d/broken\")).ok)\nmove_file(\"d/loop\", \"moved\")\n",
            &[],
        );
        assert_eq!(
            out,
            "[d/file, d/real] [broken, file, loop, real]\ntrue false true\nfalse false\n"
        );
        assert_eq!(dir.read("d/real"), "2");
        assert!(dir.0.join("d/file").is_symlink() && dir.0.join("moved").is_symlink());
    }

    #[test]
    fn failures_leave_nothing_behind() {
        let dir = Folder::new("denied");
        dir.write("secret", "s");
        dir.write("fixed", "old");
        dir.write("script", "#!/bin/sh\n");
        fs::create_dir(dir.0.join("locked")).unwrap();
        dir.write("locked/in", "x");
        mode(&dir.0.join("secret"), 0o000);
        // Root ignores permissions, so there is nothing to test.
        if fs::read(dir.0.join("secret")).is_ok() {
            return;
        }
        mode(&dir.0.join("fixed"), 0o444);
        mode(&dir.0.join("script"), 0o750);
        mode(&dir.0.join("locked"), 0o555);
        let out = dir.run(
            "for r in [attempt(copy_file(\"secret\", \"new\")), attempt(copy_file(\"fixed\", \"locked/new\")), attempt(move_file(\"fixed\", \"locked/new\")), attempt(move_file(\"locked/in\", \"new\")), attempt(overwrite_text(\"fixed\", \"new\")), attempt(make_dir(\"locked/new\"))] { print(r.error) }\ncopy_file(\"script\", \"copy\")\noverwrite_text(\"copy\", \"#!/bin/sh\\nexit 7\\n\")\n",
            &[],
        );
        mode(&dir.0.join("locked"), 0o755);
        assert_eq!(
            out,
            "copy_file: secret: permission denied\ncopy_file: locked/new: permission denied\nmove_file: locked/new: permission denied\nmove_file: new: permission denied\noverwrite_text: fixed: permission denied\nmake_dir: locked/new: permission denied\n"
        );
        assert_eq!(dir.names(), ["copy", "fixed", "locked", "script", "secret"]);
        assert_eq!(fs::read_dir(dir.0.join("locked")).unwrap().count(), 1);
        assert_eq!(dir.read("fixed"), "old");
        assert_eq!(dir.read("script"), "#!/bin/sh\n");
        let copied = fs::metadata(dir.0.join("copy")).unwrap().permissions();
        assert_eq!(copied.mode() & 0o777, 0o750);
    }

    // Windows does not allow ':' in a name.
    #[test]
    fn a_path_that_looks_like_a_location_is_not_one() {
        let dir = Folder::new("location");
        let code = "x = 1\nmove_file(\"a: line 1: x.csv\", \"new\")\n";
        let out = dir.command("main.tai", code, &[]).output().unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(
            err.contains("line 2: move_file: a: line 1: x.csv: no such file"),
            "{err}"
        );
        assert!(err.contains("[T401]\n  2 | move_file"), "{err}");
    }

    #[test]
    fn scripts_and_signals_report_a_code() {
        let dir = Folder::new("codes");
        dir.write("script", "#!/bin/sh\nexit 7\n");
        mode(&dir.0.join("script"), 0o755);
        let out = dir.run(
            "print(run(\"./script\", []).code, run(\"sh\", [\"-c\", \"kill -9 $$\"]).code)\n",
            &[],
        );
        assert_eq!(out, "7 137\n");
    }
}
