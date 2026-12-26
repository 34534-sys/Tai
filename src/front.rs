// The front end that is written in Tai, in the folder `front`. The one in Rust is what
// counts; `TAI_FRONT=tai` asks for this one, and the tests compare the two.
use super::*;
use std::cell::RefCell;

const FILES: [(&str, &str); 6] = [
    ("letters.tai", include_str!("../front/letters.tai")),
    ("lex.tai", include_str!("../front/lex.tai")),
    ("fmt.tai", include_str!("../front/fmt.tai")),
    ("known.tai", include_str!("../front/known.tai")),
    ("tree.tai", include_str!("../front/tree.tai")),
    ("parse.tai", include_str!("../front/parse.tai")),
];
thread_local! {
    static OPEN: RefCell<Option<Vm>> = const { RefCell::new(None) };
}
pub fn wanted() -> bool {
    std::env::var("TAI_FRONT").is_ok_and(|x| x == "tai")
}
/// Calls one of its functions. It has its own `Vm`, so the program never meets its names.
fn call(name: &str, args: &[Value]) -> R<Value> {
    OPEN.with_borrow_mut(|open| {
        if open.is_none() {
            let files = FILES.map(|(name, src)| (name.to_owned(), src.to_owned()));
            let block = embed::block(&files)?;
            check::program(&block)?;
            let mut vm = Vm::default();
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
}
impl Tree {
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
            "Define" => Stmt::Def(name()?.into(), self.function(&x, vec![])?),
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
        let (ours, theirs) = (shown(read(src)), shown(parse(src)));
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
}
