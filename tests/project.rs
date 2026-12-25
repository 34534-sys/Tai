use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tai-project-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, sub: &str, args: &[&str], ok: bool) -> String {
        let o = Command::new(env!("CARGO_BIN_EXE_tai"))
            .args(args)
            .current_dir(self.0.join(sub))
            .output()
            .unwrap();
        assert_eq!(o.status.success(), ok, "{args:?}: {o:?}");
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    }
    fn write(&self, path: &str, body: &str) {
        fs::write(self.0.join(path), body).unwrap()
    }
    fn get(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }
    fn new_lib(&self, n: &str) {
        self.run("", &["new", n, "--lib"], true);
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn project_lifecycle() {
    let d = Dir::new("life");
    d.run("", &["new", "demo"], true);
    d.run("", &["new", "demo"], false);
    d.run("demo/src", &["check"], true);
    d.run("demo", &["test"], true);
    d.write("demo/tests/first.tai", "assert_eq(1, 2)");
    d.write("demo/tests/last.tai", "assert(true)");
    let out = d.run("demo", &["test"], false);
    assert!(
        out.contains("2 passed, 1 failed")
            && out.contains("first.tai")
            && out.contains("assertion failed")
    );
    d.write("demo/src/main.tai", "print(args()[0])");
    assert_eq!(d.run("demo", &["run", "--", "ไทย"], true), "ไทย\n");
    d.run("", &["new", "../bad.name"], false);
    d.run("", &["new", "while"], false);
}
#[test]
fn graph() {
    let d = Dir::new("graph");
    d.new_lib("mathlib");
    d.new_lib("mid");
    d.run("", &["new", "app"], true);
    d.run("mid", &["add", "../mathlib"], true);
    d.write(
        "mid/src/lib.tai",
        "import mathlib\nfn quad(x:Int)->Int { return mathlib_double(mathlib_double(x)) }",
    );
    d.run("app", &["add", "../mid"], true);
    d.write("app/src/main.tai", "import mid\nprint(quad(5))");
    assert_eq!(d.run("app", &["run"], true), "20\n");
    assert!(d.run("app", &["list"], true).contains("mathlib 0.1.0"));
    d.write(
        "mathlib/src/lib.tai",
        "fn mathlib_double(x:Int)->Int { return x*3 }",
    );
    assert!(d.run("app", &["run"], false).contains("tai lock"));
    d.run("app", &["lock"], true);
    assert_eq!(d.run("app", &["run"], true), "45\n");
    let before = d.get("app/tai.toml");
    d.run("app", &["add", "../mid"], false);
    assert_eq!(d.get("app/tai.toml"), before);
    d.run("app", &["remove", "mid"], true);
    assert!(d.run("app", &["check"], false).contains("not found"));
}
#[test]
fn prevent_cycles() {
    let d = Dir::new("cyc");
    d.new_lib("a");
    d.new_lib("b");
    d.run("a", &["add", "../b"], true);
    let before = d.get("b/tai.toml");
    let lock = d.get("b/tai.lock");
    assert!(d.run("b", &["add", "../a"], false).contains("cyclic"));
    assert_eq!(d.get("b/tai.toml"), before);
    assert_eq!(d.get("b/tai.lock"), lock);
}
fn execute(bin: &Path) -> String {
    let o = Command::new(bin).output().unwrap();
    assert!(o.status.success());
    String::from_utf8(o.stdout).unwrap()
}
#[test]
fn cached_native_build() {
    let d = Dir::new("cache");
    d.run("", &["new", "app"], true);
    let bin = d.0.join(if cfg!(windows) {
        "app/build/release/app.exe"
    } else {
        "app/build/release/app"
    });
    assert!(
        d.run("app", &["build", "--native", "--release"], true)
            .starts_with("built ")
    );
    assert!(
        d.run("app", &["build", "--native", "--release"], true)
            .starts_with("fresh ")
    );
    assert_eq!(execute(&bin), "Hello Tai 42\n");
    d.write("app/src/lib.tai", "fn app_double(x:Int)->Int {return x+1}");
    d.run("app", &["build", "--native", "--release"], true);
    assert_eq!(execute(&bin), "Hello Tai 22\n");
    d.write("app/src/lib.tai", "fn broken(");
    d.run("app", &["build", "--native", "--release"], false);
    assert_eq!(execute(&bin), "Hello Tai 22\n");
    d.write("app/src/main.tai", "print(42)");
    fs::remove_file(&bin).unwrap();
    fs::write(&bin, "unrelated").unwrap();
    d.run("app", &["build", "--native", "--release"], false);
    assert_eq!(fs::read_to_string(bin).unwrap(), "unrelated");
}

#[test]
fn portable_diamond() {
    let d = Dir::new("portable");
    for lib in ["base", "left", "right"] {
        d.new_lib(lib)
    }
    d.run("", &["new", "app"], true);
    for lib in ["left", "right"] {
        d.run(lib, &["add", "../base"], true);
        d.write(
            &format!("{lib}/src/lib.tai"),
            &format!("import base\nfn {lib}_double(x) = base_double(x)"),
        );
        d.run("app", &["add", &format!("../{lib}")], true);
    }
    d.write(
        "app/src/main.tai",
        "import left\nimport right\nprint(left_double(10)+right_double(11))",
    );
    d.write(
        "app/tests/multi.tai",
        "import left\nimport right\nassert_eq(left_double(1)+right_double(1),4)",
    );
    d.write("app/.env", "not source");
    d.write("app/src/history.sqlite", "not source");
    d.write("base/NOTICE", "notice");
    let lock = d.get("app/tai.lock");
    let manifest = d.get("app/tai.toml");
    let tree = d.run("app/src", &["tree"], true);
    assert_eq!(
        tree,
        "app 0.1.0\n├── left 0.1.0\n│   └── base 0.1.0\n└── right 0.1.0\n    └── base 0.1.0 (*)\n"
    );
    d.run("app", &["lock", "--check"], true);
    d.run("app", &["vendor", "../สำเนา ทดสอบ"], true);
    d.run("app", &["vendor", "../สำเนา ทดสอบ"], false);
    assert_eq!(lock, d.get("app/tai.lock"));
    assert_eq!(manifest, d.get("app/tai.toml"));
    let out = d.0.join("สำเนา ทดสอบ");
    assert!(!out.join(".env").exists() && !out.join("src/history.sqlite").exists());
    assert_eq!(d.get("สำเนา ทดสอบ/vendor/base/NOTICE"), "notice");
    for dir in ["app", "base", "left", "right"] {
        fs::remove_dir_all(d.0.join(dir)).unwrap()
    }
    fs::rename(out, d.0.join("moved")).unwrap();
    assert_eq!(tree, d.run("moved", &["tree"], true));
    d.run("moved", &["lock", "--check"], true);
    d.run("moved/vendor/right", &["lock", "--check"], true);
    d.run("moved", &["test"], true);
    assert_eq!(d.run("moved", &["run"], true), "42\n");
    d.run("moved", &["build", "--release"], true);
    assert_eq!(execute(&d.0.join("moved/build/release/app")), "42\n");
    let pin = d.get("moved/tai.lock");
    d.write("moved/vendor/base/src/lib.tai", "fn base_double(x) = x * 3");
    for args in [
        &["lock", "--check"][..],
        &["tree"],
        &["run"],
        &["build", "--release"],
        &["vendor"],
    ] {
        assert!(d.run("moved", args, false).contains("base"));
    }
    assert_eq!(pin, d.get("moved/tai.lock"));
    assert!(!d.0.join("moved/portable").exists());
}

#[test]
fn check_lock_is_read_only_and_export_is_exclusive() {
    let d = Dir::new("strict-lock");
    d.run("", &["new", "app"], true);
    fs::remove_file(d.0.join("app/tai.lock")).unwrap();
    d.run("app", &["lock", "--check"], false);
    d.run("app", &["vendor"], false);
    assert!(!d.0.join("app/tai.lock").exists());
    d.run("app", &["lock"], true);
    d.run("app", &["vendor"], true);
    d.run("app", &["vendor"], false);
    d.run("app/portable", &["test"], true);
    fs::create_dir(d.0.join("existing")).unwrap();
    d.run("app", &["vendor", "../existing"], false);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../.env", d.0.join("app/src/link.tai")).unwrap();
        d.run("app", &["vendor", "../invalid"], false);
        assert!(!d.0.join("invalid").exists());
    }
}

