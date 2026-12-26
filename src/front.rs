// The front end that is written in Tai, in the folder `front`. The one in Rust is what
// counts; `TAI_FRONT=tai` asks for this one, and the tests compare the two.
use super::*;
use std::cell::{Cell, RefCell};

const FILES: [(&str, &str); 13] = [
    ("letters.tai", include_str!("../front/letters.tai")),
    ("lex.tai", include_str!("../front/lex.tai")),
    ("fmt.tai", include_str!("../front/fmt.tai")),
    ("known.tai", include_str!("../front/known.tai")),
    ("tree.tai", include_str!("../front/tree.tai")),
    ("parse.tai", include_str!("../front/parse.tai")),
    ("flat.tai", include_str!("../front/flat.tai")),
    ("builtins.tai", include_str!("../front/builtins.tai")),
    ("names.tai", include_str!("../front/names.tai")),
    ("arguments.tai", include_str!("../front/arguments.tai")),
    ("types.tai", include_str!("../front/types.tai")),
    ("check.tai", include_str!("../front/check.tai")),
    ("symbols.tai", include_str!("../front/symbols.tai")),
];
thread_local! {
    static OPEN: RefCell<Option<Vm>> = const { RefCell::new(None) };
    /// The bytes that it was given to read, and whether it has machine code.
    static GIVEN: Cell<(usize, bool)> = const { Cell::new((0, false)) };
}
/// Making its machine code takes 0.6 s, which only pays after this many bytes: a program of
/// 10,000 lines, or an editor that asks again after every change.
const WORTH: usize = 350_000;
/// The machine code that the front end itself gets: none at first. `TAI_JIT` decides if it is set.
fn own_jit(given: usize) -> jit::Jit {
    if std::env::var_os("TAI_JIT").is_some() {
        return Vm::default().jit.into_inner();
    }
    // Without optimization Cranelift takes longer than all of the front end.
    let quick = given >= WORTH && !cfg!(debug_assertions);
    jit::Jit::new(if quick {
        jit::Mode::Auto
    } else {
        jit::Mode::Off
    })
}
pub fn wanted() -> bool {
    std::env::var("TAI_FRONT").is_ok_and(|x| x == "tai")
}
/// Calls one of its functions. It has its own `Vm`, so the program never meets its names.
fn call(name: &str, args: &[Value]) -> R<Value> {
    let (before, quick) = GIVEN.get();
    let new = args.iter().map(|x| match x {
        Value::String(x) => x.len(),
        _ => 0,
    });
    let given = before + new.sum::<usize>();
    GIVEN.set((given, given >= WORTH));
    OPEN.with_borrow_mut(|open| {
        if open.is_none() || quick != (given >= WORTH) {
            let files = FILES.map(|(name, src)| (name.to_owned(), src.to_owned()));
            let block = embed::block(&files)?;
            // It is the same in every program, so the tests look at it once.
            #[cfg(debug_assertions)]
            check::program(&block)?;
            let mut vm = Vm {
                jit: own_jit(given).into(),
                ..Vm::default()
            };
            vm.program(&block, false)?;
            *open = Some(vm)
        }
        let vm = open.as_mut().expect("it is open");
        vm.call_values(&Word::from(name), args)
    })
    .map_err(|e| format!("the front end in Tai: {e}"))
}
fn text(x: &str) -> Value {
    Value::String(x.into())
}
pub fn format(src: &str, indent: &str) -> R<String> {
    read(src)?;
    arrange(src, indent)
}
fn arrange(src: &str, indent: &str) -> R<String> {
    let done = call("format_program", &[text(src), text(indent)])?;
    let Value::Struct(done) = done else {
        return Err(wrong());
    };
    match (done.get("text"), done.get("error")) {
        (Some(Value::String(text)), Some(Value::String(e))) if e.is_empty() => Ok(text.to_string()),
        (_, Some(Value::String(e))) => Err(e.to_string()),
        _ => Err(wrong()),
    }
}
fn wrong() -> String {
    "the front end in Tai gave something else".into()
}
/// The same as `parser::parse`.
pub fn read(src: &str) -> R<Block> {
    let known = Value::Array(Rc::new(Vec::<Value>::new().into()));
    let done = call("parse_program", &[text(src), known])?;
    let done = Part::of(&done)?;
    match done.text("error")? {
        "" => Tree::default().block(done.all("steps")?, true),
        e => Err(e.to_owned()),
    }
}
fn list(all: impl Iterator<Item = Value>) -> Value {
    Value::Array(Rc::new(all.collect::<Vec<_>>().into()))
}
/// The statements of a file, as Tai and as Rust hold them, in the same order. `next` counts the
/// functions without a name in all files of a program.
pub fn file(src: &str, next: &mut i64) -> R<(Vec<Value>, Block)> {
    let done = call("read_file", &[text(src), Value::Int(*next)])?;
    let done = Part::of(&done)?;
    done.finished()?;
    *next = done.int("next")?;
    let steps = done.all("steps")?;
    let block = Tree::default().block(steps.clone(), true)?;
    match block.len() == steps.len() {
        true => Ok((steps, block)),
        false => Err(wrong()),
    }
}
/// A program with every name and argument in its place, for the checker in Tai.
pub struct Settled {
    steps: Vec<Value>,
    /// The module of each function that is from one.
    sources: Vec<Option<Rc<parser::ModuleSource>>>,
}
/// Gives names and arguments their places, as `names::settle` and `arguments::settle` do.
/// `block` holds the same statements as `steps`, and `owners` the file of each.
pub fn settle(
    steps: Vec<Value>,
    block: &mut Block,
    files: &[names::File],
    owners: &[usize],
) -> R<Settled> {
    let of = |s: &Stmt| match s {
        Stmt::Def(_, f) => f.3.clone(),
        _ => None,
    };
    let sources: Vec<_> = block.iter().map(|x| of(&x.1)).collect();
    let number = |x: usize| Value::Int(x as i64);
    let imports = files.iter().map(|x| x.imports.iter());
    let done = call(
        "link_program",
        &[
            list(steps.into_iter()),
            list(owners.iter().map(|x| number(*x))),
            list(files.iter().map(|x| text(&x.name))),
            list(imports.clone().map(|x| list(x.map(|x| text(&x.0))))),
            list(imports.map(|x| list(x.map(|x| number(x.1))))),
        ],
    )?;
    let done = Part::of(&done)?;
    if let Ok(at) = usize::try_from(done.int("inside")?)
        && let Some(((line, _), source)) = block.get(at).zip(sources.get(at))
    {
        return Err(at_line(line, placed(source, done.text("error")?)));
    }
    done.finished()?;
    let steps = done.all("steps")?;
    *block = Tree::default().block(steps.clone(), true)?;
    if block.len() != sources.len() || steps.len() != sources.len() {
        return Err(wrong());
    }
    for ((_, s), source) in block.iter_mut().zip(&sources) {
        if let Stmt::Def(_, f) = s {
            f.3 = source.clone()
        }
    }
    Ok(Settled { steps, sources })
}
/// Names the file of a mistake in a function, if it is a module.
fn placed(source: &Option<Rc<parser::ModuleSource>>, e: &str) -> String {
    let f = Function(vec![], String::new(), vec![], source.clone(), vec![]);
    f.annotate(e.to_owned())
}
impl Settled {
    /// What is wrong with the program and what is likely not what somebody wants, as
    /// `check::notes` says it.
    pub fn notes(&self, strict: bool) -> R<Vec<String>> {
        let modules = self.sources.iter().map(|x| Value::Bool(x.is_some()));
        let steps = list(self.steps.iter().cloned());
        let done = call(
            "check_program",
            &[steps, list(modules), Value::Bool(strict)],
        )?;
        let done = Part::of(&done)?;
        let placed = |x: &Part, key| {
            let at = usize::try_from(x.int("inside")?).ok();
            let source = at.and_then(|at| self.sources.get(at)).unwrap_or(&None);
            Ok::<_, String>(placed(source, x.text(key)?))
        };
        if !done.text("error")?.is_empty() {
            let line = done.int("line")? as usize;
            return Err(at_line(&line, placed(&done, "error")?));
        }
        let all = done.all("notes")?;
        all.iter().map(|x| placed(&Part::of(x)?, "text")).collect()
    }
}
/// The same as `names::one_file`, and what the checker needs.
pub fn one_file(src: &str) -> R<(Block, Settled)> {
    let (steps, mut block) = file(src, &mut 0)?;
    let owners = vec![0; block.len()];
    let settled = settle(steps, &mut block, &[names::File::default()], &owners)?;
    Ok((block, settled))
}
/// The names that the program makes, as `editor::own_symbols` gives them.
pub fn symbols(src: &str) -> R<editor::Symbols> {
    let done = call("own_symbols", &[text(src)])?;
    let done = Part::of(&done)?;
    let number = |x: &Value| match x {
        Value::Int(x) => usize::try_from(*x).map_err(|_| wrong()),
        _ => Err(wrong()),
    };
    let numbers = |key| -> R<Vec<usize>> { done.all(key)?.iter().map(number).collect() };
    let places = numbers("lines")?.into_iter().zip(numbers("columns")?);
    let kinds = numbers("kinds")?.into_iter().map(|x| x as u8);
    let details = done.texts("details")?.into_iter().zip(kinds);
    let all = done.texts("names")?.into_iter().zip(details.zip(places));
    let one = |(name, ((detail, kind), def))| {
        let def = Some(def);
        (name, editor::Symbol { detail, kind, def })
    };
    Ok(all.map(one).collect())
}
/// Gives back the memory of the program in Tai.
pub fn close() {
    OPEN.with_borrow_mut(|x| *x = None)
}
/// A struct or a case that the program in Tai made.
struct Part<'a>(&'a str, &'a Struct);
impl<'a> Part<'a> {
    fn of(x: &'a Value) -> R<Self> {
        let Value::Struct(x) = x else {
            return Err(wrong());
        };
        let name = x.shape().name;
        Ok(Self(parser::case_of(name).map_or(name, |x| x.1), x))
    }
    fn get(&self, key: &str) -> R<&'a Value> {
        self.1.get(key).ok_or_else(wrong)
    }
    fn text(&self, key: &str) -> R<&'a str> {
        match self.get(key)? {
            Value::String(x) => Ok(x),
            _ => Err(wrong()),
        }
    }
    fn int(&self, key: &str) -> R<i64> {
        match self.get(key)? {
            Value::Int(x) => Ok(*x),
            _ => Err(wrong()),
        }
    }
    /// Its mistake, if there is one.
    fn finished(&self) -> R<()> {
        match self.text("error")? {
            "" => Ok(()),
            e => Err(e.to_owned()),
        }
    }
    fn truth(&self, key: &str) -> R<bool> {
        match self.get(key)? {
            Value::Bool(x) => Ok(*x),
            _ => Err(wrong()),
        }
    }
    fn all(&self, key: &str) -> R<Vec<Value>> {
        match self.get(key)? {
            Value::Array(x) => Ok(x.iter().collect()),
            _ => Err(wrong()),
        }
    }
    fn texts(&self, key: &str) -> R<Vec<String>> {
        let one = |x| match x {
            Value::String(x) => Ok(x.to_string()),
            _ => Err(wrong()),
        };
        self.all(key)?.into_iter().map(one).collect()
    }
    /// Names with their types.
    fn pairs(&self, names: &str) -> R<Vec<(Rc<str>, String)>> {
        let names = self.texts(names)?.into_iter().map(|n| shared(&n));
        Ok(names.zip(self.texts("types")?).collect())
    }
}
/// Turns what `front/tree.tai` describes into the tree of the parser in Rust.
#[derive(Default)]
struct Tree {
    /// The functions without a name in this statement, the inner ones first.
    lifted: Block,
    /// The names of those that `front/flat.tai` lifted already.
    names: HashMap<String, String>,
}
impl Tree {
    /// A function without a name gets one that no other program has.
    fn unique(&mut self, name: &str) -> String {
        let Some((shown, _)) = name.split_once('#') else {
            return name.to_owned();
        };
        let new = || {
            let inside = shown.trim_start_matches("fn(").trim_end_matches(')');
            parser::new_name(&[inside])
        };
        self.names
            .entry(name.to_owned())
            .or_insert_with(new)
            .clone()
    }
    fn block(&mut self, all: Vec<Value>, top: bool) -> R<Block> {
        let mut out = vec![];
        for x in all {
            let x = Part::of(&x)?;
            let step = self.step(x.get("step")?)?;
            if top {
                out.append(&mut self.lifted)
            }
            out.push((x.int("line")? as usize, step))
        }
        Ok(out)
    }
    fn step(&mut self, x: &Value) -> R<Stmt> {
        let x = Part::of(x)?;
        let name = || x.text("name");
        Ok(match x.0 {
            "Import" => Stmt::Import(name()?.into()),
            "Shape" => Stmt::Struct(name()?.into(), x.pairs("keys")?),
            "Define" => Stmt::Def(self.unique(name()?), self.function(&x, vec![])?),
            "Put" => {
                let word = match x.truth("own")? {
                    true => Word::own(name()?),
                    false => Word::from(name()?),
                };
                let kind = x.text("type")?.to_owned();
                Stmt::Bind(word, x.truth("changes")?, kind, self.expr(&x, "value")?)
            }
            "Change" => Stmt::Set(name()?.into(), self.expr(&x, "value")?),
            "Choose" => {
                let test = self.expr(&x, "test")?;
                let yes = self.block(x.all("yes")?, false)?;
                Stmt::If(test, yes, self.block(x.all("no")?, false)?)
            }
            "Repeat" => {
                let test = self.expr(&x, "test")?;
                Stmt::While(Loop::new(), test, self.block(x.all("body")?, false)?)
            }
            "Each" => {
                let (item, source) = (shared(x.text("item")?), self.expr(&x, "source")?);
                Stmt::Each(
                    Loop::new(),
                    item,
                    source,
                    self.block(x.all("body")?, false)?,
                )
            }
            "Count" => {
                let (from, to) = (self.expr(&x, "from")?, self.expr(&x, "to")?);
                let body = self.block(x.all("body")?, false)?;
                Stmt::For(Loop::new(), shared(name()?), from, to, body)
            }
            "Give" => Stmt::Return(self.expr(&x, "value")?),
            "Do" => Stmt::Eval(self.expr(&x, "value")?),
            "Stop" => Stmt::Break,
            "Next" => Stmt::Continue,
            _ => return Err(wrong()),
        })
    }
    /// The parameters come after the values that it takes from around it.
    fn function(&mut self, x: &Part, mut taken: Vec<(Rc<str>, String)>) -> R<Function> {
        let given = self.list(x, "given")?;
        taken.extend(x.pairs("params")?);
        let body = self.block(x.all("body")?, false)?;
        Ok(Function(taken, x.text("result")?.into(), body, None, given))
    }
    fn list(&mut self, x: &Part, key: &str) -> R<Vec<Expr>> {
        x.all(key)?.iter().map(|x| self.tree(x)).collect()
    }
    fn expr(&mut self, x: &Part, key: &str) -> R<Expr> {
        self.tree(x.get(key)?)
    }
    fn tree(&mut self, x: &Value) -> R<Expr> {
        let x = Part::of(x)?;
        let name = || x.text("name");
        Ok(match x.0 {
            "Whole" => Expr::Lit(Value::Int(x.int("value")?)),
            "Real" => Expr::Lit(Value::F64(x.text("text")?.parse().map_err(|_| wrong())?)),
            "Words" => Expr::Lit(text(x.text("text")?)),
            "Truth" => Expr::Lit(Value::Bool(x.truth("value")?)),
            "Variable" => Expr::Name(name()?.into()),
            "Global" => Expr::Fn(name()?.into(), vec![]),
            "Closure" => Expr::Fn(
                self.unique(name()?).as_str().into(),
                self.list(&x, "takes")?,
            ),
            "Lambda" => {
                let takes = self.list(&x, "takes")?;
                let names = takes.iter().map(|x| match x {
                    Expr::Name(n) => Ok((n.name.clone(), String::new())),
                    _ => Err(wrong()),
                });
                let f = self.function(&x, names.collect::<R<_>>()?)?;
                let params = x.texts("params")?;
                let params: Vec<_> = params.iter().map(String::as_str).collect();
                let name = parser::new_name(&params);
                let line = x.int("line")? as usize;
                self.lifted.push((line, Stmt::Def(name.clone(), f)));
                Expr::Fn(name.as_str().into(), takes)
            }
            "Object" => {
                let keys = x.texts("keys")?.into_iter().map(|k| shared(&k));
                Expr::Dict(keys.zip(self.list(&x, "values")?).collect())
            }
            "Field" => Expr::Field(Box::new(self.expr(&x, "of")?), shared(name()?)),
            "Opposite" => Expr::Not(Box::new(self.expr(&x, "of")?)),
            "Invoke" => Expr::Call(name()?.into(), self.list(&x, "args")?),
            "Apply" => {
                let of = Box::new(self.expr(&x, "of")?);
                Expr::Apply(of, name()?.into(), self.list(&x, "args")?)
            }
            "Labelled" => Expr::Named(shared(name()?), Box::new(self.expr(&x, "value")?)),
            "Items" => Expr::Array(self.list(&x, "all")?),
            "Place" => {
                let of = Box::new(self.expr(&x, "of")?);
                Expr::Index(of, Box::new(self.expr(&x, "at")?))
            }
            "Both" => {
                let op = Operator::parse(x.text("op")?).ok_or_else(wrong)?;
                let left = Box::new(self.expr(&x, "left")?);
                Expr::Binary(op, left, Box::new(self.expr(&x, "right")?))
            }
            _ => return Err(wrong()),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{fs, path::Path};

    /// The kind of every character outside ASCII and Thai, as `letters.tai` holds it: how far
    /// the range is from the one before, how long it is, and its kind.
    fn table() -> String {
        let kind = |c: u32| match char::from_u32(c) {
            Some(c) if name_start(c) => 2,
            Some(c) if unicode_ident::is_xid_continue(c) => 1,
            _ => 0,
        };
        let thai = 0xe00..0xe80;
        let (mut out, mut end, mut c) = (vec![], 128, 128);
        while c <= 0x10ffff {
            let (start, k) = (c, kind(c));
            c += 1;
            if k == 0 || thai.contains(&start) {
                continue;
            }
            while c <= 0x10ffff && kind(c) == k {
                c += 1
            }
            out.extend([start - end, c - start, k]);
            end = c
        }
        let out: Vec<_> = out.iter().map(u32::to_string).collect();
        out.join(" ")
    }
    /// `TAI_BLESS=1` writes the table for a new version of Unicode.
    #[test]
    fn letters_are_the_same() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/front/letters.tai");
        let src = fs::read_to_string(path).unwrap();
        let mark = "fn letter_table() -> String = ";
        let at = src.find(mark).unwrap() + mark.len();
        let new = format!("{}\"{}\"\n", &src[..at], table());
        if std::env::var_os("TAI_BLESS").is_some() {
            fs::write(path, new).unwrap();
            return;
        }
        assert!(src == new, "another version of Unicode");
        let Value::Array(ranges) = call("letter_ranges", &[]).unwrap() else {
            panic!()
        };
        // Every character up to the end of Thai, and both sides of every other range.
        let mut all: Vec<u32> = (0..0x3100).collect();
        for (i, x) in ranges.iter().enumerate() {
            if let (Value::Int(x), true) = (x, i % 3 < 2) {
                all.extend(x as u32 - 1..=x as u32 + 1)
            }
        }
        for c in all.into_iter().filter_map(char::from_u32) {
            let ask = |name: &str, more: &[Value]| {
                let args = [&[Value::Int(c as i64)], more].concat();
                matches!(call(name, &args).unwrap(), Value::Bool(true))
            };
            let ranges = [Value::Array(ranges.clone())];
            assert_eq!(ask("is_start", &ranges), name_start(c), "{c:?}");
            let part = name_start(c) || unicode_ident::is_xid_continue(c);
            assert_eq!(ask("is_part", &ranges), part, "{c:?}");
            assert_eq!(ask("is_space", &[]), c.is_whitespace(), "{c:?}");
        }
    }
    fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found)
            } else if let (Some(end), Ok(text)) = (path.extension(), fs::read_to_string(&path)) {
                let name = path.display().to_string();
                if end == "tai" {
                    found.push((name, text))
                } else if end == "md" {
                    let parts = text.split("```tai\n").skip(1);
                    let parts = parts.map(|x| x.split("```").next().unwrap().to_owned());
                    found.extend(parts.map(|x| (name.clone(), x)))
                }
            }
        }
    }
    /// Every program in the repository and in the guides.
    fn all() -> Vec<(String, String)> {
        let mut all = vec![];
        for dir in ["examples", "tests", "front", "docs"] {
            sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut all)
        }
        for name in ["README.md", "LANGUAGE-TH.md"] {
            let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(name));
            let text = text.unwrap();
            let parts = text.split("```tai\n").skip(1);
            let parts = parts.map(|x| x.split("```").next().unwrap().to_owned());
            all.extend(parts.map(|x| (name.to_owned(), x)))
        }
        all.sort();
        assert!(all.len() > 250, "{}", all.len());
        all
    }
    #[test]
    fn programs_look_the_same() {
        for (name, src) in all() {
            assert_eq!(format(&src, "    "), fmt::format(&src, "    "), "{name}");
            let src = src.replace('\n', "\r\n");
            assert_eq!(format(&src, "\t"), fmt::format(&src, "\t"), "{name}");
        }
    }
    /// Programs with something unusual in some places: `look` gets each with its name.
    fn broken(strange: &[&str], count: u64, longest: usize, look: impl Fn(&str, &str)) {
        let number = |name| std::env::var(name).ok().and_then(|x| x.parse::<u64>().ok());
        let mut seed = number("TAI_SEED").unwrap_or(1);
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let all = all();
        for round in 0..number("TAI_COUNT").unwrap_or(count) {
            let (name, src) = &all[next(all.len())];
            let lines: Vec<_> = src.split_inclusive('\n').collect();
            // A long one would take most of the time.
            let from = next(lines.len().max(1));
            let mut x: Vec<char> = lines.iter().skip(from).flat_map(|x| x.chars()).collect();
            x.truncate(longest);
            for _ in 0..next(6) {
                let at = next(x.len() + 1);
                let to = (at + next(4)).min(x.len());
                x.splice(at..to, strange[next(strange.len())].chars());
            }
            let x: String = x.into_iter().collect();
            look(&format!("round {round}, {name}: {x:?}"), &x)
        }
    }
    #[test]
    fn editors_see_the_same_names() {
        let look = |place: &str, x: &str| {
            assert_eq!(
                symbols(x).unwrap(),
                editor::own_symbols(x),
                "{place}: {x:?}"
            )
        };
        for (name, src) in all() {
            look(&name, &src)
        }
        let lines = [
            "enum E { A, B(x: Int), C }\n",
            "enum E {\n  A(x: Array<Int>),\n  \"q\"\n",
            "  D(\n",
            "}\n",
            "fn f(a = \"{=\", b = (1)) -> Int {\n",
            "struct S { a: Int }\n",
            "var 😀 = 1\n",
            "\"😀\" ก็ = 1\n",
            "for x in 0..3 {\r\n",
            "a: Int = 3 # = {\n",
            "\r",
            "\u{85}a = 1\u{2028}",
        ];
        broken(&[&LETTERS[..], &WORDS, &lines].concat(), 3000, 600, look)
    }
    #[test]
    fn broken_programs_have_the_same_words() {
        broken(&LETTERS, 2000, 400, |place, x| {
            assert_eq!(words(x), lex(x), "{place}");
            // Without the look at the whole program, so that more of them get here.
            let theirs = fmt::arrange(x, "    ");
            assert_eq!(arrange(x, "    "), theirs, "{place}")
        })
    }
    #[test]
    fn broken_programs_have_the_same_tree() {
        let strange = [&LETTERS[..], &WORDS].concat();
        broken(&strange, 3000, 600, same_tree)
    }
    const LETTERS: [&str; 46] = [
        "\"", "\\", "\\n", "\\\"", "\\x", "\r", "\n", "\r\n", "0x", "0b1", "0b12", "0xfg", "1.",
        "1..2", "1.5e", "1e+", "2E-3", "//", "#", "/", "|", "|>", "->", "-", "=", "==", "!", "&",
        "&&", "ก็", "é", "e\u{301}", "\u{85}", "\u{2028}", "\u{a0}", "漢", "😀", "\0", "Array<",
        "<", ">=", ">", "f\"", ")", "}", "{",
    ];
    const WORDS: [&str; 62] = [
        "[",
        "]",
        "(",
        ",",
        ":",
        ";",
        ".",
        " fn(x) = x + a ",
        "fn(a, b = 1) { return a }",
        "fn f(x: Array<Int>=[]) = x\n",
        " match a {\n A { } B(x, _) { print(x) } else { } }\n",
        "\nenum E { A, B(x: Int) }\n",
        "enum ",
        "struct S { a: Int }\n",
        "import m\n",
        "m.f(1)",
        "\nfor i, x in a { print(i, x) }\n",
        "for i in 0..3 { a[i] = i }\n",
        "for r in csv_rows(\"a\") { }",
        "while a < 3 { break }",
        " if a { } else if b { } else { }",
        " elif ",
        " else ",
        "return ",
        "break\n",
        "continue ",
        "a[1][b + 2] += 3\n",
        "a[f(1)] *= 2\n",
        "var ",
        "var a: Dict<fn> = {}",
        "a = 1\n",
        "a += 1\n",
        "x: Int = 5\n",
        "f\"{a} {{b}} {a + f(1)}\"",
        "f\"{",
        "{\"a\": 1, \"b\": [2]}",
        " |> filter(a > b && !is_na(c))",
        " |> mutate(z = a * 2 + b)",
        " |> summarize(n = count(), m = mean(a))",
        " |> arrange(desc(a), b, order = \"thai\")",
        " |> select(a, \"b\")",
        " |> group_by(a)",
        " |> left_join(b, id)",
        " |> fill_na(a, 0)",
        " |> drop_na(a)",
        " |> g(1, c = 2)",
        "a(1)(2)",
        "f(a = 1, 2)",
        "train(m, x, y, epochs = 3)",
        "serve(1, h)",
        "9223372036854775808",
        "0xffffffffffffffff",
        "1e999",
        "((((((((((",
        "[[[[[[[[[[",
        "!!!!!!!!!!",
        "----------",
        " @ ",
        " + + ",
        "a.b.c",
        "attempt(a)",
        "true",
    ];
    /// The tree as text. The numbers of loops and functions count from its start.
    fn shown(x: R<Block>) -> String {
        let all = match x {
            Ok(x) => format!("{x:?}"),
            Err(e) => return e,
        };
        let mut seen = vec![];
        let mut out = String::new();
        for part in all.split_inclusive(['#', '(']) {
            let digits = part.len() - part.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let known = out.ends_with('#') || out.ends_with("Loop(");
            if digits > 0 && known {
                let place = seen.iter().position(|x| *x == part[..digits]);
                let place = place.unwrap_or_else(|| {
                    seen.push(part[..digits].to_owned());
                    seen.len() - 1
                });
                out += &format!("{place}")
            } else {
                out += &part[..digits]
            }
            out += &part[digits..]
        }
        out
    }
    fn same_tree(place: &str, src: &str) {
        same(place, read(src), parse(src))
    }
    fn same(place: &str, ours: R<Block>, theirs: R<Block>) {
        let (ours, theirs) = (shown(ours), shown(theirs));
        if ours != theirs {
            let at = ours.bytes().zip(theirs.bytes()).take_while(|(a, b)| a == b);
            let at = at.count().saturating_sub(200);
            let cut = |x: &str| x.chars().skip(at).take(500).collect::<String>();
            panic!("{place}\nTai:  {}\nRust: {}", cut(&ours), cut(&theirs))
        }
    }
    #[test]
    fn programs_have_the_same_tree() {
        for (name, src) in all() {
            same_tree(&name, &src)
        }
        let reserved = include_str!("../tests/contract/reserved.txt");
        for n in reserved.lines().chain(["other", "le"]) {
            let ours = call("is_reserved", &[text(n)]).unwrap();
            assert!(
                matches!(ours, Value::Bool(x) if x == check::reserved(n)),
                "{n}"
            )
        }
    }
    fn quoted() -> std::collections::BTreeSet<String> {
        let mut found = std::collections::BTreeSet::new();
        for file in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|x| x == "rs") {
                let source = fs::read_to_string(path).unwrap();
                let name = |n: &&str| {
                    let fine = |c: char| c == '_' || c.is_ascii_lowercase() || c.is_ascii_digit();
                    !n.is_empty() && n.chars().all(fine)
                };
                found.extend(source.split('"').filter(name).map(str::to_owned))
            }
        }
        // Names in one long text.
        found.extend(math::TRAINING.iter().map(|x| x.to_string()));
        found.extend(math::BUILTINS.iter().map(|x| x.to_string()));
        found.extend(metal::FUNCTIONS.iter().map(|x| x.to_string()));
        found
    }
    /// What `builtins.tai` says about every built-in function: `name/count/takes/gives`, where
    /// a count of `*` is for all others.
    #[test]
    fn built_in_functions_are_the_same() {
        const MOST: usize = 17;
        let all = quoted();
        let shown = |n: &str, count: usize| {
            // A type that says nothing, so that only the name and the count matter.
            check::signature(n, &vec!["?"; count]).map(|(takes, gives)| {
                assert!(!gives.contains(['/', ',', ' ']));
                format!("{}:{}/{gives}", takes.len(), takes.join(","))
            })
        };
        let mut lines = String::new();
        for n in &all {
            let Some(usual) = shown(n, MOST) else {
                assert!((0..MOST).all(|count| shown(n, count).is_none()), "{n}");
                continue;
            };
            for count in 0..MOST {
                let this = shown(n, count).unwrap();
                if this != usual {
                    lines += &format!(" {n}/{count}/{this}")
                }
            }
            lines += &format!(" {n}/*/{usual}")
        }
        let names: Vec<_> = all.iter().filter(|n| check::is_built_in(n)).collect();
        let names = names.into_iter().map(String::as_str).collect::<Vec<_>>();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/front/builtins.tai");
        let new = format!(
            "// สร้างด้วย TAI_BLESS=1 cargo test built_in_functions_are_the_same อย่าแก้ด้วยมือ\n\n\
             // ชื่อ/จำนวนค่า/จำนวนที่รับ:ชนิดที่รับ/ชนิดที่ให้ จำนวน * คือจำนวนอื่นทั้งหมด\n\
             fn built_in_table() -> String = \"{}\"\n\
             fn built_in_names() -> String = \" {} \"\n",
            lines.trim(),
            names.join(" ")
        );
        if std::env::var_os("TAI_BLESS").is_some() {
            fs::write(path, new).unwrap();
            return;
        }
        assert!(
            fs::read_to_string(path).unwrap() == new,
            "run it with TAI_BLESS=1"
        );
        for n in all.iter().map(String::as_str).chain(["other", "fn", "Int"]) {
            for (name, theirs) in [
                ("is_built_in", check::is_built_in(n)),
                ("only_called", check::only_called(n).is_some()),
                ("knows_by_name", parser::knows_by_name(n)),
            ] {
                let ours = call(name, &[text(n)]).unwrap();
                assert!(matches!(ours, Value::Bool(x) if x == theirs), "{name} {n}")
            }
        }
        for n in check::TYPES
            .iter()
            .copied()
            .chain(["", "Secret", "Other", "nt"])
        {
            let ours = call("is_built_in_type", &[text(n)]).unwrap();
            let theirs = check::built_in_type(n);
            assert!(matches!(ours, Value::Bool(x) if x == theirs), "{n}")
        }
    }
    type Files<'a> = (&'a [(String, String)], &'a [names::File]);
    /// The same as `embed::block`, and for one file as `names::one_file`.
    fn linked((files, imports): Files) -> R<(Block, Settled)> {
        let last = files.len() - 1;
        if last == 0 {
            return one_file(&files[0].1);
        }
        let (mut steps, mut block, mut owners) = (vec![], vec![], vec![]);
        let mut next = 0;
        for (i, (name, src)) in files.iter().enumerate() {
            let parsed = file(src, &mut next).map_err(|e| match i == last {
                true => format!("{name}: {e}"),
                false => format!("{name}: {}", editor::render(src, e)),
            })?;
            let source = parser::ModuleSource {
                name: name.clone(),
                text: src.clone(),
            };
            let source = (i < last).then(|| Rc::new(source));
            for (step, (line, mut s)) in parsed.0.into_iter().zip(parsed.1) {
                match &mut s {
                    Stmt::Import(_) => continue,
                    Stmt::Def(_, f) => f.3 = source.clone(),
                    Stmt::Struct(..) => {}
                    _ if i < last => {
                        return Err(format!(
                            "{name}:{line}: modules accept definitions and imports only"
                        ));
                    }
                    _ => {}
                }
                steps.push(step);
                block.push((line, s));
                owners.push(i)
            }
        }
        let settled = settle(steps, &mut block, imports, &owners);
        let settled = settled.map_err(|e| format!("{}: {e}", files[last].0))?;
        Ok((block, settled))
    }
    fn by_rust((files, imports): Files) -> R<Block> {
        if let [(_, src)] = files {
            return names::one_file(src);
        }
        let all = (files.to_vec(), imports.to_vec());
        embed::block(&embed::with_rules(embed::Options::default(), None, all))
    }
    fn same_link(place: &str, files: &[(String, String)], imports: &[names::File]) {
        let all = (files, imports);
        same(place, linked(all).map(|x| x.0), by_rust(all))
    }
    /// The same mistake or the same notes, if Rust can put the files together.
    fn same_check(place: &str, files: &[(String, String)], imports: &[names::File]) {
        let Ok(block) = by_rust((files, imports)) else {
            return;
        };
        let ours = linked((files, imports))
            .unwrap_or_else(|e| panic!("{place}\n{e}"))
            .1;
        for strict in [false, true] {
            let ours = ours.notes(strict);
            let theirs = check::notes(&block, strict);
            if ours != theirs {
                panic!("{place}\nstrict: {strict}\nTai:  {ours:?}\nRust: {theirs:?}")
            }
            if theirs.is_err() {
                COUNT[1].fetch_add(1, Ordering::Relaxed);
                break;
            }
            COUNT[0].fetch_add(1, Ordering::Relaxed);
        }
    }
    /// Threads of tests have little room for calls, and those of a debug build take a lot.
    fn deep(test: fn()) {
        let thread = std::thread::Builder::new().stack_size(256 << 20);
        thread.spawn(test).unwrap().join().unwrap()
    }
    static COUNT: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
    fn counted() {
        let [fine, wrong] = COUNT.each_ref().map(|x| x.load(Ordering::Relaxed));
        println!("{fine} times no mistake, {wrong} times one")
    }
    fn one_check(place: &str, src: &str) {
        let files = [(String::new(), src.to_owned())];
        same_check(place, &files, &[names::File::default()])
    }
    #[test]
    fn programs_have_the_same_mistakes() {
        deep(every_program)
    }
    fn every_program() {
        for (name, src) in all() {
            one_check(&name, &src);
            if name.ends_with(".tai")
                && let Ok((files, imports)) = modules::sources(&name)
                && files.len() > 1
                && !files.iter().any(|x| x.0.starts_with('['))
            {
                same_check(&name, &files, &imports)
            }
        }
        counted()
    }
    #[test]
    fn broken_programs_have_the_same_mistakes() {
        deep(|| {
            broken(&[&WORDS[..], &NAMES, &TYPES].concat(), 2000, 600, one_check);
            counted()
        })
    }
    fn one(place: &str, src: &str) {
        let files = [(String::new(), src.to_owned())];
        same_link(place, &files, &[names::File::default()])
    }
    #[test]
    fn programs_have_the_same_names() {
        for (name, src) in all() {
            one(&name, &src);
            let path = Path::new(&name);
            if name.ends_with(".tai")
                && let Ok((files, imports)) = modules::sources(&name)
                && files.len() > 1
                && !files.iter().any(|x| x.0.starts_with('['))
            {
                same_link(&path.display().to_string(), &files, &imports)
            }
        }
    }
    #[test]
    fn broken_programs_have_the_same_names() {
        let strange = [&LETTERS[..], &WORDS, &NAMES].concat();
        broken(&strange, 2000, 600, one)
    }
    /// Files that import each other in some way and define the same names.
    #[test]
    fn modules_have_the_same_names() {
        const LINES: [&str; 26] = [
            "fn area(x: Int) -> Int = x",
            "fn area(x, y = 2) = x + y",
            "fn near(x) = area(x)",
            "fn sort(x) = x",
            "fn round(x) = 1",
            "struct Item { a: Int, b: Array<Item> }",
            "struct Box { a: Item, c: Dict<Item> }",
            "enum Shape { Circle(r: Float64), Empty }",
            "enum Kind { Circle(size: Int, r: Int), Other }",
            "enum Item { One }",
            "fn use(x: Shape) -> Float64 { match x { Circle(r) { return r } Empty { return 0.0 } } }",
            "fn make() = Circle(1.0)",
            "fn made() = Shape.Circle(1.0)",
            "fn kinds() = [Kind.Circle(1, r = 2), Kind.Other, Empty]",
            "fn odd() = Kind.Nothing",
            "fn whole() = Shape",
            "fn far() = a.area(1)",
            "fn farther() = b.area(1, y = 3)",
            "fn box(x: a.Item) -> b.Box = b.Box(x, {})",
            "fn case() = a.Circle(2.0)",
            "fn cases() = b.Shape.Empty",
            "fn lost() = a.aera(1)",
            "fn call(xs) = map(xs, fn(x) = area(x) + 1)",
            "fn call2(xs) = map(xs, area)",
            "fn sorted(xs) = sort(xs, order = \"thai\")",
            "fn typed(x: Array<Shape>) -> Dict<Item> = {}",
        ];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for round in 0..1500 {
            let count = 2 + next(2);
            let mut files = vec![];
            let mut imports = vec![];
            for i in 0..count {
                let mut src = String::new();
                let mut file = names::File {
                    name: if i + 1 == count { "" } else { ["m", "n"][i] }.into(),
                    imports: vec![],
                };
                for (at, module) in ["a", "b"].iter().enumerate().take(i) {
                    if next(5) > 0 {
                        src += &format!("import {module}\n");
                        file.imports.push((module.to_string(), at))
                    }
                }
                for _ in 0..next(7) {
                    src += LINES[next(LINES.len())];
                    src.push('\n')
                }
                files.push((format!("f{i}.tai"), src));
                imports.push(file)
            }
            let place = format!("round {round} {files:?}");
            same_link(&place, &files, &imports);
            same_check(&place, &files, &imports)
        }
    }
    /// Programs that the parser takes, of functions, types and statements that fit or do not.
    struct Made {
        seed: u64,
        built_in: Vec<String>,
        /// One of so many values does not fit, or 0 for none.
        odd: usize,
        /// The number of the last new variable.
        fresh: usize,
    }
    impl Made {
        fn next(&mut self, n: usize) -> usize {
            self.seed = self
                .seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.seed >> 33) as usize % n
        }
        fn one(&mut self, all: &[&str]) -> String {
            all[self.next(all.len())].to_owned()
        }
        fn ty(&mut self) -> String {
            match self.next(12) {
                0..4 => String::new(),
                4 => format!(
                    "Array<{}>",
                    self.one(&["Int", "String", "Shape", "Item", "Nope"])
                ),
                5 => format!(
                    "Dict<{}>",
                    self.one(&["Int", "Float64", "Item", "Array<Int>"])
                ),
                _ => self.one(&[
                    "Int",
                    "Int",
                    "Float64",
                    "String",
                    "Bool",
                    "Array",
                    "Dict",
                    "Item",
                    "Shape",
                    "Unit",
                    "DataFrame",
                    "Tensor",
                    "fn",
                    "Nope",
                    "Secret",
                    "Float32",
                    "Model",
                ]),
            }
        }
        fn typed(&mut self, before: &str) -> String {
            match self.ty() {
                t if t.is_empty() => t,
                t => format!("{before}{t}"),
            }
        }
        fn name(&mut self) -> String {
            self.one(&["a", "b", "c", "d", "xs", "db"])
        }
        fn list(&mut self, deep: usize, count: usize) -> String {
            let all: Vec<_> = (0..count).map(|_| self.value(deep)).collect();
            all.join(", ")
        }
        fn value(&mut self, deep: usize) -> String {
            if deep == 0 || self.next(4) == 0 {
                return match self.next(14) {
                    0..7 => self.name(),
                    7..9 => self.next(4).to_string(),
                    9 => "1.5".into(),
                    10 => "\"text\"".into(),
                    11 => self.one(&["true", "false"]),
                    12 => self.one(&["[1, 2]", "[]", "{}", "[1.5]", "[\"a\"]", "{\"k\": 1}"]),
                    _ => self.one(&["Empty", "f", "g", "sort", "len", "print", "fail"]),
                };
            }
            let deep = deep - 1;
            match self.next(30) {
                0..7 => {
                    let op = self.one(&[
                        "+", "-", "*", "/", "/", "%", "==", "<", ">=", "!=", "&&", "||",
                    ]);
                    format!("({} {op} {})", self.value(deep), self.value(deep))
                }
                7 => format!("!{}", self.name()),
                8..10 => {
                    let count = self.next(4);
                    format!("[{}]", self.list(deep, count))
                }
                10 => format!(
                    "{{\"{}\": {}, \"{}\": 2}}",
                    self.one(&["k", "n"]),
                    self.value(deep),
                    self.one(&["k", "m"])
                ),
                11..13 => format!("{}[{}]", self.name(), self.value(deep)),
                13..15 => format!("{}.{}", self.name(), self.one(&["size", "name", "k", "r"])),
                15..20 => {
                    let (n, count) = [
                        ("f", 1),
                        ("g", 2),
                        ("h", 1),
                        ("Item", 2),
                        ("Circle", 1),
                        ("a", 1),
                        ("Shape.Square", 1),
                        ("f", 2),
                        ("g", 1),
                    ][self.next(9)];
                    format!("{n}({})", self.list(deep, count))
                }
                20 => {
                    let n = self.one(&["map", "filter", "sort_by"]);
                    let f = match self.next(4) {
                        0 => self.one(&["f", "g", "h", "len", "a"]),
                        1 => format!("fn(p, q) = {}", self.value(deep)),
                        _ => format!("fn(p) = {} + p", self.value(deep)),
                    };
                    format!("{n}({}, {f})", self.value(deep))
                }
                21 => format!("reduce({}, 0, fn(p, q) = p + q)", self.value(deep)),
                22 => {
                    let f = self.one(&["f", "g", "h", "a"]);
                    format!("parallel_map({}, {}, {f})", self.value(deep), self.next(9))
                }
                23 => {
                    let n = self.one(&["db_execute", "db_query", "h"]);
                    let start = self.one(&["\"q \" + ", "str(1) + ", "", "f\"{a} \" + "]);
                    format!("{n}(db, {start}{}, [])", self.value(deep))
                }
                24 => format!("sum({}.{})", self.name(), self.name()),
                25 => format!("fixed({}, {})", self.value(deep), self.next(3)),
                26 => {
                    let n = self.one(&["str", "upper", "sqrt", "len", "slice", "join", "f64"]);
                    let count = 1 + self.next(3);
                    format!("{n}({})", self.list(deep, count))
                }
                _ => {
                    let at = self.next(self.built_in.len());
                    let n = self.built_in[at].clone();
                    let count = self.next(5);
                    format!("{n}({})", self.list(deep, count))
                }
            }
        }
        /// Whether to write something that likely does not fit.
        fn odd(&mut self) -> bool {
            self.odd > 0 && self.next(self.odd) == 0
        }
        /// A value of this type, for the variables that every block has.
        fn fit(&mut self, t: &str, deep: usize) -> String {
            if self.odd() {
                return self.value(deep.min(2));
            }
            let simple = deep == 0 || self.next(4) == 0;
            let deep = deep.saturating_sub(1);
            let kind = self.next(10);
            match t {
                "Int" if simple => self.one(&["a", "m", "1", "2", "7", "0", "len(xs)"]),
                "Float64" if simple => self.one(&["b", "n", "1.5", "0.25"]),
                "String" if simple => self.one(&["c", "s", "\"text\"", "\"q\"", "str(a)"]),
                "Bool" if simple => self.one(&["true", "false", "a > 1", "b < 2.0"]),
                "Array<Int>" if simple => self.one(&["xs", "ys", "[1, 2]", "[a, m]"]),
                "Int" => match kind {
                    0..3 => {
                        let op = self.one(&["+", "-", "*", "/", "%"]);
                        format!("({} {op} {})", self.fit(t, deep), self.fit(t, deep))
                    }
                    3 => format!("len({})", self.fit("String", deep)),
                    4 => format!("xs[{}]", self.fit(t, deep)),
                    5 => format!("round({})", self.fit("Float64", deep)),
                    6 => format!("f({})", self.fit(t, deep)),
                    7 => format!("max({}, {})", self.fit(t, deep), self.fit(t, deep)),
                    8 => format!(
                        "reduce({}, 0, fn(p, q) = p + q)",
                        self.fit("Array<Int>", deep)
                    ),
                    _ => format!("f(f({}))", self.fit(t, deep)),
                },
                "Float64" => match kind {
                    0..4 => {
                        let op = self.one(&["+", "-", "*", "/"]);
                        let other = self.one(&["Int", "Float64"]);
                        let (x, y) = (self.fit(&other, deep), self.fit(t, deep));
                        match self.next(2) {
                            0 => format!("({x} {op} {y})"),
                            _ => format!("({y} {op} {x})"),
                        }
                    }
                    4 => format!("sqrt({})", self.fit("Int", deep)),
                    5 => format!("f64({})", self.fit("Int", deep)),
                    6 => format!("(1 / {} * b)", self.fit("Int", deep)),
                    7 => {
                        let x = self.one(&["a / m", "f(a) / m", "f(2) / 3", "xs[0] / f(m)"]);
                        format!("({x} + {})", self.fit(t, deep))
                    }
                    8 => format!("mean({})", self.fit("Array<Int>", deep)),
                    _ => format!("abs({})", self.fit(t, deep)),
                },
                "String" => match kind {
                    0..3 => format!("({} + {})", self.fit(t, deep), self.fit(t, deep)),
                    3 if self.odd() => format!("upper(f({}))", self.fit("Int", 0)),
                    3 => format!("upper({})", self.fit(t, deep)),
                    4 => format!("fixed({}, {})", self.fit("Int", deep), self.next(3)),
                    5 => format!("join([{}, \"b\"], \", \")", self.fit(t, deep)),
                    6 => format!("replace({}, \"a\", c)", self.fit(t, deep)),
                    7 => format!("slice({}, 0, 1)", self.fit(t, deep)),
                    8 => format!("str({})", self.fit("Float64", deep)),
                    _ => format!("w({})", self.fit(t, deep)),
                },
                "Bool" => match kind {
                    0..5 => {
                        let other = self.one(&["Int", "Float64", "String"]);
                        let op = match other.as_str() {
                            "String" => self.one(&["==", "!="]),
                            _ => self.one(&["==", "!=", "<", ">=", ">"]),
                        };
                        format!(
                            "({} {op} {})",
                            self.fit(&other, deep),
                            self.fit(&other, deep)
                        )
                    }
                    5 => format!("!{}", self.one(&["true", "contains(xs, 1)"])),
                    6 => format!("contains({}, \"a\")", self.fit("String", deep)),
                    _ => {
                        let op = self.one(&["&&", "||"]);
                        format!("({} {op} {})", self.fit(t, deep), self.fit(t, deep))
                    }
                },
                "Array<Int>" => match kind {
                    0..3 => format!(
                        "map({}, fn(p) = p + {})",
                        self.fit(t, deep),
                        self.fit("Int", 0)
                    ),
                    3 => format!("map({}, f)", self.fit(t, deep)),
                    4 => format!(
                        "filter({}, fn(p) = p > {})",
                        self.fit(t, deep),
                        self.fit("Int", 0)
                    ),
                    5 => format!("sort({})", self.fit(t, deep)),
                    6 => format!("push({}, {})", self.fit(t, deep), self.fit("Int", deep)),
                    7 if self.next(9) == 0 => {
                        format!("parallel_map(0, {}, f)", self.fit("Int", deep))
                    }
                    8 => format!(
                        "sort_by({}, fn(p) = {} - p)",
                        self.fit(t, deep),
                        self.fit("Int", 0)
                    ),
                    _ => format!("[{}, {}]", self.fit("Int", deep), self.fit("Int", deep)),
                },
                "Item" => format!(
                    "Item({}, {})",
                    self.fit("Int", deep),
                    self.fit("String", deep)
                ),
                "Shape" => match kind {
                    0..4 => format!("Circle({})", self.fit("Float64", deep)),
                    4..7 => format!("Shape.Square({})", self.fit("Int", deep)),
                    _ => "Empty".into(),
                },
                _ => self.value(deep.min(2)),
            }
        }
        fn a_type(&mut self) -> String {
            self.one(&[
                "Int",
                "Int",
                "Float64",
                "String",
                "Bool",
                "Array<Int>",
                "Item",
                "Shape",
            ])
        }
        /// The type of what a block may change.
        fn changed(&mut self) -> (&'static str, &'static str) {
            [
                ("m", "Int"),
                ("n", "Float64"),
                ("s", "String"),
                ("ys", "Array<Int>"),
            ][self.next(4)]
        }
        fn block(&mut self, out: &mut String, place: usize, inside: &str) {
            for _ in 0..1 + self.next(if place > 1 { 2 } else { 4 }) {
                self.statement(out, place, inside)
            }
        }
        fn statement(&mut self, out: &mut String, place: usize, inside: &str) {
            let start = "    ".repeat(place);
            let deep = 1 + self.next(3);
            let kind = self.next(if place > 2 { 14 } else { 24 });
            *out += &start;
            match kind {
                0..5 => {
                    let t = self.a_type();
                    let x = self.fit(&t, deep);
                    let written = match self.next(3) {
                        0 if self.odd() => self.typed(": "),
                        0 => format!(": {t}"),
                        _ => String::new(),
                    };
                    let var = self.one(&["", "", "var "]);
                    let name = match self.odd() {
                        true => self.name(),
                        false => {
                            self.fresh += 1;
                            format!("v{}", self.fresh)
                        }
                    };
                    *out += &format!("{var}{name}{written} = {x}\n")
                }
                5..7 => {
                    let (n, t) = self.changed();
                    *out += &format!("{n} = {}\n", self.fit(t, deep))
                }
                7 => *out += &format!("ys = push(ys, {})\n", self.fit("Int", deep)),
                8 => {
                    let at = self.fit("Int", 1);
                    *out += &format!("ys[{at}] = {}\n", self.fit("Int", deep))
                }
                9 => {
                    let f = self.one(&["print", "sort", "push", "f", "select", "upper", "replace"]);
                    *out += &match f.as_str() {
                        "push" => "push(ys, 1)\n".into(),
                        "select" => "select(read_csv(c), [\"a\"])\n".into(),
                        "replace" => "replace(c, \"a\", \"b\")\n".into(),
                        "upper" => "upper(c)\n".into(),
                        "f" => "f(a)\n".into(),
                        _ => format!("{f}(xs)\n"),
                    }
                }
                10 | 11 if inside != "!" => {
                    let t = match inside {
                        "" => self.a_type(),
                        t => t.to_owned(),
                    };
                    *out += &format!("return {}\n", self.fit(&t, deep))
                }
                12 | 13 => {
                    let n = self.one(&["db_execute", "db_query", "sql", "sql"]);
                    let x = self.fit("String", deep);
                    *out += &match n.as_str() {
                        "sql" => format!("sql(db, {x})\n"),
                        _ => format!("print({n}(db, {x}, []))\n"),
                    }
                }
                10 | 11 => {
                    let t = self.a_type();
                    *out += &format!("print({})\n", self.fit(&t, deep))
                }
                kind => {
                    self.fresh += 1;
                    let n = format!("v{}", self.fresh);
                    *out += &match kind {
                        14..18 => format!("if {} {{\n", self.fit("Bool", deep)),
                        18 => format!("while {} {{\n", self.fit("Bool", deep)),
                        19 => format!("for {n} in {} {{\n", self.fit("Array<Int>", deep)),
                        20 => format!("for {n} in 0..{} {{\n", self.fit("Int", deep)),
                        _ => format!("match {} {{\n", self.fit("Shape", 1)),
                    };
                    if kind > 20 {
                        let all = [format!("Circle(r{n})"), "Square".into(), "Empty".into()];
                        let missing = if self.odd() { self.next(3) } else { 3 };
                        for (_, x) in all.iter().enumerate().filter(|x| x.0 != missing) {
                            *out += &format!("{start}    {x} {{\n");
                            self.block(out, place + 2, inside);
                            *out += &format!("{start}    }}\n")
                        }
                    } else {
                        self.block(out, place + 1, inside)
                    }
                    *out += &start;
                    if (14..18).contains(&kind) && self.next(2) == 0 {
                        *out += "} else {\n";
                        self.block(out, place + 1, inside);
                        *out += &start
                    }
                    *out += "}\n"
                }
            }
        }
        fn variables(&mut self, place: usize) -> String {
            let start = "    ".repeat(place);
            let first = "var m = 1\nvar n = 2.5\nvar s = \"s\"\nvar ys = [1, 2]\nxs = [3]\n";
            let mut out: String = first.lines().map(|x| format!("{start}{x}\n")).collect();
            if place == 0 {
                out += "a = 5\nb = 1.5\nc = args()[0]\ndb = db_open(c)\nd = {\"size\": 1}\n"
            }
            out
        }
        fn program(&mut self) -> String {
            self.fresh = 0;
            self.odd = [0, 15, 40, 120][self.next(4)];
            let mut out = String::new();
            let one = |x: &mut Self, usual: &str| match x.odd() {
                true => x.one(&["Nope", "Array<Nope>", "Shape", "Item", "Tensor"]),
                false => usual.to_owned(),
            };
            out += &format!(
                "struct Item {{ size: {}, name: {} }}\n",
                one(self, "Int"),
                one(self, "String")
            );
            out += &format!(
                "enum Shape {{ Circle(r: {}), Square(s: Int), Empty }}\n",
                one(self, "Float64")
            );
            let all = [
                ("a", "Int"),
                ("b", "Float64"),
                ("c", "String"),
                ("db", "Database"),
            ];
            for (n, params, gives) in [
                ("f", &all[..1], "Int"),
                ("w", &all[2..3], "String"),
                ("sql", &[all[3], all[2]], ""),
                ("g", &all[..], ""),
            ] {
                let given = n == "f" && self.next(3) == 0;
                let params: Vec<_> = params
                    .iter()
                    .map(|(x, t)| {
                        let written = match self.next(2) {
                            _ if self.odd() => self.typed(": "),
                            0 => format!(": {t}"),
                            _ => String::new(),
                        };
                        let value = if given {
                            format!(" = {}", self.fit("Int", 0))
                        } else {
                            String::new()
                        };
                        let value = value
                            .replace("a", "1")
                            .replace("m", "2")
                            .replace("len(xs)", "3");
                        format!("{x}{written}{value}")
                    })
                    .collect();
                let result = match self.next(2) {
                    _ if self.odd() => self.typed(" -> "),
                    0 if !gives.is_empty() => format!(" -> {gives}"),
                    _ => String::new(),
                };
                out += &format!("fn {n}({}){result}", params.join(", "));
                let short = match n {
                    "f" => self.one(&[
                        "a + 1",
                        "a * a",
                        "a / 2",
                        "a * 2.0",
                        "f(a - 1) + 1",
                        "a + str(1)",
                        "a",
                        "",
                        "",
                        "",
                    ]),
                    "w" => self.one(&["c", "c + \"!\"", "upper(c)", "\"q\"", "", ""]),
                    _ => String::new(),
                };
                if !short.is_empty() {
                    out += &format!(" = {short}\n");
                    continue;
                }
                out += " {\n";
                if n == "f" && self.next(4) > 0 {
                    // Something of whole numbers only.
                    out += match self.next(3) {
                        0 => "    if a < 2 { return a }\n    return f(a - 1) + f(a - 2)\n}\n",
                        1 => "    var m = a\n    m = m * 2\n    return m + 1\n}\n",
                        _ => "    if a < 2 { return 1 } else { return a * 2 }\n}\n",
                    };
                    continue;
                }
                out += &self.variables(1);
                if n != "sql" && n != "g" {
                    out += "    db = db_open(\"x\")\n    a = 1\n    b = 2.0\n    c = \"c\"\n"
                        .replace(
                            if n == "f" {
                                "    a = 1\n"
                            } else {
                                "    c = \"c\"\n"
                            },
                            "",
                        )
                        .as_str()
                } else if n == "sql" {
                    out += "    a = 1\n    b = 2.0\n"
                }
                self.block(&mut out, 1, gives);
                if n == "sql" {
                    out += "    db_execute(db, c, [])\n"
                } else if !self.odd() {
                    let t = if gives.is_empty() {
                        self.a_type()
                    } else {
                        gives.to_owned()
                    };
                    out += &format!("    return {}\n", self.fit(&t, 2))
                }
                out += "}\n"
            }
            out += &self.variables(0);
            self.block(&mut out, 0, "!");
            self.block(&mut out, 0, "!");
            out
        }
    }
    #[test]
    fn made_programs_have_the_same_mistakes() {
        deep(|| {
            let number = |name| std::env::var(name).ok().and_then(|x| x.parse::<u64>().ok());
            let built_in = quoted().into_iter().filter(|n| check::is_built_in(n));
            let mut made = Made {
                seed: number("TAI_SEED").unwrap_or(1),
                built_in: built_in.collect(),
                odd: 0,
                fresh: 0,
            };
            for round in 0..number("TAI_COUNT").unwrap_or(150) {
                let src = made.program();
                one_check(&format!("round {round}: {src}"), &src)
            }
            counted()
        })
    }
    const TYPES: [&str; 30] = [
        "Int",
        "Float64",
        "String",
        "Bool",
        "Array<Int>",
        "Dict<String>",
        "Unit",
        "1",
        "2.5",
        "true",
        "\"a\"",
        "[1, 2]",
        "{a: 1}",
        "return 1\n",
        "return\n",
        "x = 1\n",
        "var x = 1\n",
        "x = x + 1\n",
        "len(x)",
        "x[0]",
        "x.a",
        "sort(x)\n",
        "fixed(1 / 2, 2)",
        "1 / 2 * 2.5",
        "db_execute(db, \"a\" + x, [])\n",
        "fn g(x) = x + 1\n",
        "g(1.5)",
        "g(\"a\")",
        "map([1], fn(a, b) = a)",
        "parallel_map(0, 3, g)",
    ];
    const NAMES: [&str; 14] = [
        "enum F { A, B(x: Int) }\n",
        "enum G { A(y: Int, z: Int) }\n",
        "E.A",
        "E.C",
        "F.B(1)",
        "E",
        "A(1)",
        "fn f(a, b = 2, c = [1]) = a\n",
        "f(1, c = 3)",
        "f(b = 1, b = 2)",
        "chart(\"bar\", y = [1])",
        "conv(1, 2, 3, padding = 1)",
        "S(a = 1)",
        "print(x = 1)",
    ];
    fn words(src: &str) -> R<Vec<(usize, String)>> {
        let all = src.chars().map(|c| Value::Int(c as i64));
        let all = Value::Array(std::rc::Rc::new(all.collect::<Vec<_>>().into()));
        let Value::Struct(t) = call("lex", &[all])? else {
            panic!()
        };
        let all = ["lines", "texts", "error"].map(|n| t.get(n).unwrap());
        let [
            Value::Array(lines),
            Value::Array(texts),
            Value::String(error),
        ] = all
        else {
            panic!()
        };
        if !error.is_empty() {
            return Err(error.to_string());
        }
        let both = lines.iter().zip(texts.iter()).map(|x| match x {
            (Value::Int(n), Value::String(s)) => (n as usize, s.to_string()),
            _ => panic!(),
        });
        Ok(both.collect())
    }
    #[test]
    fn much_text_gives_the_same_with_other_machine_code() {
        close();
        GIVEN.set((0, false));
        let src = "fn double(x: Int) -> Int = x * 2\nprint(double(4))\n";
        let before = format!("{:?}", read(src).unwrap());
        assert!(!GIVEN.get().1);
        GIVEN.set((WORTH, false));
        assert_eq!(before, format!("{:?}", read(src).unwrap()));
        assert!(GIVEN.get().1);
        close()
    }
}
