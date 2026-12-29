// tool/tai.tai: the command `tai` with no Rust inside. scripts/check_tool.py compares it on many
// programs, this is what a short time allows.
use super::*;
use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::fs::PermissionsExt as _,
    process::Stdio,
};

/// The command, made once.
fn tool() -> &'static Path {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let d = dir("tool");
        for f in fs::read_dir(home().join("tool")).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), d.0.join(f.file_name())).unwrap();
        }
        fs::copy(home().join("src/speak.txt"), d.0.join("speak.txt")).unwrap();
        fs::create_dir(d.0.join("studio")).unwrap();
        for f in fs::read_dir(home().join("templates/studio")).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), d.0.join("studio").join(f.file_name())).unwrap();
        }
        let points = home().join("examples/points.csv");
        fs::copy(points, d.0.join("studio/points.csv")).unwrap();
        let mut c = Command::new(maker());
        c.arg(home().join("run")).arg("arm64-tool");
        let o = c.arg(d.0.join("tai.tai")).arg(d.0.join("made")).output();
        let o = o.unwrap();
        assert!(o.status.success(), "{}", text(&o));
        let made = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tool");
        let _ = fs::remove_file(&made);
        fs::copy(d.0.join("made"), &made).unwrap();
        fs::set_permissions(&made, fs::Permissions::from_mode(0o755)).unwrap();
        made
    })
}
struct Place(Dir);
impl Place {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let path = std::env::temp_dir().join(format!("tai-tool-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("tmp")).unwrap();
        for (file, src) in files {
            fs::write(path.join(file), src).unwrap()
        }
        Self(Dir(path))
    }
    fn say(&self, program: &Path, args: &[&str], language: &str) -> Output {
        let mut c = Command::new(program);
        c.args(args).current_dir(&self.0.0);
        c.env("TAI_LANG", language)
            .env("TMPDIR", self.0.0.join("tmp"));
        c.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut c = c.stderr(Stdio::piped()).spawn().unwrap();
        let _ = c.stdin.take().unwrap().write_all(b"typed\n");
        c.wait_with_output().unwrap()
    }
    /// The first time makes the program, the second only loads it.
    fn same(&self, args: &[&str]) {
        for language in ["en", "th"] {
            let known = self.say(Path::new(env!("CARGO_BIN_EXE_tai")), args, language);
            for _ in 0..2 {
                let own = self.say(tool(), args, language);
                assert_eq!(text(&own), text(&known), "{args:?}");
                assert_eq!(own.status.code(), known.status.code(), "{args:?}");
            }
        }
    }
}
#[test]
fn the_command_without_rust_runs_and_checks_the_same() {
    let p = Place::new(
        "run",
        &[
            ("a.tai", "print(args(), input())\nx = [1]\nprint(x[1])\n"),
            ("half.tai", "print(1)\nprint(half(3))\nx = 1.0 * (7 / 2)\n"),
            ("part.tai", "\u{feff}fn สองเท่า(x) = x * 2\r\n"),
            ("main.tai", "\u{feff}import part\r\nprint(สองเท่า(21))\r\n"),
            ("wrong.tai", "\u{feff}print(nothing)\r\n"),
            ("open.tai", "x = (1\nprint(x)\n"),
            ("long.tai", "print(1)\nwhile true { }\n"),
            ("big.tai", "var a = [1]\nwhile true { a = push(a, 2) }\n"),
            ("note.tai", "x = 1.0 * (7 / 2)\n"),
        ],
    );
    let all = [
        &["run", "a.tai", "--", "-x", "b c"][..],
        &["a.tai", "--", "-x"],
        &["half.tai"],
        &["main.tai"],
        &["wrong.tai"],
        &["check", "main.tai"],
        &["check", "wrong.tai"],
        &["check", "open.tai"],
        &["check", "note.tai"],
        &["run", "--max-time", "0.2", "long.tai"],
        &["run", "--max-time", "soon", "long.tai"],
        &["run", "--max-memory", "80", "big.tai"],
        &["run", "none.tai"],
        &["fmt", "main.tai"],
        &["fmt", "main.tai", "--check"],
        &["fmt", "open.tai"],
        &["fmt"],
        &["bogus"],
        &["--version"],
        &["check"],
    ];
    std::thread::scope(|s| {
        for args in all {
            s.spawn(|| p.same(args));
        }
    })
}
#[test]
fn the_command_without_rust_formats_and_builds() {
    let p = Place::new(
        "build",
        &[("main.tai", "\u{feff}print( 1+2 )\r\nprint(1/0)")],
    );
    let run = |args: &[&str]| p.say(tool(), args, "en");
    assert!(run(&["fmt", "main.tai", "--write"]).status.success());
    let now = fs::read_to_string(p.0.0.join("main.tai")).unwrap();
    assert!(now.starts_with("print(1 + 2)\r\n"), "{now:?}");
    assert!(run(&["fmt", "main.tai", "--check"]).status.success());
    let o = run(&["build", "main.tai", "-o", "made"]);
    assert_eq!(text(&o), "built made\n");
    let o = p.say(&p.0.0.join("made"), &[], "en");
    assert!(text(&o).starts_with("3\nerror: main.tai: line 2: division by zero"));
    let o = run(&["build", "main.tai", "-o", "made"]);
    assert!(text(&o).contains("already exists"), "{}", text(&o));
}
/// Whoever else can write there could change what the next `tai run` does.
#[test]
fn programs_are_kept_where_nobody_else_can_change_them() {
    let p = Place::new("kept", &[("a.tai", "print(1)\n")]);
    let run = || text(&p.say(tool(), &["a.tai"], "en"));
    assert_eq!(run(), "1\n");
    let mut all = fs::read_dir(p.0.0.join("tmp")).unwrap();
    let kept = all.next().unwrap().unwrap().path();
    let mode = |x: u32| fs::set_permissions(&kept, fs::Permissions::from_mode(x)).unwrap();
    let is = fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(is & 0o777, 0o700);
    mode(0o777);
    assert!(run().contains("must belong to you alone"));
    mode(0o700);
    for f in fs::read_dir(&kept).unwrap() {
        fs::write(f.unwrap().path(), "broken").unwrap()
    }
    assert_eq!(run(), "1\n");
    // What is in the way of a file of the cache only costs the time to make the program again.
    for f in fs::read_dir(&kept).unwrap() {
        let f = f.unwrap().path();
        fs::remove_file(&f).unwrap();
        fs::create_dir(f).unwrap()
    }
    assert_eq!(run(), "1\n");
    fs::remove_dir_all(&kept).unwrap();
    std::thread::scope(|s| {
        let all: Vec<_> = (0..12).map(|_| s.spawn(run)).collect();
        for one in all {
            assert_eq!(one.join().unwrap(), "1\n")
        }
    });
    fs::remove_dir_all(&kept).unwrap();
    std::os::unix::fs::symlink(p.0.0.join("tmp"), &kept).unwrap();
    assert!(run().contains("must belong to you alone"));
}
/// They are not in the programs of others, so they do not count with those of `run`.
#[test]
fn places_of_the_command_that_touch_memory_are_counted() {
    // What the systems share or a Mac has, and what Linux and Windows have in place of it.
    for (name, most) in [("host", 42), ("host_linux", 18), ("host_windows", 36)] {
        let src = fs::read_to_string(home().join(format!("tool/{name}.tai"))).unwrap();
        let count = src.lines().filter(|x| x.contains("system_call(")).count();
        assert!((1..=most).contains(&count), "{name} {count}");
        assert!(!src.contains("memory_get(") && !src.contains("memory_set("));
    }
}
/// Every way to write where a file is on Windows. load.c has one disk, `C:`, and one other
/// computer, `\\server\share`, both with the files of this Mac.
#[test]
fn places_as_people_write_them_on_windows() {
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status().unwrap();
    if !other.success() {
        return eprintln!("x86-64 not tried: this Mac has no Rosetta");
    }
    let files = [
        ("b.tai", "import part\nprint(two(21))\n"),
        ("part.tai", "fn two(x) = x * 2\nfn bad() { fail(\"no\") }\n"),
        ("e.tai", "import part\nbad()\n"),
        ("wrong.tai", "import part\n\nprint(missing)\n"),
    ];
    let p = Place::new("windows-places", &files);
    let d = p.0.0.canonicalize().unwrap();
    loader(&p.0, "windows-x86_64");
    // The files of the command, and what packs them, as scripts/check_system.py starts it.
    let own = d.join("own");
    fs::create_dir_all(own.join("studio")).unwrap();
    for from in ["front", "code", "tool"] {
        for f in fs::read_dir(home().join(from)).unwrap() {
            let f = f.unwrap();
            if f.path().is_file() {
                fs::copy(f.path(), own.join(f.file_name())).unwrap();
            }
        }
    }
    fs::copy(home().join("src/speak.txt"), own.join("speak.txt")).unwrap();
    for f in ["templates/studio/README.md", "examples/points.csv"] {
        let to = own.join("studio").join(f.rsplit('/').next().unwrap());
        fs::copy(home().join(f), to).unwrap();
    }
    fs::copy(
        home().join("scripts/build_with_tai.tai"),
        d.join("build_with_tai.tai"),
    )
    .unwrap();
    for from in ["front", "code"] {
        for f in fs::read_dir(home().join(from)).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), d.join(f.file_name())).unwrap();
        }
    }
    let made = |maker: &Path, args: &[String]| {
        let mut c = Command::new(maker);
        let o = c.args(args).current_dir(&d).output().unwrap();
        assert!(o.status.success(), "{}", text(&o));
    };
    let words = |cpu: &str, all: &[&str]| -> Vec<String> {
        let run = home().join("run").display().to_string();
        [run.as_str(), cpu]
            .iter()
            .chain(all)
            .map(|x| x.to_string())
            .collect()
    };
    let back = |x: &Path| x.display().to_string().replace('/', "\\");
    std::thread::scope(|s| {
        for (cpu, src, to) in [
            ("windows-x86_64", "build_with_tai.tai", "maker.exe"),
            ("windows-x86_64-tool", "own/tai.tai", "command.exe"),
        ] {
            s.spawn(move || made(maker(), &words(cpu, &[src, to])));
        }
    });
    // A small program is enough to see where it puts sources.tai.
    fs::remove_file(own.join("sources.tai")).unwrap();
    fs::write(own.join("small.tai"), "print(1)\n").unwrap();
    let mut args = vec!["maker.exe".to_string()];
    let place = format!("C:{}", back(&own));
    let (main, small) = (format!(r"{place}\small.tai"), format!(r"{place}\small.exe"));
    args.extend(words("windows-x86_64-tool", &[&main, &small]));
    // realpath as check_system.py has it on Windows.
    let bin = d.join("bin");
    fs::create_dir(&bin).unwrap();
    let real = "#!/bin/sh\nfor x; do [ \"$x\" = -- ] && continue\n\
        p=$(/bin/realpath \"$(printf %s \"${x#C:}\" | tr '\\\\' /)\") || exit 1\n\
        echo \"C:$p\"; done\n";
    fs::write(bin.join("realpath"), real).unwrap();
    fs::set_permissions(bin.join("realpath"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new(d.join("load"));
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let o = c.args(&args).current_dir(&d).env("PATH", path).output();
    let o = o.unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(own.join("sources.tai").is_file() && own.join("small.exe").is_file());
    // A program that starts another by its own name starts it with the loader again.
    let again = d.join("tai");
    let line = format!(
        "#!/bin/sh\nTAI_LOAD_SELF='{0}/tai' exec '{0}/load' '{0}/command.exe' \"$@\"\n",
        d.display()
    );
    fs::write(&again, line).unwrap();
    fs::set_permissions(&again, fs::Permissions::from_mode(0o755)).unwrap();
    let say = |args: &[&str]| {
        let mut c = Command::new(&again);
        c.env("LOCALAPPDATA", format!("C:{}/tmp", d.display()));
        let o = c.args(args).current_dir(&d).env("TAI_LANG", "en").output();
        text(&o.unwrap())
    };
    let (slash, back) = (d.display().to_string(), back(&d));
    fs::create_dir(d.join("sub")).unwrap();
    let ways = [
        String::new(),
        r".\".into(),
        "C:".into(),
        r"sub\..\".into(),
        format!(r"C:{back}\"),
        format!("C:{slash}/"),
        format!(r"C:{slash}\sub/..\"),
        format!(r"\\server\share{back}\"),
        format!("//server/share{slash}/"),
    ];
    for (i, w) in ways.iter().enumerate() {
        assert_eq!(say(&["run", &format!("{w}b.tai")]), "42\n", "{w}");
        let out = say(&["run", &format!("{w}e.tai")]);
        assert!(
            out.starts_with(&format!("error: {w}e.tai: line 2: part.tai: line 2: no")),
            "{w}: {out}"
        );
        let name = format!("{w}wrong.tai");
        let out = say(&["check", &name]);
        let want = format!("error: {name}: line 3: unknown variable 'missing'");
        assert!(out.starts_with(&want), "{w}: {out}");
        assert!(out.contains("3 | print(missing)"), "{w}: {out}");
        let new = format!("{w}out{i}.exe");
        let out = say(&["build", &format!("{w}b.tai"), "-o", &new]);
        assert_eq!(out, format!("built {new}\n"));
        assert!(d.join(format!("out{i}.exe")).is_file(), "{w}");
        // A project made there finds its own files, and a package that is named with `\`.
        let at = format!("{w}app{i}");
        assert!(say(&["new", &at]).starts_with("created "), "{w}");
        let toml = d.join(format!("app{i}/tai.toml"));
        let src = fs::read_to_string(&toml).unwrap();
        assert!(src.contains(&format!("name = \"app{i}\"")), "{src}");
        let out = say(&["run", &format!(r"{at}\src\main.tai")]);
        assert_eq!(out, "Hello Tai 42\n", "{w}");
    }
}
/// Projects, packages from folders and from Git, `tai test` and `tai vendor`. Everything in
/// scripts/check_projects.py takes 20 seconds, these are the parts with the most in them.
#[test]
fn projects_and_packages_are_the_same() {
    std::thread::scope(|s| {
        for part in ["new", "tests", "graph", "git", "copy", "edit"] {
            s.spawn(move || {
                let mut c = Command::new("python3");
                c.arg(home().join("scripts/check_projects.py"));
                let o = c.arg(env!("CARGO_BIN_EXE_tai")).arg(tool()).arg(part);
                let o = o.output().unwrap();
                assert!(o.status.success(), "{}", text(&o));
            });
        }
    });
}
/// `tai lsp`: every answer about every example and every wrong program.
#[test]
fn editors_get_the_same_answers() {
    let run = |script: &str, args: &[&Path]| {
        let mut c = Command::new("python3");
        c.arg(home().join(script)).args(args);
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", text(&o));
    };
    let known = Path::new(env!("CARGO_BIN_EXE_tai"));
    std::thread::scope(|s| {
        s.spawn(|| run("scripts/check_editor.py", &[known, tool()]));
        s.spawn(|| run("scripts/check_lsp.py", &[tool()]));
    });
}
/// `tai repl --json`: every program of the tests and examples in pieces. scripts/check_pieces.py
/// takes a minute for all, these are the parts with variables, functions, tables and mistakes.
#[test]
fn pieces_give_the_same_values() {
    std::thread::scope(|s| {
        for part in ["ok/call", "ok/f", "bad/s", "bad/index", "examples/t"] {
            s.spawn(move || {
                let mut c = Command::new("python3");
                c.arg(home().join("scripts/check_pieces.py"));
                let o = c.arg(env!("CARGO_BIN_EXE_tai")).arg(tool()).arg(part);
                let o = o.output().unwrap();
                assert!(o.status.success(), "{}", text(&o));
            });
        }
    });
}
/// A stop ends the piece and the question it waits with, and what was there stays.
#[test]
fn pieces_stop_and_ask() {
    let mut p = Command::new(tool())
        .args(["repl", "--json"])
        .env("TAI_LANG", "en")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = p.stdin.take().unwrap();
    let mut said = BufReader::new(p.stdout.take().unwrap()).lines();
    let mut next = || said.next().unwrap().unwrap();
    writeln!(to, r#"{{"run":"var n = 0"}}"#).unwrap();
    assert_eq!(next(), r#"{"done":true}"#);
    // On a busy computer the stop may come before the first turn of a loop that begins after "go".
    let endless = r#"{"run":"while true {\n n += 1\n if n == 1000 { print(\"go\") }\n}"}"#;
    writeln!(to, "{endless}").unwrap();
    assert!(next().contains("go"));
    writeln!(to, r#"{{"stop":true}}"#).unwrap();
    assert!(next().contains("stopped"));
    assert_eq!(next(), r#"{"done":true}"#);
    writeln!(to, r#"{{"run":"n >= 1000"}}"#).unwrap();
    assert_eq!(next(), r#"{"value":"true"}"#);
    assert_eq!(next(), r#"{"done":true}"#);
    writeln!(to, r#"{{"run":"input(\"who? \")"}}"#).unwrap();
    assert_eq!(next(), r#"{"ask":"who? "}"#);
    writeln!(to, r#"{{"answer":"me"}}"#).unwrap();
    assert_eq!(next(), r#"{"value":"me"}"#);
    assert_eq!(next(), r#"{"done":true}"#);
    writeln!(to, r#"{{"run":"input(\"who? \")"}}"#).unwrap();
    assert_eq!(next(), r#"{"ask":"who? "}"#);
    writeln!(to, r#"{{"stop":true}}"#).unwrap();
    assert!(next().contains("stopped"));
    assert_eq!(next(), r#"{"done":true}"#);
    drop(to);
    assert!(p.wait().unwrap().success());
}
/// `separate = true`: the same values and mistakes as in one process, and what crosses is read like
/// a file from a stranger.
#[test]
fn separate_packages_have_a_process_of_their_own() {
    let d = dir("apart");
    let lib = "fn half(x) = x / 2.0\nfn same(x) = x\nfn show(p: String) -> String = read_text(p)\nfn odd() = fail(\"why\")\nfn slice(a, b) = a - b\n";
    let main = "import far\nprint(half(3.0), map([1.0, 2.0], half), same([na(), {}, 1]))\nprint(attempt(show(\"tai.toml\")).ok)\nt = dataframe({\"x\": [1, 2]})\nprint(slice(5, 2), (t |> filter(x > 1)).x)\nodd()\n";
    for (name, more, file, src) in [
        ("far", "", "lib.tai", lib),
        (
            "app",
            "[dependencies]\nfar = { path = \"../far\", separate = true, permissions = [\"read\"] }\n[permissions]\nread = [\"src\"]\n",
            "main.tai",
            main,
        ),
    ] {
        fs::create_dir_all(d.0.join(name).join("src")).unwrap();
        let toml = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{more}");
        fs::write(d.0.join(name).join("tai.toml"), toml).unwrap();
        fs::write(d.0.join(name).join("src").join(file), src).unwrap();
    }
    let at = d.0.join("app");
    let said = |program: &Path, args: &[&str]| {
        let mut c = Command::new(program);
        text(
            &c.args(args)
                .env("TAI_LANG", "en")
                .current_dir(&at)
                .output()
                .unwrap(),
        )
    };
    let known = Path::new(env!("CARGO_BIN_EXE_tai"));
    said(known, &["lock"]);
    let want = said(known, &["run"]);
    assert!(
        want.contains("1.5 [0.5, 1] [NA, Dict{}, 1]\nfalse\n3 [2]\n")
            && want.contains("lib.tai: line 4: why"),
        "{want}"
    );
    assert_eq!(said(tool(), &["run"]), want);
    assert_eq!(said(tool(), &["run", "--sandbox"]), want);
    let mut c = Command::new("python3");
    c.arg(home().join("scripts/fuzz_apart.py"))
        .arg(tool())
        .arg("5");
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
}
/// `tai build --app`: a program with a window as something that Finder opens.
#[test]
fn windows_become_apps() {
    let d = dir("app");
    let src = "fn h(e: Dict) -> Dict { return {} }\nwindow_test({}, [], h)\nprint(\"done\")\n";
    fs::write(d.0.join("w.tai"), src).unwrap();
    fs::write(d.0.join("p.tai"), "print(1)\n").unwrap();
    let build = |file: &str, out: &str| {
        let mut c = Command::new(tool());
        let c = c.args(["build", file, "--app", "-o", out]);
        c.env("TAI_LANG", "en").current_dir(&d.0).output().unwrap()
    };
    let o = build("w.tai", "A & ก");
    assert!(o.status.success(), "{}", text(&o));
    let app = d.0.join("A & ก.app");
    let info = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
    assert!(info.contains("<string>A &amp; ก</string>"), "{info}");
    let mut c = Command::new("codesign");
    let o = c.args(["--verify", "--strict"]).arg(&app).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let o = Command::new(app.join("Contents/MacOS/TaiApp"))
        .output()
        .unwrap();
    assert_eq!(text(&o), "done\n");
    assert!(text(&build("w.tai", "A & ก.app")).contains("already exists"));
    assert!(text(&build("p.tai", "p")).contains("--app requires a Tai window"));
    // Nothing half made stays.
    let mut all = fs::read_dir(&d.0).unwrap();
    assert!(!all.any(|x| x.unwrap().file_name().to_string_lossy().starts_with(".tai")));
}
