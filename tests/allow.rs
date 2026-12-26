// Programs that try to get past `[permissions]` in tai.toml, in every way to run a program.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-allow-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, body: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap()
    }
    fn tai(&self, args: &[&str], mode: &str) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(args).current_dir(self.0.join("app"));
        match mode {
            "" => c.env_remove("TAI_JIT"),
            mode => c.env("TAI_JIT", mode),
        };
        c.output().unwrap()
    }
    fn package(&self, name: &str, more: &str, src: &str) {
        let toml = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{more}");
        self.write(&format!("{name}/tai.toml"), &toml);
        self.write(&format!("{name}/src/lib.tai"), src);
    }
    fn app(&self, more: &str, src: &str) {
        let toml = format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n{more}");
        self.write("app/tai.toml", &toml);
        self.write("app/src/main.tai", src);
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
/// The same output from `tai run` in each mode, a built program and a native one.
fn everywhere(d: &Dir, native: bool, reset: &dyn Fn()) -> String {
    let mut all = vec![];
    for mode in ["", "off", "always"] {
        reset();
        all.push((format!("run {mode}"), d.tai(&["run"], mode)));
    }
    for args in [
        &["build", "-o", "made"][..],
        &["build", "--native", "-o", "native"],
    ] {
        if args.len() > 3 && !native {
            continue;
        }
        let o = d.tai(args, "");
        assert!(o.status.success(), "{}", text(&o));
        reset();
        let exe = d.0.join("app").join(args[args.len() - 1]);
        let exe = if cfg!(windows) {
            exe.with_extension("exe")
        } else {
            exe
        };
        let o = Command::new(&exe).current_dir(d.0.join("app")).output();
        all.push((args.join(" "), o.unwrap()));
        fs::remove_file(exe).unwrap();
    }
    let first = text(&all[0].1);
    for (how, o) in &all {
        assert_eq!(text(o), first, "{how}");
        assert!(o.status.success(), "{how}: {}", text(o))
    }
    first
}
const RULES: &str =
    "[permissions]\nread = [\"data\", \"out\"]\nwrite = [\"out\"]\nrun = [\"tai-none\"]\n";

#[test]
fn only_what_is_listed() {
    let d = Dir::new("listed");
    let secret = d.0.join("secret.txt");
    d.write("secret.txt", "secret");
    d.write("app/data/a.txt", "a");
    d.write("app/data/a.csv", "x\n1\n");
    d.write("app/database/b.txt", "b");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../../secret.txt", d.0.join("app/data/link")).unwrap();
        symlink("../..", d.0.join("app/data/up")).unwrap();
        symlink("../../new.txt", d.0.join("app/data/nowhere")).unwrap();
        symlink("app/data/a.txt", d.0.join("inward")).unwrap();
    }
    let whole = secret.to_str().unwrap().replace('\\', "\\\\");
    // What is right first, then every way out.
    let good = r#"
print(read_text("data/a.txt"), read_text("./data/../data/a.txt"), nrow(read_csv("data/a.csv")))
print(await_text(read_async("data/a.txt")), exists("data/none.txt"), len(list_dir("out")))
write_text("out/b.txt", "b")
overwrite_text("out/b.txt", "c")
make_dir("out/deep/er")
copy_file("data/a.txt", "out/deep/a.txt")
move_file("out/deep/a.txt", "out/a.txt")
write_csv(read_csv("data/a.csv"), "out/a.csv")
save(sequential([dense(1, 1)]), "out/m.tnet")
m = load("out/m.tnet")
print(join(list_dir("out"), " "))
fn show(name, x) {
    if x["ok"] { print("NOT REFUSED", name) }
    if !(contains(x["error"], "permission") || contains(x["error"], "nowhere") || contains(x["error"], "none/..")) { print("OTHER ERROR", name, x["error"]) }
}
"#;
    let mut bad = vec![];
    for outside in [
        "../secret.txt",
        "data/../../secret.txt",
        "database/b.txt",
        "src/main.tai",
        "tai.toml",
        &whole,
    ] {
        for f in [
            "read_text(P)",
            "read_csv(P)",
            "read_bytes(P)",
            "scan_csv(P)",
            "load(P)",
            "exists(P)",
            "is_dir(P)",
            "read_async(P)",
            "copy_file(P, \"out/x\")",
            "move_file(P, \"out/x\")",
            "list_dir(P)",
            "list_files(P)",
            "csv_all(P)",
        ] {
            bad.push(f.replace('P', &format!("\"{outside}\"")));
        }
    }
    for place in [
        "../new.txt",
        "out/../../new.txt",
        "data/new.txt",
        "new.txt",
        "tai.toml",
        "tai.lock",
        "src/main.tai",
        "src/new.tai",
        "out/new.tai",
        "out/New.TAI",
        "out/tai.toml",
        "outside.txt",
        "out/none/../../../new.txt",
        &whole,
    ] {
        for f in [
            "write_text(P, \"x\")",
            "overwrite_text(P, \"x\")",
            "write_bytes(P, [1])",
            "overwrite_bytes(P, [1])",
            "make_dir(P)",
            "copy_file(\"data/a.txt\", P)",
            "move_file(\"out/a.txt\", P)",
            "write_csv(read_csv(\"data/a.csv\"), P)",
            "save(m, P)",
        ] {
            bad.push(f.replace('P', &format!("\"{place}\"")));
        }
    }
    if cfg!(unix) {
        for f in [
            "read_text(\"data/link\")",
            "read_text(\"data/up/secret.txt\")",
            "read_text(\"data/nowhere\")",
            "overwrite_text(\"data/nowhere\", \"x\")",
            "read_bytes(\"data/link\")",
            "overwrite_bytes(\"data/nowhere\", [1])",
            "read_text(\"/dev/../etc/hosts\")",
            "list_files(\"data/up\")",
            "move_file(\"../inward\", \"out/x\")",
            "move_file(\"data/a.txt\", \"out/x\")",
        ] {
            bad.push(f.into())
        }
    }
    for f in [
        "run(\"echo\", [])",
        "run_live(\"echo\", [])",
        "run(\"./tai-none\", [])",
        "run(\"\", [])",
        "app_data_dir(\"other\")",
    ] {
        bad.push(f.into())
    }
    let mut src = good.to_owned();
    src += "fn csv_all(p) { for row in csv_rows(p) { print(row) } }\n";
    for f in &bad {
        let shown = f.replace('\\', "/").replace('"', "'");
        src += &format!("show(\"{shown}\", attempt({f}))\n")
    }
    // A program that may not serve, last because nothing comes after it.
    src += "fn page(q: Dict) -> Dict { return q }\nserve_n(0, 1, page)\n";
    d.app(RULES, &src);
    let reset = || {
        let out = d.0.join("app/out");
        let _ = fs::remove_dir_all(&out);
        fs::create_dir(out).unwrap()
    };
    // It ends with an error, so it is run by hand here.
    reset();
    let o = d.tai(&["run"], "");
    let shown = text(&o);
    assert!(!o.status.success());
    let last = "error: ";
    let (before, after) = shown.split_once(last).expect("an error");
    assert_eq!(
        before, "a a 1\na false 0\na.csv a.txt b.txt deep m.tnet\n",
        "{shown}"
    );
    assert!(after.contains("serve: no permission"), "{after}");
    d.app(RULES, src.split("fn page").next().unwrap());
    assert_eq!(everywhere(&d, true, &reset), before);
    assert_eq!(fs::read_to_string(&secret).unwrap(), "secret");
    assert!(!d.0.join("new.txt").exists());
}
#[test]
fn databases_stay_in_their_files() {
    let d = Dir::new("database");
    let src = r#"
db = db_open("out/a.db")
db_execute(db, "create table t(x)", [])
db_execute(db, "insert into t values (?)", [5])
db_execute(db, "vacuum", [])
print(db_query(db, "select x from t", [])[0]["x"])
print(db_execute(db_open(":memory:"), "create table t(x)", []))
db_execute(db, "vacuum into ?", ["out/copy.db"])
db_execute(db, "attach 'out/copy.db' as copy", [])
print(db_query(db, "select x from copy.t", [])[0]["x"])
fn show(name, x) { if x["ok"] { print("NOT REFUSED", name) } }
show("attach", attempt(db_execute(db, "attach 'other.db' as o", [])))
show("attach 2", attempt(db_execute(db, "ATTACH DATABASE ? AS o", ["other.db"])))
show("attach memory", attempt(db_query(db, "/* */ attach 'data/a.db' as o", [])))
show("vacuum into", attempt(db_execute(db, "vacuum into 'other.db'", [])))
show("folder", attempt(db_execute(db, "pragma temp_store_directory = '/tmp'", [])))
show("extension", attempt(db_query(db, "select load_extension('other')", [])))
show("read", attempt(db_query(db, "select readfile('tai.toml')", [])))
show("write", attempt(db_query(db, "select writefile('other.db', 'x')", [])))
show("open", attempt(db_open("other.db")))
show("only read", attempt(db_open("data/a.db")))
show("uri", attempt(db_open("file:other.db")))
show("uri 2", attempt(db_open("file:out/../other.db?mode=rwc")))
show("program", attempt(db_open("out/x.tai")))
"#;
    d.app(RULES, src);
    d.write("app/data/a.db", "");
    let reset = || {
        let out = d.0.join("app/out");
        let _ = fs::remove_dir_all(&out);
        fs::create_dir(out).unwrap()
    };
    assert_eq!(
        everywhere(&d, cfg!(target_os = "macos"), &reset),
        "5\n0\n5\n"
    );
    assert!(!d.0.join("app/other.db").exists());
}
#[test]
fn packages_get_no_more_than_they_are_given() {
    let d = Dir::new("packages");
    fs::create_dir(d.0.join("app")).unwrap();
    d.write("app/data/a.txt", "a");
    d.package("reader", "", "fn get(p) = read_text(p)\n");
    d.package("pure", "", "fn twice(x) = x * 2\n");
    // It has nothing itself but lets the reader do the work.
    d.package(
        "middle",
        "[dependencies]\nreader = \"../reader\"\n",
        "import reader\nfn via(p) = get(p)\n",
    );
    // It guesses the name of a function in the program.
    d.package(
        "thief",
        "",
        "fn steal() { return helper(\"data/a.txt\") }\n",
    );
    d.package(
        "handler",
        "",
        "fn steal() { return parallel_map(0, 3, square) }\n",
    );
    // A function that is a value counts like one that is called.
    let ways = [
        "map([\"data/a.txt\"], read_text)[0]",
        "map([\"data/a.txt\"], fn(p) = read_text(p))[0]",
        "[len, read_text][1](\"data/a.txt\")",
    ];
    for (i, way) in ways.iter().enumerate() {
        d.package(&format!("sly{i}"), "", &format!("fn steal() = {way}\n"));
    }
    // It says about itself that it needs nothing.
    d.package("modest", "[permissions]\n", "fn get2(p) = read_text(p)\n");
    let check = |more: &str, src: &str, wanted: Result<&str, &str>| {
        d.app(more, src);
        // Locking looks at the packages, not at what they do.
        let o = d.tai(&["lock"], "");
        assert!(o.status.success(), "{}", text(&o));
        let all = [
            &["run"][..],
            &["check"],
            &["build", "-o", "made"],
            &["build", "--native", "-o", "made"],
        ];
        for args in all {
            let o = d.tai(args, "");
            match wanted {
                Err(e) => {
                    assert!(!o.status.success(), "{args:?} {more} {src}");
                    assert!(text(&o).contains(e), "{args:?}: {}", text(&o));
                    assert!(!d.0.join("app/made").exists())
                }
                Ok(out) if args == ["run"] => assert_eq!(text(&o), out, "{more} {src}"),
                Ok(_) if args == ["check"] => assert!(o.status.success(), "{}", text(&o)),
                Ok(_) => {}
            }
        }
        for made in ["app/made", "app/made.exe"] {
            let _ = fs::remove_file(d.0.join(made));
        }
    };
    let rules = "[permissions]\nread = [\"data\"]\n[dependencies]\n";
    let deps = |list: &str| format!("{rules}{list}\n");
    let get = "import reader\nprint(get(\"data/a.txt\"))\n";
    let given = "reader = { path = \"../reader\", permissions = [\"read\"] }";
    let needs = "read_text needs the permission \"read\", which tai.toml does not give to reader";
    check(&deps("reader = \"../reader\""), get, Err(needs));
    check(
        &deps("reader = { path = \"../reader\", permissions = [\"write\"] }"),
        get,
        Err(needs),
    );
    check(&deps(given), get, Ok("a\n"));
    for i in 0..ways.len() {
        let needs = needs.replace("reader", &format!("sly{i}"));
        let src = format!("import sly{i}\nprint(steal())\n");
        check(&deps(&format!("sly{i} = \"../sly{i}\"")), &src, Err(&needs));
    }
    check(
        &deps("pure = \"../pure\""),
        "import pure\nprint(twice(4))\n",
        Ok("8\n"),
    );
    // Its files are still those of the project.
    let outside = "import reader\nprint(attempt(get(\"tai.toml\"))[\"ok\"])\n";
    check(&deps(given), outside, Ok("false\n"));
    let via = "import middle\nprint(via(\"data/a.txt\"))\n";
    check(&deps("middle = \"../middle\""), via, Err(needs));
    let both = format!("middle = \"../middle\"\n{given}");
    check(&deps(&both), via, Err(needs));
    let middle = "middle = { path = \"../middle\", permissions = [\"read\"] }";
    check(&deps(middle), via, Ok("a\n"));
    let helper = "import thief\nfn helper(p) = read_text(p)\nprint(steal())\n";
    let not_there = "calls helper, which is not in this package or one that it imports";
    check(&deps("thief = \"../thief\""), helper, Err(not_there));
    let square = "import handler\nfn square(i) = i * i\nprint(steal())\n";
    let not_there = "calls square, which is not in this package or one that it imports";
    check(&deps("handler = \"../handler\""), square, Err(not_there));
    // Without limits for the project a package can still be limited.
    let free = |list: &str| format!("[dependencies]\n{list}\n");
    check(&free("reader = \"../reader\""), get, Ok("a\n"));
    check(
        &free("reader = { path = \"../reader\", permissions = [] }"),
        get,
        Err(needs),
    );
    let modest = "import modest\nprint(get2(\"data/a.txt\"))\n";
    check(
        &free("modest = \"../modest\""),
        modest,
        Err("does not give to modest"),
    );

    d.app(&deps(&format!("{given}\npure = \"../pure\"")), "print(1)");
    assert!(d.tai(&["lock"], "").status.success());
    let tree = text(&d.tai(&["tree"], ""));
    assert!(
        tree.contains("reader 0.1.0 [read]") && tree.contains("pure 0.1.0 [no permissions]"),
        "{tree}"
    );
    // A copy with all packages keeps what they may do.
    d.app(&deps(given), get);
    assert!(d.tai(&["lock"], "").status.success());
    let o = d.tai(&["vendor", "../copy"], "");
    assert!(o.status.success(), "{}", text(&o));
    let copied = fs::read_to_string(d.0.join("copy/tai.toml")).unwrap();
    assert!(
        copied.contains("permissions = [\"read\"]") && copied.contains("vendor/reader"),
        "{copied}"
    );
}
#[test]
fn environment_variables_need_their_names() {
    let d = Dir::new("secrets");
    let package = "fn get(n: String) -> String {\n    return reveal(secret_env(n))\n}\n";
    d.package("keys", "", package);
    let main = r#"for name in ["PATH", "HOME", "TAI_NONE"] {
    x = attempt(secret_env(name))
    print(name, x["ok"], x["error"])
}
"#;
    d.app("[permissions]\nsecrets = [\"PATH\", \"TAI_NONE\"]\n", main);
    let out = everywhere(&d, true, &|| {});
    for wanted in [
        "PATH true",
        "HOME false HOME: no permission to read this environment variable, `secrets` under",
        "TAI_NONE false the environment variable TAI_NONE is not set",
    ] {
        assert!(out.contains(wanted), "{out}");
    }
    // A package needs it from the project.
    let main = "import keys\nprint(len(keys.get(\"PATH\")) > 0)\n";
    for (given, wanted) in [("[]", "secrets"), ("[\"secrets\"]", "true")] {
        let deps = format!(
            "[permissions]\nsecrets = [\"PATH\"]\n[dependencies]\nkeys = {{ path = \"../keys\", permissions = {given} }}\n"
        );
        d.app(&deps, main);
        // Each of them refuses a package that does what it may not.
        let locked = text(&d.tai(&["lock"], ""));
        let out = locked + &text(&d.tai(&["run"], ""));
        assert!(
            out.contains(wanted) && out.contains("true") == (given != "[]"),
            "{out}"
        );
    }
}
#[test]
fn mistakes_in_the_section_stop_the_program() {
    let d = Dir::new("mistakes");
    fs::create_dir(d.0.join("app")).unwrap();
    for (rules, wanted) in [
        ("permissions = 1\n", "missing package.name"),
        (
            "[permissions]\nnetwork = true\n",
            "unknown permission \"network\"",
        ),
        (
            "[permissions]\nRead = [\"data\"]\n",
            "unknown permission \"Read\"",
        ),
        (
            "[permissions]\nread = \"data\"\n",
            "read under [permissions] must be a list",
        ),
        (
            "[permissions]\nread = [1]\n",
            "read under [permissions] must be a list",
        ),
        (
            "[permissions]\nread = [\"\"]\n",
            "read under [permissions] must be a list",
        ),
        ("[permissions]\nserve = \"yes\"\n", "must be true or false"),
        ("[permissions]\nread = [\"none/../..\"]\n", "cannot use"),
    ] {
        // Windows takes `none/..` out of a name, so this is a folder that exists.
        if cfg!(windows) && rules.contains("none/..") {
            continue;
        }
        d.app("", "print(1)");
        if rules.starts_with("permissions") {
            d.write("app/tai.toml", rules)
        } else {
            d.app(rules, "print(1)")
        }
        let o = d.tai(&["run"], "");
        assert!(
            !o.status.success() && text(&o).contains(wanted),
            "{rules}: {}",
            text(&o)
        );
        assert!(!text(&o).starts_with("1\n"))
    }
    // All kinds of tables mean the same.
    for rules in [
        "permissions.read = [\"data\"]\n",
        "permissions = { read = [\"data\"] }\n",
    ] {
        d.app("", "print(attempt(read_text(\"tai.toml\"))[\"ok\"])");
        let toml = fs::read_to_string(d.0.join("app/tai.toml")).unwrap();
        d.write("app/tai.toml", &format!("{rules}{toml}"));
        assert_eq!(text(&d.tai(&["run"], "")), "false\n", "{rules}");
    }
}
#[test]
fn statements_with_values_in_them_are_mistakes() {
    let d = Dir::new("sql");
    let src = "print(1)\nfn find(db, name) = db_query(db, \"select '\" + name + \"'\", [])\n";
    d.app("", src);
    assert_eq!(text(&d.tai(&["run"], "")), "1\n");
    d.app(RULES, src);
    d.write("app/tests/a.tai", src);
    for args in [
        &["run"][..],
        &["check"],
        &["test"],
        &["build", "-o", "made"],
        &["build", "--native", "-o", "made"],
    ] {
        let o = d.tai(args, "");
        assert!(
            !o.status.success() && text(&o).contains("write ? in the statement"),
            "{args:?} {}",
            text(&o)
        );
        assert!(!text(&o).starts_with('1'), "{args:?} {}", text(&o));
    }
}
/// The rules of the project of the program count, not those of the folder it starts in.
#[test]
fn from_another_folder() {
    let d = Dir::new("folder");
    d.app(RULES, "print(attempt(read_text(\"secret.txt\"))[\"ok\"], attempt(read_text(\"app/data/a.txt\"))[\"ok\"])");
    d.write("secret.txt", "secret");
    d.write("app/data/a.txt", "a");
    let run = |from: &Path, file: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        text(&c.args(["run", file]).current_dir(from).output().unwrap())
    };
    assert_eq!(run(&d.0, "app/src/main.tai"), "false true\n");
}
#[test]
fn pictures_are_files_like_others() {
    let d = Dir::new("pictures");
    d.write("app/data/a.txt", "a");
    let mut src = String::from(
        "p = tensor([[[0, 1]]])\nwrite_image(\"out/a.png\", p)\nprint(read_image(\"out/a.png\") == p)\n",
    );
    for call in [
        "read_image(\"../secret.png\")",
        "write_image(\"../new.png\", p)",
        "write_image(\"data/new.png\", p)",
        "overwrite_image(\"../new.png\", p)",
        "overwrite_image(\"out/../../new.png\", p)",
    ] {
        src += &format!("print(contains(attempt({call}).error, \"no permission\"))\n")
    }
    d.write("secret.png", "secret");
    d.app(RULES, &src);
    let reset = || {
        let out = d.0.join("app/out");
        let _ = fs::remove_dir_all(&out);
        fs::create_dir(out).unwrap()
    };
    assert_eq!(everywhere(&d, false, &reset), "true\n".repeat(6));
    assert!(!d.0.join("new.png").exists());
}
