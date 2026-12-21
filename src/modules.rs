use super::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
pub fn load(path: &str) -> R<Block> {
    load_buffer(Path::new(path), None)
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
                expand(graph, &module, stack, loaded, out, None)?;
            }
            Stmt::Def(..) | Stmt::Struct(..) => out.push((line, stmt)),
            _ if stack.len() > 1 => {
                return Err(format!(
                    "{}:{line}: modules accept definitions and imports only",
                    file.display()
                ));
            }
            _ => out.push((line, stmt)),
        }
    }
    stack.pop();
    loaded.insert(file);
    Ok(())
}
