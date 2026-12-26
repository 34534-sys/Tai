use super::*;
use std::{
    collections::HashMap,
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
pub fn sources(path: &str) -> R<Sources> {
    all_sources(Path::new(path)).map_err(|e| as_given(path, e))
}
/// Names with texts, and what the files import.
pub type Sources = (Vec<(String, String)>, Vec<names::File>);
fn all_sources(path: &Path) -> R<Sources> {
    let file = path
        .canonicalize()
        .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?;
    let graph = project::Graph::load(&file)?;
    let mut files = vec![];
    let out = whole(&graph, &file, None, Some(&mut files))?;
    let base = file.parent().ok_or("invalid source path")?;
    let files = files.into_iter();
    let files = files.map(|(p, src)| (relative(&p, base), src)).collect();
    // The files are numbered in the order they began, and stored in the order they ended.
    let place = |at: usize| out.done.iter().position(|x| *x == at).expect("it ended");
    let imports = out.done.iter().map(|&at| {
        let mut file = out.files[at].clone();
        file.imports.iter_mut().for_each(|x| x.1 = place(x.1));
        file
    });
    Ok((files, imports.collect()))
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
    Ok(whole(graph, file, buffer, None)?.block)
}
fn whole(
    graph: &project::Graph,
    file: &Path,
    buffer: Option<&str>,
    files: Option<&mut Vec<(PathBuf, String)>>,
) -> R<Out> {
    let mut out = Out::default();
    let (stack, loaded) = (&mut vec![], &mut HashMap::new());
    expand(graph, file, stack, loaded, &mut out, buffer, files)?;
    names::settle(&mut out.block, &out.files, &out.places)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    arguments::settle(&mut out.block, &|_| None).map_err(|e| format!("{}: {e}", file.display()))?;
    graph.check(&out.block, &out.owners)?;
    Ok(out)
}
#[derive(Default)]
struct Out {
    block: Block,
    /// The package of each statement.
    owners: Vec<Option<PathBuf>>,
    /// The file of each statement.
    places: Vec<usize>,
    files: Vec<names::File>,
    /// The files in the order they ended.
    done: Vec<usize>,
}
impl Out {
    fn push(&mut self, line: usize, s: Stmt, at: usize, owner: &Option<PathBuf>) {
        self.owners.push(owner.clone());
        self.places.push(at);
        self.block.push((line, s))
    }
}
fn expand(
    graph: &project::Graph,
    path: &Path,
    stack: &mut Vec<PathBuf>,
    loaded: &mut HashMap<PathBuf, usize>,
    out: &mut Out,
    buffer: Option<&str>,
    mut files: Option<&mut Vec<(PathBuf, String)>>,
) -> R<usize> {
    let file = if buffer.is_some() {
        path.to_path_buf()
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?
    };
    if let Some(at) = loaded.get(&file) {
        return Ok(*at);
    }
    if stack.contains(&file) || stack.len() >= 64 {
        return Err(format!("cyclic or too deep import: {}", file.display()));
    }
    let src = match buffer {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => graph.source(&file)?,
    };
    stack.push(file.clone());
    let at = out.files.len();
    out.files.push(names::File::default());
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
                let there = expand(
                    graph,
                    &module,
                    stack,
                    loaded,
                    out,
                    None,
                    files.as_deref_mut(),
                )?;
                if out.files[there].name.is_empty() {
                    out.files[there].name = n.clone()
                }
                if !out.files[at].imports.iter().any(|x| x.0 == n) {
                    out.files[at].imports.push((n.clone(), there))
                }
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
                out.push(line, stmt, at, &owner)
            }
            _ if stack.len() > 1 => {
                return Err(format!(
                    "{}:{line}: modules accept definitions and imports only",
                    file.display()
                ));
            }
            _ => {
                own += 1;
                out.push(line, stmt, at, &owner)
            }
        }
    }
    stack.pop();
    if let Some(files) = files {
        files.push((file.clone(), src.into_owned()));
    }
    loaded.insert(file, at);
    out.done.push(at);
    Ok(at)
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
