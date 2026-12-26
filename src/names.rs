// Names of modules. All files of a program become one, in which every name is there once. A
// name that more than one file defines gets that of its module in front, `square.area`, and all
// uses of it change with it. Nothing after this knows of modules.
use super::*;
use quick::{HashMap, HashSet};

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
    /// The cases of every `enum` with that name.
    cases: HashMap<String, Vec<Case>>,
    /// No name changes and there are no cases, so only a name with a dot has to be looked up.
    plain: bool,
}
type Fields = [(Rc<str>, String)];
/// A case of an `enum`, which is a struct.
#[derive(Clone)]
struct Case {
    file: usize,
    /// Its `enum` in that file.
    of: String,
    whole: Rc<str>,
    fields: Vec<Rc<str>>,
}
/// The same for one file, which goes on after others that made some structs.
pub fn alone<'a>(b: &mut Block, old: impl Iterator<Item = (&'a str, &'a Fields)>) -> R<()> {
    let mut old: Vec<_> = old.collect();
    old.sort_by_key(|x| x.0);
    for (line, s) in b.iter() {
        if let Stmt::Struct(n, _) = s
            && let Some((of, _)) = parser::case_of(n)
            && old
                .iter()
                .any(|x| parser::case_of(x.0).is_some_and(|x| x.0 == of))
        {
            return Err(at_line(line, format!("duplicate enum '{of}'")));
        }
    }
    let count = b.len();
    let old = old.into_iter().filter(|x| parser::case_of(x.0).is_some());
    b.extend(old.map(|(n, fields)| (0, Stmt::Struct(n.to_owned(), fields.to_vec()))));
    let done = settle(b, &[File::default()], &vec![0; b.len()]);
    b.truncate(count);
    done
}
/// A program that is only this text, ready for the checker.
pub fn one_file(src: &str) -> R<Block> {
    let mut block = parse(src)?;
    alone(&mut block, std::iter::empty())?;
    arguments::settle(&mut block, &|_| None)?;
    Ok(block)
}
/// Gives every name of the program its place. `owners` has the file of each statement.
pub fn settle(b: &mut Block, files: &[File], owners: &[usize]) -> R<()> {
    let mut known: HashMap<String, Vec<(usize, Rc<str>)>> = HashMap::default();
    let mut enums = HashSet::default();
    for ((line, s), &at) in b.iter().zip(owners) {
        if let Stmt::Def(n, _) | Stmt::Struct(n, _) = s
            && !n.contains('#')
        {
            let of = parser::case_of(n).map(|x| x.0);
            let first = of.is_some_and(|of| enums.insert((at, of)));
            let n = of.unwrap_or(n);
            let all = known.entry(n.to_owned()).or_default();
            if enums.contains(&(at, n)) && (of.is_none() || first && all.iter().any(|x| x.0 == at))
            {
                return Err(at_line(line, format!("duplicate name '{n}'")));
            }
            // Twice in one file is a mistake that is found later.
            if all.iter().all(|x| x.0 != at) {
                all.push((at, shared(n)))
            }
        }
    }
    let mut taken = HashSet::default();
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
    let mut cases: HashMap<String, Vec<Case>> = HashMap::default();
    for ((_, s), &at) in b.iter().zip(owners) {
        if let Stmt::Struct(n, fields) = s
            && let Some((of, case)) = parser::case_of(n)
        {
            let whole = known[of].iter().find(|x| x.0 == at).map(|x| &x.1);
            let whole = format!("{}::{case}", whole.expect("seen before"));
            cases.entry(case.to_owned()).or_default().push(Case {
                file: at,
                of: of.to_owned(),
                whole: shared(&whole),
                fields: fields.iter().map(|f| f.0.clone()).collect(),
            })
        }
    }
    let same = |(n, all): (&String, &Vec<(usize, Rc<str>)>)| all.len() == 1 && *all[0].1 == **n;
    let names = Names {
        files,
        plain: cases.is_empty() && known.iter().all(same),
        known,
        cases,
    };
    // Most programs are one file without a `match`, and then nothing in them has to change.
    let alone = files.iter().all(|f| f.imports.is_empty())
        && !b.iter().any(|(_, s)| matches!(s, Stmt::Import(_)));
    let asks = |n: &str| {
        use parser::{AS_CASE, IS_CASE, MISSED, PART};
        n.contains('.') || matches!(n, AS_CASE | IS_CASE | MISSED | PART)
    };
    if names.plain && alone && !parser::may_have_any(asks) {
        return Ok(());
    }
    for ((line, s), &at) in b.iter_mut().zip(owners) {
        names.statement(at, line, s)?
    }
    Ok(())
}
impl Names<'_> {
    fn stays(&self, n: &str) -> bool {
        self.plain && !n.contains('.')
    }
    fn defined(&self, at: usize, n: &str) -> Option<&Rc<str>> {
        let all = self.known.get(n)?;
        all.iter().find(|x| x.0 == at).map(|x| &x.1)
    }
    fn module(&self, at: usize, n: &str) -> Option<usize> {
        let found = self.files[at].imports.iter().find(|x| x.0 == n);
        found.map(|x| x.1)
    }
    /// The case of an `enum` that a name in this file means. None: it is no case.
    fn case(&self, at: usize, n: &str) -> R<Option<&Case>> {
        let Some((before, case)) = n.rsplit_once('.') else {
            let Some(all) = self.cases.get(n) else {
                return Ok(None);
            };
            if let [only] = &all[..] {
                return Ok(Some(only));
            }
            let own = all.iter().filter(|x| x.file == at).collect::<Vec<_>>();
            let near = || {
                let near = all.iter().filter(|x| self.imported(at, x.file).is_some());
                near.collect()
            };
            let near = if own.is_empty() { near() } else { own };
            return match &near[..] {
                [one] => Ok(Some(one)),
                near => {
                    let all: Vec<_> = if near.is_empty() {
                        all.iter().collect()
                    } else {
                        near.to_vec()
                    };
                    let whole = |x: &&Case| match self.imported(at, x.file) {
                        Some(module) => format!("{module}.{}", x.of),
                        None => x.of.clone(),
                    };
                    let whole: Vec<_> = all.iter().map(whole).collect();
                    Err(format!(
                        "'{n}' is in {}, write {}.{n}",
                        whole.join(" and "),
                        whole[0]
                    ))
                }
            };
        };
        let of = match before.split_once('.') {
            Some((module, of)) => self.module(at, module).and_then(|at| self.defined(at, of)),
            None => match self.module(at, before) {
                // A module may give its cases without the name of the `enum`.
                Some(file) => {
                    let all = self.cases.get(case).into_iter().flatten();
                    let all: Vec<_> = all.filter(|x| x.file == file).collect();
                    return match all[..] {
                        [] => Ok(None),
                        [one] => Ok(Some(one)),
                        [one, ..] => Err(format!("write {before}.{}.{case}", one.of)),
                    };
                }
                None => self.find(at, before)?.and_then(|n| {
                    let mut all = self.known.values().flatten().map(|x| &x.1);
                    all.find(|x| **x == n)
                }),
            },
        };
        let Some(of) = of else { return Ok(None) };
        let is = |x: &&Case| parser::case_of(&x.whole).is_some_and(|x| x.0 == &**of);
        if let Some(x) = self.cases.get(case).into_iter().flatten().find(is) {
            return Ok(Some(x));
        }
        let all = self.cases.values().flatten().filter(is);
        let all = all.filter_map(|x| Some(parser::case_of(&x.whole)?.1));
        let mut all: Vec<_> = all.collect();
        all.sort_unstable();
        if all.is_empty() {
            return Ok(None);
        }
        Err(format!(
            "{before} has no case '{case}', it has {}",
            all.join(", ")
        ))
    }
    /// What this file calls another one.
    fn imported(&self, at: usize, file: usize) -> Option<&str> {
        let found = self.files[at].imports.iter().find(|x| x.1 == file);
        found.map(|x| x.0.as_str())
    }
    /// The same, for a place where nothing else can be.
    fn sure_case(&self, at: usize, e: &Expr) -> R<&Case> {
        let Expr::Fn(n, _) = e else {
            unreachable!("the parser puts the name here")
        };
        self.case(at, n)?
            .ok_or_else(|| format!("'{}' is no case of an enum", &**n))
    }
    /// What a name in this file means. None: it stays as it is.
    fn find(&self, at: usize, n: &str) -> R<Option<Rc<str>>> {
        if let Some((module, name)) = n.split_once('.') {
            let file = self.module(at, module).ok_or_else(|| unknown(module))?;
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
    /// Whether the name is a case and nothing in this file has the same one.
    fn value(&self, at: usize, n: &str) -> R<Option<&Case>> {
        if self.stays(n) || self.defined(at, n).is_some() {
            return Ok(None);
        }
        self.case(at, n)
    }
    fn word(&self, at: usize, n: &mut Word) -> R<()> {
        if !self.stays(n)
            && let Some(new) = self.find(at, n)?
            && *new != **n
        {
            *n = Word::from(&*new)
        }
        Ok(())
    }
    /// `Item`, or `Array<Item>` and `Dict<Item>`.
    fn ty(&self, at: usize, ty: &mut String) -> R<()> {
        if self.stays(ty) {
            return Ok(());
        }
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
                if let Some((of, case)) = parser::case_of(n) {
                    if let Some(new) = self.defined(at, of) {
                        *n = format!("{new}::{case}")
                    }
                } else if let Some(new) = self.defined(at, n) {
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
            Stmt::Bind(_, _, ty, Expr::Call(n, args)) if n == parser::AS_CASE => {
                *ty = (*self.sure_case(at, &args[1])?.whole).to_owned();
                let value = args.swap_remove(0);
                let Stmt::Bind(.., x) = s else { unreachable!() };
                *x = value;
                Ok(())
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
                if let Some(case) = self.value(at, n)? {
                    let n = Word::from(&*case.whole);
                    *e = match case.fields.is_empty() {
                        true => Call(n, vec![]),
                        false => Fn(n, vec![]),
                    };
                    return Ok(());
                }
                let of = |x: &&Case| x.of == **n && x.file == at;
                let mut cases = self.cases.values().flatten().filter(of);
                if let Some(first) = cases.next() {
                    let least = cases.fold(first, |a, b| if a.whole < b.whole { a } else { b });
                    return Err(format!(
                        "{n} is an enum, write one of its cases, such as {n}.{}",
                        called(&least.whole)
                    ));
                }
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
            Call(n, args) if matches!(&**n, parser::IS_CASE | parser::PART | parser::MISSED) => {
                let text = |s: &str| Lit(Value::String(s.into()));
                if n == parser::MISSED {
                    for x in &mut args[1..] {
                        *x = text(&self.sure_case(at, x)?.whole)
                    }
                    return Ok(());
                }
                let case = self.sure_case(at, &args[1])?;
                let Some(Lit(Value::Int(count))) = args.pop() else {
                    unreachable!("the parser puts a number here")
                };
                args[1] = if n == parser::IS_CASE {
                    if count >= 0 && count as usize != case.fields.len() {
                        let shown = called(&case.whole);
                        return Err(match case.fields.len() {
                            0 => format!("{shown} has no values, write only its name"),
                            _ => format!(
                                "{shown} has {}, not {count} values",
                                case.fields.join(", ")
                            ),
                        });
                    }
                    text(&case.whole)
                } else {
                    // Too many are reported at the test, which is there after this.
                    text(case.fields.get(count as usize).map_or("", |k| &**k))
                };
                Ok(())
            }
            Call(n, args) => {
                if let Some(case) = self.value(at, n)? {
                    *n = Word::from(&*case.whole);
                    return all(args);
                }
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
