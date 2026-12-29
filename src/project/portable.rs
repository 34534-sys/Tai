// Portable projects contain local sources only. The exporter never runs an
// install hook, reads a repository credential or writes back to a package.
use super::*;
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn tree(root: &Path) -> R<()> {
    let g = Graph::verified(root, false, Purpose::Inspect)?;
    let mut out = format!("{} {}\n", g.names[&g.root], g.root_version);
    draw(&g, &g.root, "", &mut BTreeSet::new(), &mut out);
    print!("{out}");
    Ok(())
}
fn draw(g: &Graph, dir: &Path, prefix: &str, seen: &mut BTreeSet<String>, out: &mut String) {
    let deps = &g.edges[dir];
    for (i, (name, child)) in deps.iter().enumerate() {
        let last = i + 1 == deps.len();
        let branch = if last { "└──" } else { "├──" };
        let version = g.pins[name].split_whitespace().next().unwrap();
        let first = seen.insert(name.clone());
        let marker = if first { "" } else { " (*)" };
        let may = g.grants.words(child).filter(|_| first);
        let may = may.map_or(String::new(), |may| format!(" [{may}]"));
        writeln!(out, "{prefix}{branch} {name} {version}{marker}{may}").unwrap();
        if first {
            let indent = if last { "    " } else { "│   " };
            draw(g, child, &format!("{prefix}{indent}"), seen, out);
        }
    }
}