#[test]
fn export_preserves_custom_manifest_and_legacy_sources() {
    let d = Dir::new("legacy");
    d.new_lib("helper");
    d.run("", &["new", "demo"], true);
    d.write("helper/src/plus.nora", "fn plus(x) = x + 1");
    d.write(
        "helper/src/lib.tai",
        "import plus\nfn helper_double(x) = plus(x) * 2",
    );
    d.write("demo/tai.toml","[package]\nname='demo'\nversion='1.2.3'\n[settings]\nextra='ok'\n[dependencies]\nhelper='../helper'\n");
    d.write(
        "demo/src/main.tai",
        "import helper\nprint(helper_double(20))",
    );
    d.run("demo", &["lock"], true);
    d.run("demo/src", &["vendor", "../../offline"], true);
    let out = d.get("offline/tai.toml");
    assert!(out.contains("extra='ok'") && out.contains("vendor/helper"));
    assert_eq!(d.run("offline", &["run"], true), "42\n");
    assert_eq!(
        d.run("offline", &["tree"], true),
        "demo 1.2.3\n└── helper 0.1.0\n"
    );
    d.run("demo", &["vendor", "src/nested"], false);
    d.run("demo", &["vendor", "--unknown"], false);
    d.write("demo/tai.lock", "invalid\n");
    d.run("demo", &["lock", "--check"], false);
    assert_eq!(d.get("demo/tai.lock"), "invalid\n");
}

