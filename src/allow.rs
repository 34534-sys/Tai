// What a program may do outside of itself: `[permissions]` in tai.toml.
//
// Without that section a program may do all that the person who runs it may do. With it, all
// that is not listed is refused. Every built-in function that uses a file, a database, another
// program or the network asks here first, in every way to run a program.
//
// Packages are checked before the program starts, see `project::Limits`.
use super::R;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
};

/// What tai.toml says. Folders and files are as they are written there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub run: Vec<String>,
    pub app_data: Vec<String>,
    pub serve: bool,
    pub secrets: Vec<String>,
}
struct Limits {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    rules: Rules,
    /// Folders of applications that the program asked for.
    own: Mutex<Vec<PathBuf>>,
}
static LIMITS: OnceLock<Limits> = OnceLock::new();

/// Limits this process from now on. There is no way back. `base` is the folder in which the
/// names in the rules begin.
pub fn limit(rules: Rules, base: &Path) -> R<()> {
    let real = |names: &[String]| {
        let all = names.iter().map(|name| {
            real(&base.join(name)).map_err(|e| format!("[permissions] cannot use {name:?}: {e}"))
        });
        all.collect::<R<Vec<_>>>()
    };
    let new = Limits {
        read: real(&rules.read)?,
        write: real(&rules.write)?,
        rules,
        own: Mutex::default(),
    };
    let twice = "the permissions of this program are already set";
    LIMITS.set(new).map_err(|_| twice.into())
}
/// Where a file is, or would be, without links and `..`.
fn real(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // A link to nothing: a new file would be somewhere else.
            if fs::symlink_metadata(path).is_ok() {
                return Err(io::Error::other("a link that leads nowhere"));
            }
            let name = path.file_name().ok_or(e)?;
            if cfg!(windows) && !plain(&name.to_string_lossy()) {
                return Err(io::Error::other("a name with a special meaning on Windows"));
            }
            Ok(real(parent(path))?.join(name))
        }
        done => done,
    }
}
fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}
/// Whether Windows takes the name of a new file as it is written.
fn plain(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let stem = stem.to_ascii_uppercase();
    let port = ["COM", "LPT"].iter().any(|x| {
        stem.strip_prefix(x)
            .is_some_and(|n| n.chars().count() == 1 && !n.starts_with(char::is_alphabetic))
    });
    let device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$");
    !(port || device || name.contains([':', '~']) || name.ends_with(['.', ' ']))
}
/// Files that say what the next run may do.
fn steers(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    let name = name.to_string_lossy().to_lowercase();
    matches!(&*name, "tai.toml" | "tai.lock") || name.ends_with(".tai") || name.ends_with(".nora")
}
fn refused(what: &str, name: &str, key: &str) -> String {
    format!(
        "{name}: no permission to {what}, `{key}` under [permissions] in tai.toml does not allow it"
    )
}
impl Limits {
    fn covers(&self, all: &[PathBuf], path: &Path) -> bool {
        let own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().chain(own.iter()).any(|x| path.starts_with(x))
    }
}
fn place(name: &str) -> R<PathBuf> {
    real(Path::new(name)).map_err(|e| format!("{name}: {e}"))
}
/// Whether the program has limits at all.
pub fn limited() -> bool {
    LIMITS.get().is_some()
}
pub fn read(name: &str) -> R<()> {
    let Some(limits) = LIMITS.get() else {
        return Ok(());
    };
    if limits.covers(&limits.read, &place(name)?) {
        return Ok(());
    }
    Err(refused("read this", name, "read"))
}
pub fn write(name: &str) -> R<()> {
    match LIMITS.get() {
        None => Ok(()),
        Some(limits) => may_write(limits, name, &place(name)?),
    }
}
fn may_write(limits: &Limits, name: &str, path: &Path) -> R<()> {
    if !limits.covers(&limits.write, path) {
        return Err(refused("write this", name, "write"));
    }
    if steers(path) {
        return Err(format!(
            "{name}: a program with [permissions] cannot change Tai programs or tai.toml"
        ));
    }
    Ok(())
}
/// For a file or folder that gets another name. A link is moved itself, not what it leads to.
pub fn take_away(name: &str) -> R<()> {
    let Some(limits) = LIMITS.get() else {
        return Ok(());
    };
    read(name)?;
    write(name)?;
    let path = Path::new(name);
    let Some(last) = path.file_name() else {
        return Err(format!("{name}: expected the name of a file or folder"));
    };
    let home = real(parent(path)).map_err(|e| format!("{name}: {e}"))?;
    may_write(limits, name, &home.join(last))
}
pub fn database(name: &str) -> R<()> {
    if LIMITS.get().is_none() || matches!(name, "" | ":memory:") {
        return Ok(());
    }
    // SQLite may read more than a name in this.
    if name.starts_with("file:") {
        return Err(format!(
            "{name}: a program with [permissions] needs the name of a file here"
        ));
    }
    read(name)?;
    write(name)
}
pub fn run(name: &str) -> R<()> {
    match LIMITS.get() {
        Some(limits) if !limits.rules.run.iter().any(|x| x == name) => {
            Err(refused("start this program", name, "run"))
        }
        _ => Ok(()),
    }
}
pub fn serve(name: &str) -> R<()> {
    match LIMITS.get() {
        Some(limits) if !limits.rules.serve => {
            Err(refused("open a server or a window", name, "serve"))
        }
        _ => Ok(()),
    }
}
/// Whether the program may have the folder of this application.
pub fn app_data(name: &str) -> R<()> {
    match LIMITS.get() {
        Some(limits) if !limits.rules.app_data.iter().any(|x| x == name) => Err(refused(
            "use the folder of this application",
            name,
            "app_data",
        )),
        _ => Ok(()),
    }
}
/// Whether the program may read this environment variable.
pub fn secret(name: &str) -> R<()> {
    match LIMITS.get() {
        Some(limits) if !limits.rules.secrets.iter().any(|x| x == name) => {
            Err(refused("read this environment variable", name, "secrets"))
        }
        _ => Ok(()),
    }
}
/// The program got this folder and may use what is in it.
pub fn now_own(folder: &Path) -> R<()> {
    let Some(limits) = LIMITS.get() else {
        return Ok(());
    };
    let folder = real(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut own = limits.own.lock().unwrap_or_else(PoisonError::into_inner);
    if !own.contains(&folder) {
        own.push(folder)
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_with_a_meaning() {
        for name in [
            "a.txt",
            "ข้อมูล.csv",
            "command",
            "COMX",
            "console.log",
            "com12",
        ] {
            assert!(plain(name), "{name}")
        }
        for name in [
            "NUL",
            "con.txt",
            "Com1",
            "lpt9.csv",
            "a.",
            "a ",
            "a.tai::$DATA",
            "MAIN~1.TAI",
            "aux .x",
        ] {
            assert!(!plain(name), "{name}")
        }
        for name in ["tai.toml", "TAI.Lock", "src/Main.TAI", "a.nora", ".tai"] {
            assert!(steers(Path::new(name)), "{name}")
        }
        for name in ["tai.txt", "a.tai.txt", "tai", "out/data.toml"] {
            assert!(!steers(Path::new(name)), "{name}")
        }
    }
    #[test]
    fn places_that_do_not_exist() {
        let here = fs::canonicalize(".").unwrap();
        assert_eq!(
            real(Path::new("none/a/b.txt")).unwrap(),
            here.join("none/a/b.txt")
        );
        assert_eq!(real(Path::new("src/../none")).unwrap(), here.join("none"));
        for (name, place) in [
            ("none/../src", here.join("src")),
            ("none/..", here.clone()),
            ("none/a/../../../x", here.parent().unwrap().join("x")),
        ] {
            let found = real(Path::new(name));
            if cfg!(windows) {
                // Windows takes `none/..` out of a name before it looks for the file, so this
                // is the file that it would open.
                assert_eq!(found.unwrap(), place, "{name}")
            } else {
                assert!(found.is_err(), "{name}")
            }
        }
    }
}