// Staging files are disposable. Unlike edits to the original lockfile,
// exporting a snapshot need not issue one disk sync for each copied file.
fn stage_file(dst: &Path) -> R<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .map_err(|e| err(dst, reason(&e)))
}
fn stage_text(dst: &Path, text: &str) -> R<()> {
    stage_file(dst)?
        .write_all(text.as_bytes())
        .map_err(|e| err(dst, reason(&e)))
}
fn copy_file(src: &Path, dst: &Path) -> R<()> {
    if src.is_symlink() || !src.is_file() {
        return Err(err(src, "expected regular file, no symlinks"));
    }
    let mut input = fs::File::open(src).map_err(|e| err(src, reason(&e)))?;
    std::io::copy(&mut input, &mut stage_file(dst)?)
        .map(drop)
        .map_err(|e| err(dst, reason(&e)))
}
fn mkdir(path: &Path) -> R<()> {
    fs::create_dir(path).map_err(|e| err(path, reason(&e)))
}
fn copy_sources(src: &Path, dst: &Path, depth: usize) -> R<()> {
    if depth >= 64 || src.is_symlink() {
        return Err(err(src, "linked or too deeply nested source directory"));
    }
    mkdir(dst)?;
    for entry in fs::read_dir(src).map_err(|e| err(src, reason(&e)))? {
        let item = entry.map_err(|e| err(src, reason(&e)))?;
        let path = item.path();
        let to = dst.join(item.file_name());
        let ty = item.file_type().map_err(|e| err(&path, reason(&e)))?;
        if ty.is_symlink() {
            return Err(err(&path, "source symlink not supported"));
        }
        if ty.is_dir() {
            copy_sources(&path, &to, depth + 1)?
        } else if matches!(
            path.extension().and_then(|x| x.to_str()),
            Some("tai" | "nora")
        ) {
            copy_file(&path, &to)?
        }
    }
    Ok(())
}
fn notices(src: &Path, dst: &Path) -> R<()> {
    for name in [
        "LICENSE",
        "LICENSE.md",
        "LICENSE.txt",
        "NOTICE",
        "NOTICE.md",
        "NOTICE.txt",
        "COPYING",
        "COPYING.txt",
        "README.md",
    ] {
        let path = src.join(name);
        if path.try_exists().map_err(|e| err(&path, reason(&e)))? {
            copy_file(&path, &dst.join(name))?
        }
    }
    Ok(())
}
/// Only what a package needs, without what else is in its repository.
pub(super) fn take(from: &Path, to: &Path) -> R<()> {
    mkdir(to)?;
    copy_file(&from.join("tai.toml"), &to.join("tai.toml"))?;
    copy_sources(&from.join("src"), &to.join("src"), 0)?;
    notices(from, to)
}
fn collect<'a>(g: &'a Graph, path: &Path, names: &mut BTreeSet<&'a str>) {
    for (name, child) in &g.edges[path] {
        if names.insert(name.as_str()) {
            collect(g, child, names)
        }
    }
}
fn snapshot(g: &mut Graph, stage: &Path) -> R<()> {
    let vendor = stage.join("vendor");
    mkdir(&vendor)?;
    copy_sources(&g.root.join("src"), &stage.join("src"), 0)?;
    let tests = g.root.join("tests");
    if tests.try_exists().map_err(|e| err(&tests, reason(&e)))? || tests.is_symlink() {
        copy_sources(&tests, &stage.join("tests"), 0)?;
    }
    stage_text(&stage.join(".gitignore"), "/build/\n")?;
    // Use the same in-memory dependency files and manifests that passed
    // verification, including when a package was referenced by several parents.
    for (path, mut doc) in std::mem::take(&mut g.manifests) {
        let root = path == g.root;
        let dest = if root {
            stage.to_path_buf()
        } else {
            let dir = vendor.join(&g.names[&path]);
            mkdir(&dir)?;
            mkdir(&dir.join("src"))?;
            dir
        };
        if let Some(table) = doc
            .get_mut("dependencies")
            .and_then(|v| v.as_table_like_mut())
        {
            for name in g.edges[&path].keys() {
                let relative = if root {
                    format!("vendor/{name}")
                } else {
                    format!("../{name}")
                };
                // What the package may do stays with it.
                match table.get_mut(name).and_then(|x| x.as_table_like_mut()) {
                    Some(table) => {
                        // One from Git has no permissions unless this says so.
                        if table.remove("git").is_some() {
                            table.remove("tag");
                            if !table.contains_key("permissions") {
                                table.insert("permissions", value(toml_edit::Array::new()));
                            }
                        }
                        table.insert("path", value(relative))
                    }
                    None => table.insert(name, value(relative)),
                };
            }
        }
        stage_text(&dest.join("tai.toml"), &doc.to_string())?;
        notices(&path, &dest)?;
    }
    for (file, content) in std::mem::take(&mut g.sources) {
        let owner = file.parent().unwrap().parent().unwrap();
        let dst = vendor
            .join(&g.names[owner])
            .join("src")
            .join(file.file_name().unwrap());
        stage_text(&dst, &content)?;
    }
    // Relative paths are part of a package pin. Resolve once after relocation
    // and derive each library's lock from its reachable subset of that graph.
    let relocated = Graph::resolve(stage, &Manifest::load(stage)?)?;
    stage_text(&stage.join("tai.lock"), &relocated.lock())?;
    for path in relocated.edges.keys().filter(|p| p.as_path() != stage) {
        let mut names = BTreeSet::new();
        collect(&relocated, path, &mut names);
        let mut lock = HEADER.to_owned();
        for n in names {
            writeln!(lock, "{n} {}", relocated.pins[n]).unwrap()
        }
        stage_text(&path.join("tai.lock"), &lock)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn publish(from: &Path, to: &Path) -> R<()> {
    use std::ffi::{CString, c_char};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
    }
    const RENAME_EXCL: u32 = 4;
    let src = CString::new(from.as_os_str().as_bytes()).map_err(|_| "invalid stage path")?;
    let dst = CString::new(to.as_os_str().as_bytes()).map_err(|_| "invalid output path")?;
    // SAFETY: both paths are NUL-terminated and valid for this synchronous call.
    if unsafe { renamex_np(src.as_ptr(), dst.as_ptr(), RENAME_EXCL) } != 0 {
        return Err(err(to, std::io::Error::last_os_error()));
    }
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn publish(from: &Path, to: &Path) -> R<()> {
    mkdir(to)?;
    for entry in fs::read_dir(from).map_err(|e| err(from, reason(&e)))? {
        let entry = entry.map_err(|e| err(from, reason(&e)))?;
        fs::rename(entry.path(), to.join(entry.file_name())).map_err(|e| err(to, reason(&e)))?;
    }
    Ok(())
}

pub(super) fn export(root: &Path, output: Option<&Path>) -> R<()> {
    // The folder is compared with the whole name of the new one below, which on Windows starts
    // with `\\?\`.
    let root = &canonical(root)?;
    let mut g = Graph::verified(root, true, Purpose::Export)?;
    let dst = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.join("portable"));
    let absolute = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join(dst);
    let parent = canonical(absolute.parent().ok_or("expected a new output directory")?)?;
    let dest = parent.join(absolute.file_name().ok_or("invalid output directory")?);
    if dest.try_exists().map_err(|e| err(&dest, reason(&e)))? || dest.is_symlink() {
        return Err(err(&dest, "already exists, choose a new directory"));
    }
    if parent.starts_with(root.join("tests"))
        || g.edges.keys().any(|p| parent.starts_with(p.join("src")))
    {
        return Err(err(&dest, "output must be outside source and test folders"));
    }
    let temp = parent.join(format!(".tai-vendor-{}", std::process::id()));
    if temp == dest {
        return Err("reserved staging name".into());
    }
    mkdir(&temp)?;
    let result = snapshot(&mut g, &temp).and_then(|_| publish(&temp, &dest));
    if result.is_err() || !cfg!(target_os = "macos") {
        let _ = fs::remove_dir_all(&temp);
    }
    result?;
    println!(
        "exported {} {} to {}",
        g.pins.len(),
        g.kind(),
        dest.display()
    );
    Ok(())
}
