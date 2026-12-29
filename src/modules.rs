use super::*;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
pub fn load(path: &str) -> R<Block> {
    Ok(open(path)?.block)
}
/// The same, ready for the checker.
pub fn open(path: &str) -> R<Program> {
    load_buffer(Path::new(path), None).map_err(|e| as_given(path, e))
}
/// A program from all of its files.
pub struct Program {
    pub block: Block,
    /// Of the front end in Tai, if that one read it.
    settled: Option<front::Settled>,
}
impl Program {
    /// A program that is only this text.
    pub fn one_file(src: &str) -> R<Self> {
        if front::wanted() {
            let (block, settled) = front::one_file(src)?;
            let settled = Some(settled);
            return Ok(Self { block, settled });
        }
        let block = names::one_file(src)?;
        let settled = None;
        Ok(Self { block, settled })
    }
    /// See `check::notes`.
    pub fn notes(&self, strict: bool) -> R<Vec<String>> {
        match &self.settled {
            Some(x) => x.notes(strict),
            None => check::notes(&self.block, strict),
        }
    }
}
/// Names the main file in an error the way it was given, not by its full path.
fn as_given(path: &str, e: String) -> String {
    match Path::new(path).canonicalize() {
        Ok(full) => [full.display().to_string(), project::shown(&full)]
            .iter()
            .fold(e, |e, full| {
                e.replace(&format!("{full}:"), &format!("{path}:"))
            }),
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
    let out = whole(&graph, &file, None, Some(&mut files), None)?;
    placed(&file, files, &out)
}
/// Names the files without a folder of this computer, and gives the imports their order.
fn placed(file: &Path, files: Vec<(PathBuf, String)>, out: &Out) -> R<Sources> {
    let base = file.parent().ok_or("invalid source path")?;
    let files = files.into_iter();
    let files = files.map(|(p, src)| {
        let name = relative(&p, base);
        match out.apart.get(&p) {
            Some(package) => (embed::stand_in(package, &name), src),
            None => (name, src),
        }
    });
    let files = files.collect();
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
/// The packages of a program that run in processes of their own, with all that those need.
/// `here`: for this computer, where the permissions name whole folders.
pub fn separated(path: &str, block: &Block, here: bool) -> R<Vec<separate::Package>> {
    if !separate::needed(block) {
        return Ok(vec![]);
    }
    let file = Path::new(path).canonicalize();
    let file = file.map_err(|e| format!("{path}: {}", reason(&e)))?;
    let graph = project::Graph::load(&file)?;
    let one = |(dir, name): (&Path, &str)| {
        let mut files = vec![];
        // A program next to the package that is there only here.
        let main = dir.join("src").join("(process).tai");
        let text = Some("import lib\n");
        let out = whole(&graph, &main, text, Some(&mut files), Some(dir))?;
        if compiler::calls(&out.block, &["input"]) {
            return Err(format!(
                "separate package {name} cannot use input, it has no keyboard"
            ));
        }
        let rules = graph.rules_of(dir, here)?;
        check::notes(&out.block, true)?;
        let options = embed::Options::default();
        let files = embed::with_rules(options, Some(rules), placed(&file, files, &out)?);
        let name = name.to_owned();
        Ok(separate::Package { name, files })
    };
    graph.apart().map(one).collect()
}
pub fn load_buffer(path: &Path, buffer: Option<&str>) -> R<Program> {
    let file = if buffer.is_some() && !path.exists() {
        // The files next to it have the whole name of the folder.
        let folder = path.parent().and_then(|x| x.canonicalize().ok());
        match (folder, path.file_name()) {
            (Some(folder), Some(name)) => folder.join(name),
            _ => path.to_path_buf(),
        }
    } else {
        path.canonicalize()
            .map_err(|e| format!("{}: {}", path.display(), reason(&e)))?
    };
    let graph = project::Graph::load(&file)?;
    load_in(&graph, &file, buffer)
}
pub fn load_in(graph: &project::Graph, file: &Path, buffer: Option<&str>) -> R<Program> {
    let Out { block, settled, .. } = whole(graph, file, buffer, None, None)?;
    Ok(Program { block, settled })
}
fn whole(
    graph: &project::Graph,
    file: &Path,
    buffer: Option<&str>,
    files: Option<&mut Vec<(PathBuf, String)>>,
    inside: Option<&Path>,
) -> R<Out> {
    let mut out = Out {
        inside: inside.map(Path::to_path_buf),
        // Stand-ins for a package in another process are made in Rust.
        steps: (front::wanted() && graph.apart().next().is_none()).then(Vec::new),
        ..Out::default()
    };
    let (stack, loaded) = (&mut vec![], &mut HashMap::new());
    expand(graph, file, stack, loaded, &mut out, buffer, files)?;
    let done = match out.steps.take() {
        Some(steps) => front::settle(steps, &mut out.block, &out.files, &out.places)
            .map(|x| out.settled = Some(x)),
        None => names::settle(&mut out.block, &out.files, &out.places)
            .and_then(|()| arguments::settle(&mut out.block, &|_| None)),
    };
    done.map_err(|e| format!("{}: {e}", file.display()))?;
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
    /// The package whose own process this is for.
    inside: Option<PathBuf>,
    /// The files that only have stand-ins here, and their packages.
    apart: HashMap<PathBuf, String>,
    /// The same statements as in `block`, if the front end in Tai reads them.
    steps: Option<Vec<Value>>,
    /// How many functions without a name it has met.
    unnamed: i64,
    settled: Option<front::Settled>,
}
impl Out {
    fn push(
        &mut self,
        line: usize,
        s: Stmt,
        step: Option<Value>,
        at: usize,
        owner: &Option<PathBuf>,
    ) {
        if let Some(all) = &mut self.steps {
            all.extend(step)
        }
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
        return Err(format!(
            "cyclic or too deep import: {}",
            project::shown(&file)
        ));
    }
    let src = match buffer {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => graph.source(&file)?,
    };
    stack.push(file.clone());
    let at = out.files.len();
    out.files.push(names::File::default());
    let owner = graph.package(&file).map(Path::to_path_buf);
    // Its functions run somewhere else.
    let apart = owner.as_ref().and_then(|x| Some((x, graph.is_apart(x)?)));
    let apart = apart.filter(|x| out.inside.as_ref() != Some(x.0));
    // Statements this file has added so far; see the import check below.
    let mut own = 0;
    let mut steps = vec![];
    let mut read = |src: &str| match out.steps {
        Some(_) => {
            let (ours, block) = front::file(src, &mut out.unnamed)?;
            steps = ours;
            Ok(block)
        }
        None => parse(src),
    };
    let parsed = if stack.len() > 1 {
        let name = relative(&file, stack[0].parent().ok_or("invalid source path")?);
        parser::module_block_of(name, &src, read)?
    } else {
        read(&src).map_err(|e| format!("{}: {e}", project::shown(&file)))?
    };
    let mut steps = steps.into_iter();
    let parsed = match apart {
        Some((_, name)) if out.inside.is_some() => {
            return Err(format!(
                "package {name} is separate, so no other separate package can use it"
            ));
        }
        Some((_, name)) => {
            out.apart.insert(file.clone(), name.to_owned());
            separate::stand_ins(name, parsed)
        }
        None => parsed,
    };
    for (line, stmt) in parsed {
        let step = steps.next();
        match stmt {
            Stmt::Import(n) => {
                let module = graph.module(&file, &n).map_err(|e| {
                    let here = project::shown(&file);
                    match e.strip_prefix(&format!("{here}: ")) {
                        Some(e) => format!("{here}: line {line}: {e}"),
                        None => format!("line {line}: {e}"),
                    }
                })?;
                if module == file {
                    return Err(format!(
                        "{}:{line}: cyclic import '{n}' resolves to this file. Rename the file to avoid shadowing the module",
                        project::shown(&file)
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
                        project::shown(&file)
                    ));
                }
            }
            Stmt::Def(..) | Stmt::Struct(..) => {
                own += 1;
                out.push(line, stmt, step, at, &owner)
            }
            _ if stack.len() > 1 => {
                return Err(format!(
                    "{}:{line}: modules accept definitions and imports only",
                    project::shown(&file)
                ));
            }
            _ => {
                own += 1;
                out.push(line, stmt, step, at, &owner)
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
