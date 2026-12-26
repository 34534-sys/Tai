// Packages from Git, without a network: the repositories are folders of this test, and Git is
// told that the addresses mean them.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Dir(PathBuf);
impl Dir {
    /// `app` is a project, and `git/NAME` are repositories.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tai-git-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let d = Self(dir.canonicalize().unwrap());
        fs::create_dir(d.0.join("git")).unwrap();
        d.tai("", &["new", "app"], true);
        d
    }
    fn command(&self, program: &str, sub: &str) -> Command {
        let mut c = Command::new(program);
        let base = self.0.join("git").to_str().unwrap().replace('\\', "/");
        c.current_dir(self.0.join(sub))
            // Nothing of the person who runs this counts.
            .env("GIT_CONFIG_GLOBAL", self.0.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", format!("url.file://{base}/.insteadOf"))
            .env("GIT_CONFIG_VALUE_0", "https://example.test/");
        c
    }
    fn tai(&self, sub: &str, args: &[&str], ok: bool) -> String {
        let mut c = self.command(env!("CARGO_BIN_EXE_tai"), sub);
        let o = c.args(args).output().unwrap();
        assert_eq!(o.status.success(), ok, "{args:?}: {o:?}");
        let all = [o.stdout, o.stderr].concat();
        String::from_utf8(all).unwrap().replace("\r\n", "\n")
    }
    fn app(&self, args: &[&str], ok: bool) -> String {
        self.tai("app", args, ok)
    }
    fn git(&self, sub: &str, args: &[&str]) -> String {
        let mut c = self.command("git", sub);
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.test"];
        c.args(who)
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"]);
        let o = c.args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {o:?}");
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    }
    fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap()
    }
    fn get(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }
    fn has(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
    /// A package with this in src/lib.tai, as version v1.0.0.
    fn package(&self, name: &str, more: &str, text: &str) {
        self.tai("git", &["new", name, "--lib"], true);
        let toml = format!("git/{name}/tai.toml");
        self.write(&toml, &(self.get(&toml) + more));
        self.git(&format!("git/{name}"), &["init", "-q", "-b", "main"]);
        self.release(name, text, "v1.0.0")
    }
    fn release(&self, name: &str, text: &str, tag: &str) {
        self.write(&format!("git/{name}/src/lib.tai"), text);
        let sub = format!("git/{name}");
        self.git(&sub, &["add", "."]);
        self.git(&sub, &["commit", "-q", "-m", tag, "--allow-empty"]);
        self.git(&sub, &["tag", "-f", tag]);
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const ADD: [&str; 4] = ["add", "https://example.test/shout", "--tag", "v1.0.0"];

#[test]
fn a_package_from_git() {
    let d = Dir::new("life");
    d.package("shout", "", "fn shout(s) = upper(s) + \"!\"\n");
    let out = d.app(&ADD, true);
    assert!(
        out.contains("locked 1 packages\nshout 0.1.0 from https://example.test/shout v1.0.0 ("),
        "{out}"
    );
    assert!(
        out.contains("  uses no files, programs or network\n  may use: no permissions\n"),
        "{out}"
    );
    let toml = d.get("app/tai.toml");
    let line = "shout = { git = \"https://example.test/shout\", tag = \"v1.0.0\" }";
    assert!(toml.contains(line), "{toml}");
    let commit = d.git("git/shout", &["rev-parse", "HEAD"]);
    let lock = d.get("app/tai.lock");
    let end = format!(" git {commit} v1.0.0 https://example.test/shout\n");
    assert!(lock.ends_with(&end), "{lock}");
    // Only the package itself is there, and Git leaves the folder alone.
    assert!(!d.has("app/.tai/packages/shout/.git") && !d.has("app/.tai/packages/shout/tests"));
    assert_eq!(d.get("app/.tai/.gitignore"), "*\n");
    assert_eq!(fs::read_dir(d.0.join("app/.tai")).unwrap().count(), 2);
    d.write(
        "app/src/main.tai",
        "import shout\nprint(shout(\"hi\"), shout.shout(\"yes\"))\n",
    );
    assert_eq!(d.app(&["run"], true), "HI! YES!\n");
    assert!(d.app(&ADD, false).contains("already added"));
    // The repository is gone, and all still works.
    fs::rename(d.0.join("git/shout"), d.0.join("git/away")).unwrap();
    assert_eq!(d.app(&["run"], true), "HI! YES!\n");
    assert!(
        d.app(&["lock", "--check"], true)
            .contains("verified 1 packages")
    );
    assert!(d.app(&["fetch"], true).contains("1 packages are here"));
    assert!(
        d.app(&["tree"], true)
            .contains("└── shout 0.1.0 [no permissions]")
    );
    let exe = d.0.join("built.exe");
    d.app(&["build", "-o", exe.to_str().unwrap()], true);
    let out = Command::new(&exe)
        .current_dir(Path::new("/"))
        .output()
        .unwrap();
    assert_eq!(out.stdout, b"HI! YES!\n");
    d.app(&["vendor", "../copy"], true);
    let toml = d.get("copy/tai.toml");
    assert!(
        toml.contains("path = \"vendor/shout\"") && !toml.contains("git ="),
        "{toml}"
    );
    assert!(toml.contains("permissions = []"), "{toml}");
    assert_eq!(d.tai("copy", &["run"], true), "HI! YES!\n");
    // On another computer only tai.toml and tai.lock are there.
    fs::remove_dir_all(d.0.join("app/.tai")).unwrap();
    let out = d.app(&["run"], false);
    assert!(
        out.contains("package shout v1.0.0 is not here yet, run tai fetch"),
        "{out}"
    );
    let out = d.app(&["fetch"], false);
    assert!(
        out.contains("cannot get https://example.test/shout v1.0.0: "),
        "{out}"
    );
    fs::rename(d.0.join("git/away"), d.0.join("git/shout")).unwrap();
    assert!(d.app(&["fetch"], true).starts_with("got shout v1.0.0\n"));
    assert_eq!(d.app(&["run"], true), "HI! YES!\n");
    d.app(&["remove", "shout"], true);
    assert!(!d.has("app/.tai/packages/shout") && !d.has("app/.tai/packages/shout.from"));
    assert!(!d.get("app/tai.lock").contains("shout"));
}
#[test]
fn what_is_locked_stays() {
    let d = Dir::new("locked");
    d.package("shout", "", "fn shout(s) = upper(s)\n");
    d.app(&ADD, true);
    d.write("app/src/main.tai", "import shout\nprint(shout(\"hi\"))\n");
    // Somebody changes what is there.
    let file = "app/.tai/packages/shout/src/lib.tai";
    d.write(file, "fn shout(s) = \"changed\"\n");
    assert!(
        d.app(&["run"], false)
            .contains("dependencies changed: shout")
    );
    assert!(d.app(&["fetch"], true).contains("got shout"));
    assert_eq!(d.app(&["run"], true), "HI\n");
    // The author moves the tag.
    d.release("shout", "fn shout(s) = \"moved\"\n", "v1.0.0");
    assert_eq!(d.app(&["run"], true), "HI\n");
    fs::remove_dir_all(d.0.join("app/.tai")).unwrap();
    let out = d.app(&["fetch"], false);
    assert!(
        out.contains("the tag was commit ") && out.contains(" and is now "),
        "{out}"
    );
    // Another tag, on purpose.
    d.release("shout", "fn shout(s) = s + \"?\"\n", "v2.0.0");
    let toml = d.get("app/tai.toml").replace("v1.0.0", "v2.0.0");
    d.write("app/tai.toml", &toml);
    assert!(
        d.app(&["run"], false)
            .contains("shout v2.0.0 is not here yet, run tai fetch")
    );
    assert!(d.app(&["fetch"], false).contains("run tai lock"));
    d.app(&["lock"], true);
    assert_eq!(d.app(&["run"], true), "hi?\n");
}
#[test]
fn permissions_start_at_none() {
    let d = Dir::new("allowed");
    let text =
        "fn shout(path) = upper(read_text(path))\nfn keep(path, s) {\n    write_text(path, s)\n}\n";
    d.package("shout", "", text);
    let out = d.app(&ADD, true);
    let wanted = "  uses read: read_text (lib.tai:1), which it may not\n  uses write: write_text (lib.tai:3), which it may not\n  may use: no permissions\n  to allow it, add permissions = [\"read\", \"write\"] to shout in tai.toml\n";
    assert!(out.ends_with(wanted), "{out}");
    d.write(
        "app/src/main.tai",
        "import shout\nprint(shout(\"tai.lock\") != \"\")\n",
    );
    // The project has no [permissions], and still says nothing about this package.
    let out = d.app(&["run"], false);
    assert!(
        out.contains(
            "read_text needs the permission \"read\", which tai.toml does not give to shout"
        ),
        "{out}"
    );
    let toml = d.get("app/tai.toml");
    let given = "tag = \"v1.0.0\", permissions = [\"read\", \"write\"] }";
    d.write("app/tai.toml", &toml.replace("tag = \"v1.0.0\" }", given));
    assert_eq!(d.app(&["run"], true), "true\n");
    let out = d.app(&["audit"], true);
    let wanted = "  uses read: read_text (lib.tai:1)\n  uses write: write_text (lib.tai:3)\n  may use: read, write\n";
    assert!(out.ends_with(wanted), "{out}");
    // A package has no permissions for what it gets either.
    d.package(
        "outer",
        "shout = { git = \"https://example.test/shout\", tag = \"v1.0.0\" }\n",
        "import shout\nfn outer(p) = shout(p)\n",
    );
    d.write("app/tai.toml", &toml);
    d.app(&["remove", "shout"], true);
    d.app(
        &["add", "https://example.test/outer", "--tag", "v1.0.0"],
        true,
    );
    d.write(
        "app/src/main.tai",
        "import outer\nprint(outer(\"tai.lock\"))\n",
    );
    let out = d.app(&["run"], false);
    assert!(
        out.contains("which tai.toml does not give to shout"),
        "{out}"
    );
    assert!(d.app(&["list"], true).contains("shout 0.1.0"));
}
#[test]
fn addresses_and_tags() {
    let d = Dir::new("wrong");
    d.package("shout", "", "fn shout(s) = s\n");
    let before = (d.get("app/tai.toml"), d.get("app/tai.lock"));
    let bad = |args: &[&str], wanted: &str| {
        let out = d.app(args, false);
        assert!(out.contains(wanted), "{args:?}: {out}");
        assert_eq!((d.get("app/tai.toml"), d.get("app/tai.lock")), before);
    };
    let url = "https://example.test/shout";
    bad(
        &["add", url],
        "tai add https://example.test/shout --tag v1.0.0",
    );
    bad(
        &["add", url, "--tag", "v9"],
        "cannot get https://example.test/shout v9: ",
    );
    bad(
        &["add", url, "--tag", "main"],
        "'main' is a branch, a package needs a tag",
    );
    bad(&["add", url, "--tag", "--upload-pack=touch x"], "is no tag");
    bad(
        &["add", "http://example.test/shout", "--tag", "v1"],
        "is no address of a package",
    );
    bad(
        &["add", "ext::sh -c touch% x", "--tag", "v1"],
        "usage: tai add",
    );
    bad(
        &["add", "ext://x", "--tag", "v1"],
        "is no address of a package",
    );
    // Folders of this computer are not for others to name.
    d.tai("", &["new", "secret", "--lib"], true);
    for (name, item) in [
        ("inside", "secret = \"../../../../secret\"\n"),
        (
            "outside",
            "secret = { git = \"file:///secret\", tag = \"v1\" }\n",
        ),
    ] {
        d.package(name, item, "import secret\n");
        bad(
            &[
                "add",
                &format!("https://example.test/{name}"),
                "--tag",
                "v1.0.0",
            ],
            "what it needs must be too, but secret is a folder",
        );
    }
    // Two packages that want two versions of a third one.
    d.release("shout", "fn shout(s) = s + s\n", "v2.0.0");
    for (name, tag) in [("one", "v1.0.0"), ("two", "v2.0.0")] {
        let item = format!("shout = {{ git = \"{url}\", tag = \"{tag}\" }}\n");
        d.package(name, &item, "import shout\n");
    }
    d.app(
        &["add", "https://example.test/one", "--tag", "v1.0.0"],
        true,
    );
    let out = d.app(
        &["add", "https://example.test/two", "--tag", "v1.0.0"],
        false,
    );
    assert!(out.contains("two packages need shout"), "{out}");
    d.app(&["check"], true);
}
#[test]
fn without_git() {
    let d = Dir::new("missing");
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    let c = c.current_dir(d.0.join("app")).env("PATH", d.0.join("none"));
    let out = c.args(ADD).output().unwrap();
    assert!(!out.status.success());
    let out = String::from_utf8(out.stderr).unwrap();
    assert!(
        out.contains("packages from the internet need git, get it from https://git-scm.com"),
        "{out}"
    );
    // All else works.
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    let c = c.current_dir(d.0.join("app")).env("PATH", d.0.join("none"));
    assert!(c.arg("run").output().unwrap().status.success());
}
