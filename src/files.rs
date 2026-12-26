// Folder listings, path parts and file changes that never replace data by accident.
// Shared by the interpreter and native programs.
use super::*;
use Value::{Bool, String as Text, Unit};
use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};
pub fn signature(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "exists" | "is_dir" => (&["String"], "Bool"),
        "list_dir" | "list_files" => (&["String"], "Array<String>"),
        "file_name" | "file_stem" | "file_ext" => (&["String"], "String"),
        "make_dir" => (&["String"], "Unit"),
        "copy_file" | "move_file" | "overwrite_text" => (&["String", "String"], "Unit"),
        "read_bytes" => (&["String"], "Array<Int>"),
        "write_bytes" | "overwrite_bytes" => (&["String", "Array"], "Unit"),
        _ => return None,
    })
}
// An operation failed on this path. The same words on every system.
type Step<T> = Result<T, (PathBuf, String)>;
fn at<T>(path: &Path, r: io::Result<T>) -> Step<T> {
    r.map_err(|e| (path.to_owned(), reason(&e)))
}
fn refuse<T>(path: &Path, why: &str) -> Step<T> {
    Err((path.to_owned(), why.into()))
}
fn absent(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}
fn separator(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}
fn last(path: &str) -> &str {
    let path = path.trim_end_matches(separator);
    path.rsplit(separator).next().unwrap_or(path)
}
// Where the extension starts. Names such as .env have none.
fn dot(name: &str) -> usize {
    match name.rfind('.') {
        Some(i) if name[..i].contains(|c| c != '.') => i,
        _ => name.len(),
    }
}
fn list(folder: &str, deep: bool) -> Step<Vec<String>> {
    let clean = |s: &str| {
        if cfg!(windows) {
            s.replace('\\', "/")
        } else {
            s.to_owned()
        }
    };
    let mut out = Vec::new();
    let mut folders = vec![clean(folder)];
    while let Some(folder) = folders.pop() {
        let path = Path::new(&folder);
        for entry in at(path, fs::read_dir(path))? {
            let entry = at(path, entry)?;
            let Ok(name) = entry.file_name().into_string() else {
                return refuse(path, "contains a name that is not UTF-8");
            };
            if !deep {
                out.push(name);
                continue;
            }
            let slash = if folder.ends_with('/') { "" } else { "/" };
            let name = format!("{folder}{slash}{name}");
            let kind = at(Path::new(&name), entry.file_type())?;
            // Links to folders are not entered, so a link cycle cannot loop.
            if kind.is_dir() {
                folders.push(name)
            } else if kind.is_file()
                || (kind.is_symlink() && fs::metadata(&name).is_ok_and(|m| m.is_file()))
            {
                out.push(name)
            }
        }
    }
    out.sort_unstable();
    Ok(out)
}
fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}
// A private folder beside the target, removed again on every path out of the caller.
struct Scratch(PathBuf);
impl Scratch {
    fn new(target: &Path) -> io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT.fetch_add(1, Relaxed);
            let path = parent(target).join(format!(".tai-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
    fn file(&self) -> PathBuf {
        self.0.join("data")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.file());
        let _ = fs::remove_dir(&self.0);
    }
}
// Rename without replacing anything at `to`.
#[cfg(not(windows))]
fn rename_new(from: &Path, to: &Path, folder: bool) -> io::Result<()> {
    // rename() replaces silently, so take the name first. Only one process can.
    if folder {
        fs::create_dir(to)?
    } else {
        fs::File::create_new(to)?;
    }
    fs::rename(from, to).inspect_err(|_| {
        // Remove only our own empty placeholder.
        if folder {
            let _ = fs::remove_dir(to);
        } else if fs::symlink_metadata(to).is_ok_and(|m| m.is_file() && m.len() == 0) {
            let _ = fs::remove_file(to);
        }
    })
}
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path, _folder: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    // Canonical parents carry the prefix that lifts the 260 character limit.
    let wide = |p: &Path| -> io::Result<Vec<u16>> {
        let name = p.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let full = fs::canonicalize(parent(p))?.join(name);
        Ok(full.as_os_str().encode_wide().chain([0]).collect())
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // Without MOVEFILE_REPLACE_EXISTING this fails when `to` exists.
    // SAFETY: both strings are NUL-terminated and outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn vacant(to: &Path) -> Step<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => refuse(to, "already exists"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => at(to, Err(e)),
    }
}
fn copy(from: &Path, to: &Path) -> Step<()> {
    let meta = at(from, fs::metadata(from))?;
    if meta.is_dir() {
        return refuse(from, "is a folder");
    }
    if !meta.is_file() {
        return refuse(from, "not a regular file");
    }
    // Checked again by rename_new. This only avoids copying a large file in vain.
    vacant(to)?;
    let scratch = at(to, Scratch::new(to))?;
    // Report an unreadable source against the source, not the target.
    at(from, fs::File::open(from))?;
    at(to, fs::copy(from, scratch.file()))?;
    at(to, rename_new(&scratch.file(), to, false))
}
fn relocate(from: &Path, to: &Path) -> Step<()> {
    let folder = at(from, fs::symlink_metadata(from))?.is_dir();
    vacant(to)?;
    let home = at(to, fs::canonicalize(parent(to)))?;
    if folder && home.starts_with(at(from, fs::canonicalize(from))?) {
        return refuse(to, "is inside the folder being moved");
    }
    at(to, rename_new(from, to, folder))
}
/// What is in the file reaches the disk before anything that is written after this.
fn in_order(file: &fs::File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        use std::{ffi::c_int, os::fd::AsRawFd};
        unsafe extern "C" {
            fn fcntl(file: c_int, what: c_int, ...) -> c_int;
        }
        // `sync_all` also waits until the disk has emptied its own memory, which takes six
        // times as long.
        const BARRIER: c_int = 85;
        // SAFETY: the file is open, and this takes nothing more.
        if unsafe { fcntl(file.as_raw_fd(), BARRIER) } != -1 {
            return Ok(());
        }
    }
    // Some disks cannot do that.
    file.sync_all()
}
fn overwrite(path: &Path, body: &[u8]) -> Step<()> {
    // Write through a link instead of replacing the link itself.
    let target = match fs::symlink_metadata(path) {
        Ok(_) => at(path, fs::canonicalize(path))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(e) => return at(path, Err(e)),
    };
    let old = fs::metadata(&target).ok();
    if let Some(old) = &old {
        if old.is_dir() {
            return refuse(path, "is a folder");
        }
        if !old.is_file() {
            return refuse(path, "not a regular file");
        }
        if old.permissions().readonly() {
            return refuse(path, "permission denied");
        }
    }
    let write = || -> io::Result<()> {
        let scratch = Scratch::new(&target)?;
        let mut file = fs::File::create_new(scratch.file())?;
        file.write_all(body)?;
        if let Some(old) = &old {
            file.set_permissions(old.permissions())?
        }
        // The new text must be on disk before it takes the old one's name.
        in_order(&file)?;
        drop(file);
        fs::rename(scratch.file(), &target)
    };
    at(path, write())
}
pub fn call(name: &str, args: &[Value]) -> R<Value> {
    let (types, _) = signature(name).ok_or_else(|| format!("unknown function '{name}'"))?;
    if types.len() != args.len() {
        return Err(format!("{name} expects {} arguments", types.len()));
    }
    for (x, t) in args.iter().zip(types) {
        x.check(t)?
    }
    let text = |s: &str| Text(s.into());
    let (Text(first), second) = (&args[0], args.get(1)) else {
        unreachable!()
    };
    let base = last(first);
    match name {
        "file_name" => return Ok(text(base)),
        "file_stem" => return Ok(text(&base[..dot(base)])),
        "file_ext" => return Ok(text(&base[dot(base)..])),
        _ => {}
    }
    let empty = |v: &Value| matches!(v, Text(s) if s.is_empty());
    if empty(&args[0]) || (name != "overwrite_text" && second.is_some_and(empty)) {
        return Err(format!("{name} needs a path, got an empty String"));
    }
    match name {
        "exists" | "is_dir" | "list_dir" | "list_files" | "copy_file" | "read_bytes" => {
            allow::read(first)?
        }
        "make_dir" | "overwrite_text" | "write_bytes" | "overwrite_bytes" => allow::write(first)?,
        "move_file" => allow::take_away(first)?,
        name => unreachable!("{name} asks for no permission"),
    }
    if let ("copy_file" | "move_file", Some(Text(to))) = (name, second) {
        allow::write(to)?
    }
    let path = Path::new(first.as_str());
    let done = match (name, second) {
        ("exists", _) => match fs::symlink_metadata(path) {
            Ok(_) => Ok(Bool(true)),
            Err(e) if absent(&e) => Ok(Bool(false)),
            Err(e) => at(path, Err(e)),
        },
        ("is_dir", _) => match fs::metadata(path) {
            Ok(m) => Ok(Bool(m.is_dir())),
            Err(e) if absent(&e) => Ok(Bool(false)),
            Err(e) => at(path, Err(e)),
        },
        ("list_dir" | "list_files", _) => list(first, name == "list_files").map(|names| {
            let names = names.iter().map(|s| text(s)).collect::<Vec<_>>();
            Value::Array(Rc::new(names.into()))
        }),
        ("make_dir", _) => at(path, fs::create_dir_all(path)).map(|()| Unit),
        ("copy_file", Some(Text(to))) => copy(path, Path::new(to.as_str())).map(|()| Unit),
        ("move_file", Some(Text(to))) => relocate(path, Path::new(to.as_str())).map(|()| Unit),
        ("overwrite_text", Some(Text(body))) => overwrite(path, body.as_bytes()).map(|()| Unit),
        ("read_bytes", _) => at(path, fs::read(path)).map(|all| bits::of_bytes(&all)),
        ("write_bytes", Some(Value::Array(all))) => {
            let all = bits::bytes_of(all)?;
            let file = fs::File::create_new(path);
            at(path, file.and_then(|mut f| f.write_all(&all))).map(|()| Unit)
        }
        ("overwrite_bytes", Some(Value::Array(all))) => {
            overwrite(path, &bits::bytes_of(all)?).map(|()| Unit)
        }
        _ => return Err(format!("invalid arguments for {name}")),
    };
    done.map_err(|(path, why)| format!("{name}: {}: {why}", path.display()))
}