#[test]
fn nested_dependency_conflicts_and_shadowing() {
    let d = Dir::new("aliases");
    d.new_lib("base");
    d.new_lib("wrapper");
    d.run("", &["new", "app"], true);
    d.run("wrapper", &["add", "../base"], true);
    d.run("app", &["add", "../wrapper"], true);
    d.run("app", &["add", "../base"], true);
    d.write(
        "app/tests/base.tai",
        "import base\nassert_eq(base_double(2),4)",
    );
    assert!(d.run("app", &["test"], false).contains("Rename the file"));
    d.new_lib("second");
    d.write(
        "second/tai.toml",
        "[package]\nname='base'\nversion='0.1.0'\n",
    );
    d.write(
        "wrapper/tai.toml",
        "[package]\nname='wrapper'\nversion='0.1.0'\n[dependencies]\nbase='../second'\n",
    );
    assert!(
        d.run("app", &["lock", "--check"], false)
            .contains("multiple sources for package base")
    );
    d.run("app", &["vendor"], false);
    assert!(!d.0.join("app/portable").exists());
}

#[cfg(unix)]
#[test]
fn compiler_wrapper_cache() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("wrapper");
    d.run("", &["new", "app"], true);
    let wrapper = d.0.join("rustc");
    d.write(
        "rustc",
        r#"#!/bin/sh
if [ "$1" = "-vV" ]; then
    [ "$TEST_VERSION" != broken ] || exit 1
    echo "$TEST_VERSION"
else
    PATH="$ORIGINAL_PATH" exec rustc "$@"
fi
"#,
    );
    fs::set_permissions(wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let paths =
        std::env::join_paths(std::iter::once(d.0.clone()).chain(std::env::split_paths(&path)))
            .unwrap();
    for (version, expected) in [
        ("one", "built "),
        ("one", "fresh "),
        ("two", "built "),
        ("broken", ""),
        ("two", "fresh "),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_tai"))
            .current_dir(d.0.join("app"))
            .env("PATH", &paths)
            .env("ORIGINAL_PATH", &path)
            .env("TEST_VERSION", version)
            .args(["build", "--native"])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), version != "broken", "{out:?}");
        assert!(out.stdout.starts_with(expected.as_bytes()), "{out:?}");
        if version == "broken" {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("cannot determine rustc version")
            );
        }
    }
}
#[test]
fn packages_name_the_language_they_need() {
    let d = Dir::new("language");
    d.run("", &["new", "app"], true);
    let made = d.get("app/tai.toml");
    let line = made.lines().find(|x| x.starts_with("tai = ")).unwrap();
    let with = |version: &str| {
        d.write("app/tai.toml", &made.replace(line, version));
    };
    // Older packages have no such line, and any older language is fine.
    for version in ["", "tai = \"0.1\"", line] {
        with(version);
        assert_eq!(d.run("app", &["run"], true), "Hello Tai 42\n");
    }
    with("tai = \"99.0\"");
    for command in ["run", "check", "test", "build", "lock"] {
        let out = d.run("app", &[command], false);
        assert!(
            out.contains("app needs Tai 99.0 or newer, this is Tai "),
            "{out}"
        );
    }
    for version in ["1", "1.0.0", "1.x", "", "-1.0"] {
        with(&format!("tai = \"{version}\""));
        let out = d.run("app", &["run"], false);
        assert!(out.contains("package.tai must be a Tai version"), "{out}");
    }
    with("tai = 1.0");
    assert!(
        d.run("app", &["run"], false)
            .contains("package.tai must be")
    );
    // A dependency can be the one that needs a newer Tai.
    d.write("app/tai.toml", &made);
    d.new_lib("tools");
    d.run("app", &["add", "../tools"], true);
    let tools = d.get("tools/tai.toml");
    d.write("tools/tai.toml", &tools.replace(line, "tai = \"99.0\""));
    let out = d.run("app", &["run"], false);
    assert!(out.contains("tools needs Tai 99.0 or newer"), "{out}");
    // Limits that this version does not know must not look as if they worked.
    let limits = "\n[permissions]\nread = [\"data\"]\n";
    d.write("tools/tai.toml", &format!("{tools}{limits}"));
    let out = d.run("app", &["run"], false);
    assert!(out.contains("[permissions] needs a newer Tai"), "{out}");
    d.write("tools/tai.toml", &tools);
    d.write(
        "app/tai.toml",
        &format!("{}{limits}", d.get("app/tai.toml")),
    );
    for command in ["run", "check", "test", "build", "lock"] {
        let out = d.run("app", &[command], false);
        assert!(out.contains("[permissions] needs a newer Tai"), "{out}");
    }
}
