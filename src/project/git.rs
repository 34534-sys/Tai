// Packages from Git. `git` on this computer gets them, into .tai/packages of the project, and
// only for `tai add` and `tai fetch`: nothing else uses the network. What is there must be what
// tai.lock says, so that a tag that someone moves changes nothing here.
use super::*;
use std::collections::BTreeSet;
use std::process::{Command, Stdio};

/// `{ git = "URL", tag = "v1.0.0" }`
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Source {
    pub(super) url: String,
    pub(super) tag: String,
}
pub(super) fn is_url(text: &str) -> bool {
    text.contains("://") || text.starts_with("git@")
}
impl Source {
    pub(super) fn new(url: &str, tag: &str) -> R<Self> {
        let plain = |s: &str| {
            let odd = |c: char| c.is_whitespace() || c.is_control();
            !s.is_empty() && !s.starts_with('-') && !s.contains(odd)
        };
        // Others run programs, or send a package that anybody on the way can change.
        let safe = ["https://", "ssh://", "git@", "file://"];
        if !plain(url) || !safe.iter().any(|x| url.starts_with(x)) {
            return Err(format!(
                "{url:?} is no address of a package, it starts with https://, ssh:// or git@"
            ));
        }
        if !plain(tag) {
            return Err(format!("{tag:?} is no tag, write one such as v1.0.0"));
        }
        let (url, tag) = (url.to_owned(), tag.to_owned());
        Ok(Self { url, tag })
    }
    /// None: the package is a folder.
    pub(super) fn of(item: &Item) -> R<Option<Self>> {
        let Some(table) = item.as_table_like().filter(|t| t.contains_key("git")) else {
            return Ok(None);
        };
        let known =
            |(key, _): (&str, &Item)| matches!(key, "git" | "tag" | "permissions" | "separate");
        let text = |key: &str| table.get(key).and_then(|x| x.as_str());
        match (text("git"), text("tag")) {
            (Some(url), Some(tag)) if table.iter().all(known) => Self::new(url, tag).map(Some),
            _ => Err("expected { git = \"https://...\", tag = \"v1.0.0\" }".into()),
        }
    }
}
fn packages(home: &Path) -> PathBuf {
    home.join(".tai").join("packages")
}
/// Whether a package came from Git, and so belongs to somebody else.
pub(super) fn is_fetched(home: &Path, dir: &Path) -> bool {
    dir.starts_with(packages(home))
}
fn label(home: &Path, name: &str) -> PathBuf {
    packages(home).join(format!("{name}.from"))
}
/// The commit, the tag and the address of what is there, and who signed the tag.
pub(super) fn origin(home: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(label(home, name)).ok()?;
    Some(text.trim_end().to_owned())
}
/// Where a package is that `fetch` got before.
pub(super) fn find(home: &Path, name: &str, from: &Source) -> R<PathBuf> {
    let known = origin(home, name);
    let same = known.map(|x| {
        let parts: Vec<_> = x.split(' ').collect();
        parts.get(1..3) == Some(&[from.tag.as_str(), from.url.as_str()][..])
    });
    let dir = packages(home).join(name);
    if same != Some(true) || !dir.is_dir() {
        return Err(format!(
            "package {name} {} is not here yet, run tai fetch",
            from.tag
        ));
    }
    canonical(&dir)
}
/// The commit that tai.lock has for this package from this address.
fn locked(lock: &str, name: &str, from: &Source) -> Option<String> {
    lock.lines().find_map(|line| {
        let parts: Vec<_> = line.split(' ').collect();
        match parts[..] {
            [n, _, _, "git", commit, tag, url] | [n, _, _, "git", commit, tag, url, _] => {
                (n == name && tag == from.tag && url == from.url).then(|| commit.to_owned())
            }
            _ => None,
        }
    })
}
/// Who signed the packages from an address before: the key in tai.lock, or the one that this
/// computer saw last, also for a package that is not in the project any more.
fn signer_before(home: &Path, lock: &str, url: &str) -> Option<String> {
    let locked = lock.lines().find_map(|line| {
        let parts: Vec<_> = line.split(' ').collect();
        match parts[..] {
            [_, _, _, "git", _, _, from, key] if from == url => Some(key.to_owned()),
            _ => None,
        }
    });
    locked.or_else(|| {
        let seen = fs::read_to_string(signers(home)).ok()?;
        let key = |line: &str| Some(line.strip_prefix(url)?.strip_prefix(' ')?.to_owned());
        seen.lines().find_map(key)
    })
}
fn signers(home: &Path) -> PathBuf {
    home.join(".tai").join("signers")
}
fn remember(home: &Path, url: &str, key: &str) -> R<()> {
    let file = signers(home);
    let seen = fs::read_to_string(&file).unwrap_or_default();
    let others = seen.lines().filter(|x| x.split(' ').next() != Some(url));
    let mut text: String = others.map(|x| format!("{x}\n")).collect();
    text += &format!("{url} {key}\n");
    fs::write(&file, text).map_err(|e| err(&file, reason(&e)))
}
/// The key that signed a tag. `None` without a signature that Tai knows.
fn signer(clone: &str, tag: &str, commit: &str, scrap: &Path) -> R<Option<String>> {
    let name = format!("refs/tags/{tag}");
    let object = Command::new("git")
        .args(["-C", clone, "cat-file", "tag", &name])
        .output();
    // A tag without a text of its own has no signature either.
    let Some(object) = object.ok().filter(|o| o.status.success()).map(|o| o.stdout) else {
        return Ok(None);
    };
    const BEGIN: &[u8] = b"\n-----BEGIN SSH SIGNATURE-----";
    let Some(at) = object.windows(BEGIN.len()).rposition(|x| x == BEGIN) else {
        return Ok(None);
    };
    let (text, signature) = object.split_at(at + 1);
    let wrong = || format!("the signature of {tag} is wrong, do not use this package");
    // What was signed must be about this tag, and not about another one of the same author.
    let about = format!("object {commit}\ntype commit\ntag {tag}\n");
    if !text.starts_with(about.as_bytes()) {
        return Err(wrong());
    }
    let file = scrap.join("signature");
    fs::write(&file, signature).map_err(|e| err(&file, reason(&e)))?;
    let mut c = Command::new("ssh-keygen");
    c.args(["-Y", "check-novalidate", "-n", "git", "-s"])
        .arg(plain(file.to_str().ok_or("invalid path")?));
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = c.spawn() else {
        say(&format!(
            "{tag} has a signature, but this computer has no ssh-keygen to check it"
        ));
        return Ok(None);
    };
    if let Some(mut to) = child.stdin.take() {
        // When it does not read all, it says so itself.
        let _ = std::io::Write::write_all(&mut to, text);
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("ssh-keygen: {}", reason(&e)))?;
    let said = String::from_utf8_lossy(&out.stdout);
    let key = said.split_whitespace().find(|x| x.starts_with("SHA256:"));
    match key.filter(|_| out.status.success()) {
        Some(key) => Ok(Some(key.to_owned())),
        None => Err(wrong()),
    }
}
/// A path for a program that does not know the long form of Windows, `\\?\C:\a`, which
/// `canonicalize` gives there. Git makes no folder with such a name.
pub(super) fn plain(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    let rest = path.strip_prefix(r"\\?\");
    let disk = rest.filter(|x| x.as_bytes().get(1..3) == Some(br":\"));
    disk.unwrap_or(path).to_owned()
}
fn say(text: &str) {
    eprintln!("warning: {}", speak::message(text))
}
fn git(args: &[&str], what: &str) -> R<String> {
    let mut c = Command::new("git");
    // Nothing of the package runs, and its files are the same on every computer.
    c.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.autocrlf=false",
    ]);
    c.args(args).env("GIT_ALLOW_PROTOCOL", "https:ssh:file");
    let out = c.stdin(Stdio::null()).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            return "packages from the internet need git, get it from https://git-scm.com".into();
        }
        format!("git: {}", reason(&e))
    })?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let why = said.lines().rfind(|x| x.starts_with("fatal:"));
    let why = why.or(said.lines().last()).unwrap_or("no reason given");
    Err(format!("{what}: {}", why.trim_start_matches("fatal: ")))
}
/// A folder that is gone afterwards.
struct Scrap(PathBuf);
impl Drop for Scrap {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn folder(home: &Path) -> R<()> {
    let all = packages(home);
    let link = |p: &Path| {
        p.is_symlink()
            .then(|| err(p, "refusing to use a linked folder"))
    };
    if let Some(e) = link(&home.join(".tai")).or_else(|| link(&all)) {
        return Err(e);
    }
    fs::create_dir_all(&all).map_err(|e| err(&all, reason(&e)))?;
    // Nobody wants these in the repository of the project.
    let ignore = home.join(".tai").join(".gitignore");
    match ignore.exists() {
        true => Ok(()),
        false => write_new(&ignore, "*\n"),
    }
}
/// Gets a package and puts it where `find` looks. Gives its name. `commit` is the one that
/// tai.lock has, and `lock` is all of it.
pub(super) fn get(
    home: &Path,
    from: &Source,
    commit: Option<String>,
    lock: &str,
    taken: &dyn Fn(&str) -> bool,
) -> R<String> {
    folder(home)?;
    let new = Scrap(
        home.join(".tai")
            .join(format!("new-{}", std::process::id())),
    );
    let clone = new.0.join("clone");
    fs::create_dir(&new.0).map_err(|e| err(&new.0, reason(&e)))?;
    let to = &plain(clone.to_str().ok_or("invalid path")?);
    let branch = format!("--branch={}", from.tag);
    let what = format!("cannot get {} {}", from.url, from.tag);
    let clones = [
        "clone",
        "--quiet",
        "--depth=1",
        "--no-recurse-submodules",
        &branch,
        "--",
        &from.url,
        to,
    ];
    git(&clones, &what)?;
    // `--branch` takes a branch too, which changes all the time.
    let tag = format!("refs/tags/{}^{{commit}}", from.tag);
    let found = git(&["-C", to, "rev-parse", "--verify", "--quiet", &tag], &what)
        .map_err(|_| format!("{what}: '{}' is a branch, a package needs a tag", from.tag))?;
    if let Some(commit) = commit.filter(|x| *x != found) {
        return Err(format!(
            "{what}: the tag was commit {} and is now {}. Ask its author why, or choose another tag",
            short(&commit),
            short(&found)
        ));
    }
    let m = Manifest::load(&clone)?;
    if taken(&m.name) {
        return Err(format!("{} already added", m.name));
    }
    let key = signer(to, &from.tag, &found, &new.0)?;
    match (signer_before(home, lock, &from.url), &key) {
        (Some(old), Some(key)) if old != *key => say(&format!(
            "{} {} is signed with the key {key}, and it was {old} before. Ask its author why",
            m.name, from.tag
        )),
        (Some(old), None) => say(&format!(
            "{} {} has no signature, and it had one with the key {old} before. Ask its author why",
            m.name, from.tag
        )),
        _ => (),
    }
    let keep = new.0.join("package");
    portable::take(&clone, &keep)?;
    let dir = packages(home).join(&m.name);
    let label = label(home, &m.name);
    if dir.exists() {
        let _ = fs::remove_file(&label);
        fs::remove_dir_all(&dir).map_err(|e| err(&dir, reason(&e)))?
    }
    fs::rename(&keep, &dir).map_err(|e| err(&dir, reason(&e)))?;
    let mut text = format!("{found} {} {}", from.tag, from.url);
    if let Some(key) = key {
        text += &format!(" {key}");
        remember(home, &from.url, &key)?
    }
    text += "\n";
    fs::write(&label, text).map_err(|e| err(&label, reason(&e)))?;
    Ok(m.name)
}
pub(super) fn short(commit: &str) -> &str {
    commit.get(..10).unwrap_or(commit)
}
/// Gets what a package needs from Git, and what that needs. `again`: also what is there.
struct Fetch<'a> {
    home: &'a Path,
    lock: String,
    again: bool,
    known: BTreeMap<String, Source>,
    seen: BTreeSet<PathBuf>,
}
impl Fetch<'_> {
    fn package(&mut self, dir: &Path, m: &Manifest) -> R<()> {
        if !self.seen.insert(dir.to_owned()) {
            return Ok(());
        }
        for (name, item) in m.dependencies()? {
            let there = match m.source(dir, self.home, name, item)? {
                None => match package_dir(item) {
                    Some(there) => canonical(&dir.join(there))?,
                    None => continue,
                },
                Some(from) => self.one(name, from)?,
            };
            self.package(&there, &Manifest::load(&there)?)?
        }
        Ok(())
    }
    fn one(&mut self, name: &str, from: Source) -> R<PathBuf> {
        match self.known.get(name) {
            Some(known) if *known == from => return find(self.home, name, &from),
            Some(known) => {
                return Err(format!(
                    "two packages need {name}, one {} {} and one {} {}",
                    known.url, known.tag, from.url, from.tag
                ));
            }
            None => self.known.insert(name.to_owned(), from.clone()),
        };
        if !self.again
            && let Ok(there) = find(self.home, name, &from)
        {
            return Ok(there);
        }
        let commit = locked(&self.lock, name, &from);
        get(self.home, &from, commit, &self.lock, &|n| n != name)
            .map_err(|e| e.replace(" already added", &format!(" is there instead of {name}")))?;
        println!("got {name} {}", from.tag);
        find(self.home, name, &from)
    }
}
pub(super) fn fetch(home: &Path, m: &Manifest, again: bool) -> R<()> {
    let lock = home.join("tai.lock");
    let lock = if lock.exists() {
        read(&lock)?
    } else {
        String::new()
    };
    let mut all = Fetch {
        home,
        lock,
        again,
        known: BTreeMap::new(),
        seen: BTreeSet::new(),
    };
    all.package(home, m)
}
/// `tai fetch`
pub(super) fn command(root: &Path) -> R<()> {
    let root = canonical(root)?;
    let count = match Graph::verified(&root, false, Purpose::Inspect) {
        Ok(g) => g.pins.len(),
        Err(_) => {
            fetch(&root, &Manifest::load(&root)?, true)?;
            Graph::verified(&root, false, Purpose::Inspect)?.pins.len()
        }
    };
    println!("{count} packages are here and as tai.lock says");
    Ok(())
}
/// What `tai remove` leaves behind.
pub(super) fn forget(home: &Path, name: &str) {
    if fs::remove_file(label(home, name)).is_ok() {
        let _ = fs::remove_dir_all(packages(home).join(name));
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn other_programs_get_short_paths() {
        for (long, short) in [
            (r"\\?\C:\a b\.tai\new", r"C:\a b\.tai\new"),
            (r"\\?\UNC\host\share\ก", r"\\host\share\ก"),
            (r"\\?\Volume{1}\a", r"\\?\Volume{1}\a"),
            (r"C:\a", r"C:\a"),
            ("/home/a", "/home/a"),
        ] {
            assert_eq!(super::plain(long), short)
        }
    }
}
