// Names of modules. All files of a program become one, in which every name is there once. A
// name that more than one file defines gets that of its module in front, `square.area`, and all
// uses of it change with it. Nothing after this knows of modules.
use super::*;
use std::collections::HashSet;

/// One file of a program.
#[derive(Default, Clone, Debug)]
pub struct File {
    /// What the first file that imports it calls it. Empty: the program itself.
    pub name: String,
    /// The files that it imports, with the names it has for them.
    pub imports: Vec<(String, usize)>,
}
/// The imports as text, for a built program: a line for each file, with its name and then the
/// names and numbers of what it imports.
pub fn written(files: &[File]) -> String {
    let line = |f: &File| {
        let all = f.imports.iter().map(|(n, at)| format!("\t{n}\t{at}"));
        format!("{}{}\n", f.name, all.collect::<String>())
    };
    files.iter().map(line).collect()
}
pub fn read(text: &str) -> R<Vec<File>> {
    let wrong = || "payload has wrong imports".to_string();
    let count = text.lines().count();
    let one = |line: &str| {
        let mut parts = line.split('\t');
        let name = parts.next().unwrap_or("").to_owned();
        let mut imports = vec![];
        while let Some(n) = parts.next() {
            let at = parts.next().and_then(|x| x.parse().ok());
            let at = at.filter(|at| *at < count).ok_or_else(wrong)?;
            imports.push((n.to_owned(), at))
        }
        Ok(File { name, imports })
    };
    text.lines().map(one).collect()
}
struct Names<'a> {
    files: &'a [File],
    /// Which files define a name, and what it is called in the whole program.
    known: HashMap<String, Vec<(usize, Rc<str>)>>,
}
/// Gives every name of the program its place. `owners` has the file of each statement.
pub fn settle(b: &mut Block, files: &[File], owners: &[usize]) -> R<()> {
    let mut known: HashMap<String, Vec<(usize, Rc<str>)>> = HashMap::new();
    for ((_, s), &at) in b.iter().zip(owners) {
        if let Stmt::Def(n, _) | Stmt::Struct(n, _) = s
            && !n.contains('#')
        {
            let all = known.entry(n.clone()).or_default();
            // Twice in one file is a mistake that is found later.
            if all.iter().all(|x| x.0 != at) {
                all.push((at, shared(n)))
            }
        }
    }
    let mut taken = HashSet::new();
    let mut several: Vec<_> = known.iter_mut().filter(|x| x.1.len() > 1).collect();
    several.sort_by(|a, b| a.0.cmp(b.0));
    for (n, all) in several {
        for (at, whole) in all {
            let module = match files[*at].name.as_str() {
                // A program that replaces a built-in function does so for itself.
                "" if !check::is_built_in(n) => continue,
                "" => "main",
                module => module,
            };
            let mut new = format!("{module}.{n}");
            let mut count = 1;
            while !taken.insert(new.clone()) {
                count += 1;
                new = format!("{module}~{count}.{n}")
            }
            *whole = shared(&new)
        }
    }
    let names = Names { files, known };
    for ((line, s), &at) in b.iter_mut().zip(owners) {
        names.statement(at, line, s)?
    }
    Ok(())
}
impl Names<'_> {
    fn defined(&self, at: usize, n: &str) -> Option<&Rc<str>> {
        let all = self.known.get(n)?;
        all.iter().find(|x| x.0 == at).map(|x| &x.1)
    }
    /// What a name in this file means. None: it stays as it is.
    fn find(&self, at: usize, n: &str) -> R<Option<Rc<str>>> {
        if let Some((module, name)) = n.split_once('.') {
            let file = self.files[at].imports.iter().find(|x| x.0 == module);
            let file = file.ok_or_else(|| unknown(module))?.1;
            return match self.defined(file, name) {
                Some(n) => Ok(Some(n.clone())),
                None => Err(self.missing(file, module, name)),
            };
        }
        let Some(all) = self.known.get(n) else {
            return Ok(None);
        };
        if let [(_, only)] = &all[..] {
            return Ok(Some(only.clone()));
        }
        if let Some(own) = self.defined(at, n) {
            return Ok(Some(own.clone()));
        }
        let imports = &self.files[at].imports;
        let near: Vec<_> = imports
            .iter()
            .filter_map(|(module, file)| Some((module, self.defined(*file, n)?)))
            .collect();
        match &near[..] {
            [(_, one)] => Ok(Some((*one).clone())),
            _ if check::is_built_in(n) => Ok(None),
            [] => {
                let modules: Vec<_> = all.iter().map(|x| &*self.files[x.0].name).collect();
                let modules = modules.into_iter().filter(|x| !x.is_empty());
                let modules: Vec<_> = modules.collect();
                Err(format!(
                    "'{n}' is in {}, import the one you want",
                    modules.join(" and ")
                ))
            }
            [(first, _), ..] => {
                let modules: Vec<_> = near.iter().map(|x| x.0.as_str()).collect();
                Err(format!(
                    "'{n}' is in {}, write {first}.{n}",
                    modules.join(" and ")
                ))
            }
        }
    }
    fn missing(&self, file: usize, module: &str, n: &str) -> String {
        let own = self.known.iter();
        let own = own
            .filter(|x| x.1.iter().any(|x| x.0 == file))
            .map(|x| &**x.0);
        let near = editor::nearest(n, own);
        let near = near.map(|x| format!(" — did you mean '{module}.{x}'?"));
        format!("module '{module}' has no '{n}'{}", near.unwrap_or_default())
    }
    fn word(&self, at: usize, n: &mut Word) -> R<()> {
        if let Some(new) = self.find(at, n)?
            && *new != **n
        {
            *n = Word::from(&*new)
        }
        Ok(())
    }
    /// `Item`, or `Array<Item>` and `Dict<Item>`.
    fn ty(&self, at: usize, ty: &mut String) -> R<()> {
        let (around, n) = match ty.split_once('<') {
            Some((around, rest)) => (Some(around), rest.trim_end_matches('>')),
            None => (None, ty.as_str()),
        };
        if n.is_empty() || check::built_in_type(n) {
            return Ok(());
        }
        if let Some(new) = self.find(at, n)? {
            *ty = match around {
                Some(around) => format!("{around}<{new}>"),
                None => (*new).to_owned(),
            }
        }
        Ok(())
    }
    fn block(&self, at: usize, b: &mut Block) -> R<()> {
        b.iter_mut()
            .try_for_each(|(line, s)| self.statement(at, line, s))
    }
    fn statement(&self, at: usize, line: &usize, s: &mut Stmt) -> R<()> {
        self.inside(at, s).map_err(|e| at_line(line, e))
    }
    fn inside(&self, at: usize, s: &mut Stmt) -> R<()> {
        match s {
            Stmt::Import(_) | Stmt::Break | Stmt::Continue => Ok(()),
            Stmt::Struct(n, fields) => {
                if let Some(new) = self.defined(at, n) {
                    *n = (**new).to_owned()
                }
                fields.iter_mut().try_for_each(|(_, ty)| self.ty(at, ty))
            }
            Stmt::Def(n, f) => {
                if let Some(new) = self.defined(at, n) {
                    *n = (**new).to_owned()
                }
                let done = f.0.iter_mut().try_for_each(|(_, ty)| self.ty(at, ty));
                let done = done.and_then(|()| self.ty(at, &mut f.1));
                let done = done.and_then(|()| f.4.iter_mut().try_for_each(|x| self.expr(at, x)));
                match done.and_then(|()| self.block(at, &mut f.2)) {
                    Err(e) => Err(f.annotate(e)),
                    done => done,
                }
            }
            Stmt::Bind(_, _, ty, x) => self.ty(at, ty).and_then(|()| self.expr(at, x)),
            Stmt::Set(_, x) | Stmt::Return(x) | Stmt::Eval(x) => self.expr(at, x),
            Stmt::If(x, a, b) => {
                self.expr(at, x)?;
                self.block(at, a)?;
                self.block(at, b)
            }
            Stmt::While(_, x, b) | Stmt::Each(_, _, x, b) => {
                self.expr(at, x)?;
                self.block(at, b)
            }
            Stmt::For(_, _, x, y, b) => {
                self.expr(at, x)?;
                self.expr(at, y)?;
                self.block(at, b)
            }
        }
    }
    fn expr(&self, at: usize, e: &mut Expr) -> R<()> {
        use Expr::*;
        let all = |all: &mut Vec<Expr>| all.iter_mut().try_for_each(|x| self.expr(at, x));
        match e {
            Lit(_) | Name(_) => Ok(()),
            Array(xs) => all(xs),
            Dict(xs) => xs.iter_mut().try_for_each(|(_, x)| self.expr(at, x)),
            Field(x, _) | Not(x) | Named(_, x) => self.expr(at, x),
            Index(a, b) | Binary(_, a, b) => {
                self.expr(at, a)?;
                self.expr(at, b)
            }
            Fn(n, taken) => {
                self.word(at, n)?;
                all(taken)
            }
            Apply(f, n, args) => {
                // Its name is that of a variable, which no module has.
                if self.known.contains_key(&**n) {
                    self.word(at, n)?
                }
                self.expr(at, f)?;
                all(args)
            }
            Call(n, args) => {
                if parser::knows_by_name(n)
                    && let Some(Name(f)) = args.last_mut()
                {
                    self.word(at, f)?
                }
                self.word(at, n)?;
                all(args)
            }
        }
    }
}
