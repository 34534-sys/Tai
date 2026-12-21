use super::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
pub fn load(path: &str) -> R<Block> {
    load_buffer(Path::new(path), None)
}
/// The program's files as (display name, source) in the order `load` expands them:
/// each module comes after the modules it imports, and the main file is last.
/// Display names are relative to the main file's directory, so no build-machine path leaks.
// `tai build` collects sources; the runtime only reads them.
#[cfg_attr(not(test), allow(dead_code))]
pub fn sources(path: &str) -> R<Vec<(String, String)>> {
    let path = Path::new(path);
    let file = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let graph = project::Graph::load(&file)?;
    let mut files = vec![];
    expand(
        &graph,
        &file,
        &mut vec![],
        &mut HashSet::new(),
        &mut vec![],
        None,
        Some(&mut files),
    )?;
    let base = file.parent().ok_or("invalid source path")?;
    Ok(files
        .into_iter()
        .map(|(p, src)| (relative(&p, base), src))
        .collect())
}
// A path written from `base` with `/` separators, using `..` for files outside it.
fn relative(path: &Path, base: &Path) -> String {
    let (p, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let up = std::iter::repeat_n("..".to_string(), b.len() - common);
    let down = p[common..]
        .iter()
        .map(|c| c.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}
pub fn load_buffer(path: &Path, buffer: Option<&str>) -> R<Block> {
    let file = if buffer.is_some() && !path.exists() {
        path.to_path_buf()
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?
    };
    let graph = project::Graph::load(&file)?;
    load_in(&graph, &file, buffer)
}
pub fn load_in(graph: &project::Graph, file: &Path, buffer: Option<&str>) -> R<Block> {
    let mut block = vec![];
    expand(
        graph,
        file,
        &mut vec![],
        &mut HashSet::new(),
        &mut block,
        buffer,
        None,
    )?;
    Ok(block)
}
fn expand(
    graph: &project::Graph,
    path: &Path,
    stack: &mut Vec<PathBuf>,
    loaded: &mut HashSet<PathBuf>,
    out: &mut Block,
    buffer: Option<&str>,
    mut files: Option<&mut Vec<(PathBuf, String)>>,
) -> R<()> {
    let file = if buffer.is_some() {
        path.to_path_buf()
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?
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
    // Statements this file has added so far; see the import check below.
    let mut own = 0;
    for (line, stmt) in parse(&src).map_err(|e| format!("{}: {e}", file.display()))? {
        match stmt {
            Stmt::Import(n) => {
                let module = graph
                    .module(&file, &n)
                    .map_err(|e| format!("line {line}: {e}"))?;
                if module == file {
                    return Err(format!(
                        "{}:{line}: cyclic import '{n}' resolves to this file. Rename the file to avoid shadowing the module",
                        file.display()
                    ));
                }
                let before = out.len();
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
                if files.is_some() && own > 0 && out.len() > before {
                    return Err(format!(
                        "{}:{line}: move 'import {n}' above the other statements to build this program",
                        file.display()
                    ));
                }
            }
            Stmt::Def(..) | Stmt::Struct(..) => {
                own += 1;
                out.push((line, stmt))
            }
            _ if stack.len() > 1 => {
                return Err(format!(
                    "{}:{line}: modules accept definitions and imports only",
                    file.display()
                ));
            }
            _ => {
                own += 1;
                out.push((line, stmt))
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
