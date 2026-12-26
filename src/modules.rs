use super::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
pub fn load(path: &str) -> R<Block> {
    load_buffer(Path::new(path), None).map_err(|e| as_given(path, e))
}
/// Names the main file in an error the way it was given, not by its full path.
fn as_given(path: &str, e: String) -> String {
    match Path::new(path).canonicalize() {
        Ok(full) => e.replace(&format!("{}:", full.display()), &format!("{path}:")),
        Err(_) => e,
    }
}
/// The program's files as (display name, source) in the order `load` expands them:
/// each module comes after the modules it imports, and the main file is last.
/// Display names are relative to the main file's directory, so no build-machine path leaks.
pub fn sources(path: &str) -> R<Vec<(String, String)>> {
    all_sources(Path::new(path)).map_err(|e| as_given(path, e))
}
fn all_sources(path: &Path) -> R<Vec<(String, String)>> {
    let file = path
        .canonicalize()
        .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?;
    let graph = project::Graph::load(&file)?;
    let mut files = vec![];
    whole(&graph, &file, None, Some(&mut files))?;
    let base = file.parent().ok_or("invalid source path")?;
    Ok(files
        .into_iter()
        .map(|(p, src)| (relative(&p, base), src))
        .collect())
}
// A path written from `base` with `/` separators, using `..` for files outside it.
// With no root in common (another drive, say), the name keeps only the last few
// directories under `deps/`, so no drive, root or machine-specific path leaks in.
fn relative(path: &Path, base: &Path) -> String {
    use std::path::Component::Normal;
    let text = |c: &std::path::Component| c.as_os_str().to_string_lossy().into_owned();
    let (p, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        let normal: Vec<_> = p.iter().filter(|c| matches!(c, Normal(_))).collect();
        let tail = normal[normal.len().saturating_sub(3)..]
            .iter()
            .map(|c| text(c));
        return std::iter::once("deps".to_string())
            .chain(tail)
            .collect::<Vec<_>>()
            .join("/");
    }
    let up = std::iter::repeat_n("..".to_string(), b.len() - common);
    up.chain(p[common..].iter().map(text))
        .collect::<Vec<_>>()
        .join("/")
}
pub fn load_buffer(path: &Path, buffer: Option<&str>) -> R<Block> {
    let file = if buffer.is_some() && !path.exists() {
        path.to_path_buf()
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?
    };
    let graph = project::Graph::load(&file)?;
    load_in(&graph, &file, buffer)
}
pub fn load_in(graph: &project::Graph, file: &Path, buffer: Option<&str>) -> R<Block> {
    whole(graph, file, buffer, None)
}
fn whole(
    graph: &project::Graph,
    file: &Path,
    buffer: Option<&str>,
    files: Option<&mut Vec<(PathBuf, String)>>,
) -> R<Block> {
    let mut out = Out::default();
    let (stack, loaded) = (&mut vec![], &mut HashSet::new());
    expand(graph, file, stack, loaded, &mut out, buffer, files)?;
    arguments::settle(&mut out.block, &|_| None).map_err(|e| format!("{}: {e}", file.display()))?;
    graph.check(&out.block, &out.owners)?;
    Ok(out.block)
}
#[derive(Default)]
struct Out {
    block: Block,
    /// The package of each statement.
    owners: Vec<Option<PathBuf>>,
}
fn expand(
    graph: &project::Graph,
    path: &Path,
    stack: &mut Vec<PathBuf>,
    loaded: &mut HashSet<PathBuf>,
    out: &mut Out,
    buffer: Option<&str>,
    mut files: Option<&mut Vec<(PathBuf, String)>>,
) -> R<()> {
    let file = if buffer.is_some() {
        path.to_path_buf()
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?
    };
    if loaded.contains(&file) {
        return Ok(());
    }
    if stack.contains(&file) || stack.len() >= 64 {
        return Err(format!("cyclic or too deep import: {}", file.display()));
    }
    let src = match buffer {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => graph.source(&file)?,
    };
    stack.push(file.clone());
    let owner = graph.package(&file).map(Path::to_path_buf);
    // Statements this file has added so far; see the import check below.
    let mut own = 0;
    let parsed = if stack.len() > 1 {
        module_block(
            relative(&file, stack[0].parent().ok_or("invalid source path")?),
            &src,
        )?
    } else {
        parse(&src).map_err(|e| format!("{}: {e}", file.display()))?
    };
    for (line, stmt) in parsed {
        match stmt {
            Stmt::Import(n) => {
                let module = graph.module(&file, &n).map_err(|e| {
                    let here = file.display();
                    match e.strip_prefix(&format!("{here}: ")) {
                        Some(e) => format!("{here}: line {line}: {e}"),
                        None => format!("line {line}: {e}"),
                    }
                })?;
                if module == file {
                    return Err(format!(
                        "{}:{line}: cyclic import '{n}' resolves to this file. Rename the file to avoid shadowing the module",
                        file.display()
                    ));
                }
                let before = out.block.len();
                expand(
                    graph,
                    &module,
                    stack,
                    loaded,
                    out,
                    None,
                    files.as_deref_mut(),
                )?;
                // A built program stores whole files, one after another. That only matches
                // this expansion order when a file's new imports come before its statements.
                if files.is_some() && own > 0 && out.block.len() > before {
                    return Err(format!(
                        "{}:{line}: move 'import {n}' above the other statements to build this program",
                        file.display()
                    ));
                }
            }
            Stmt::Def(..) | Stmt::Struct(..) => {
                own += 1;
                out.owners.push(owner.clone());
                out.block.push((line, stmt))
            }
            _ if stack.len() > 1 => {
                return Err(format!(
                    "{}:{line}: modules accept definitions and imports only",
                    file.display()
                ));
            }
            _ => {
                own += 1;
                out.owners.push(owner.clone());
                out.block.push((line, stmt))
            }
        }
    }
    stack.pop();
    if let Some(files) = files {
        files.push((file.clone(), src.into_owned()));
    }
    loaded.insert(file);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_names() {
        let base = Path::new("/home/u/app");
        assert_eq!(
            relative(Path::new("/home/u/app/main.tai"), base),
            "main.tai"
        );
        assert_eq!(
            relative(Path::new("/home/u/app/lib/a.tai"), base),
            "lib/a.tai"
        );
        assert_eq!(
            relative(Path::new("/home/u/dep/src/lib.tai"), base),
            "../dep/src/lib.tai"
        );
        // Nothing in common (another drive or root): no root or prefix leaks into the name.
        assert_eq!(
            relative(Path::new("cache/x/mathlib/src/lib.tai"), base),
            "deps/mathlib/src/lib.tai"
        );
        assert_eq!(
            relative(Path::new("/opt/lib.tai"), Path::new("rel/app")),
            "deps/opt/lib.tai"
        );
    }
    #[cfg(windows)]
    #[test]
    fn relative_names_across_drives() {
        let base = Path::new(r"C:\Users\u\app");
        assert_eq!(
            relative(Path::new(r"D:\cache\mathlib\src\lib.tai"), base),
            "deps/mathlib/src/lib.tai"
        );
    }
}
